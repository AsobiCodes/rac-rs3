//! Sample-grid rejection for the two farthest sun maps. Only full posed,
//! depth-only slots enter this path. Workspaces are reused in command
//! order, project -> pack -> rasterize, before starting the next map.
use super::{fetch::Streams, GatedQueue, Scene, SUN_SHADER};
use crate::viewer::{gpuskin::{PoseEntry, PropInst}, registry};
use wgpu::{Buffer, BufferUsages as Use, Device};

const VERTICES: u32 = 1 << 20;
const INDICES: u32 = 3 << 20;
const JOBS: usize = 24576;
const GROUP: u32 = 128;
const CAP: u64 = VERTICES as u64 * 16;
pub(super) const VERTEX: &str = r#"
@vertex fn vs_sh_clip(@location(0) clip: vec4f) -> @builtin(position) vec4f {
    return clip;
}
"#;

pub(super) fn available(d: &Device) -> bool {
    let l = d.limits();
    crate::devtune::f32("shadow_casters",0.) > 0.5
        && std::env::var_os("RAC_WGSL_DIR").is_none()
        && l.max_storage_buffers_per_shader_stage >= 5
        && l.max_buffer_size >= CAP && l.max_storage_buffer_binding_size >= CAP
        && l.max_compute_workgroups_per_dimension >= JOBS as u32
        && l.max_compute_invocations_per_workgroup >= GROUP && l.max_compute_workgroup_size_x >= GROUP
}

pub(super) fn shader() -> String {
    let mut source = SUN_SHADER.replace("@group(1) @binding(0)", "@group(0) @binding(0)")
        .replace("@group(2) @binding(0)", "@group(0) @binding(1)")
        .replace("@group(2) @binding(1)", "@group(0) @binding(2)");
    source.push_str(include_str!("casters.wgsl"));
    source
}

#[derive(Default)]
pub(super) struct Plan {
    // slot is visited only once per cascade; all its runs are contiguous.
    slot: Option<(u32,u32)>,
    vertices: u32,
    indices: u32,
    source_end: u32,
    project: Vec<[u32;4]>,
    pack: Vec<[u32;4]>,
}

impl Plan {
    pub(super) fn count(&self) -> u32 { self.indices / 3 }

    pub(super) fn reset(&mut self, res: u32) {
        self.slot = None;
        self.vertices = 0;
        self.indices = 0;
        self.source_end = 0;
        self.project.clear();
        self.project.push([0,res,0,0]);
        self.pack.clear();
    }

    pub(super) fn add(&mut self, slot: u32, model: u32, len: u32, first: u32, count: u32) -> bool {
        let fresh = self.slot.is_none_or(|(s,_)| s != slot);
        let extra = if fresh { len } else { 0 };
        let tris = count / 3;
        if extra > VERTICES - self.vertices || count > INDICES - self.indices
            || self.project.len() + self.pack.len() + (extra.div_ceil(GROUP) + tris.div_ceil(GROUP)) as usize > JOBS {
            return false;
        }
        if fresh {
            self.slot = Some((slot,self.vertices));
            for j in (0..len).step_by(GROUP as usize) {
                self.project.push([self.vertices+j,slot,j,len-j]);
            }
            self.vertices += len;
        }
        let base = self.slot.unwrap().1;
        for i in (0..tris).step_by(GROUP as usize) {
            self.pack.push([first + 3*i,model,base,tris-i]);
        }
        self.indices += count;
        self.source_end = self.source_end.max(first + count);
        true
    }
}

#[derive(Clone, Copy)]
pub(super) struct Limits {
    slots: u64,
    poses: u64,
    indices: u64,
}

impl Limits {
    pub(super) fn new(d: &Device, scene: &Scene, storage: Streams<'_>) -> Option<Self> {
        let (inst,pose) = storage;
        let ids = &scene.props.ibuf;
        let max = d.limits().max_storage_buffer_binding_size;
        if inst.size() > max || pose.size() > max || [inst,pose,ids].iter().any(|b|
            !b.usage().contains(Use::STORAGE) || b.size() % 4 != 0) { return None; }
        Some(Self { slots: inst.size()/size_of::<PropInst>() as u64,
            poses: pose.size()/size_of::<PoseEntry>() as u64, indices: ids.size().min(max)/4 })
    }

    pub(super) fn accepts(self, slot: usize, inst: &PropInst, len: usize, first: u32, count: u32) -> bool {
        (slot as u64) < self.slots && u64::from(inst.k[2]) + len as u64 <= self.poses
            && u64::from(first) + u64::from(count) <= self.indices && first.checked_add(count).is_some()
    }
}

pub(super) struct Grid {
    pipes: [wgpu::ComputePipeline;2],
    draw: wgpu::RenderPipeline,
    clips: Buffer,
    ids: Buffer,
    command: Buffer,
    jobs: [Buffer;2],
}

impl Grid {
    pub(super) fn new(d: &Device, draw: wgpu::RenderPipeline) -> Self {
        let module = registry::shader(d,wgpu::ShaderModuleDescriptor {
            label: Some("sun caster sample grid"), source: wgpu::ShaderSource::Wgsl(shader().into()),
        });
        let pipes = ["caster_project","caster_pack"].map(|entry|registry::compute(d,&wgpu::ComputePipelineDescriptor {
            label:Some(entry),layout:None,module:&module,entry_point:Some(entry),
            compilation_options:Default::default(),cache:None,
        }));
        let buffer = |label:&str,size:u64,usage:Use| d.create_buffer(&wgpu::BufferDescriptor {
            label:Some(label),size,usage:Use::STORAGE | usage,mapped_at_creation:false,
        });
        Self { pipes,draw, clips:buffer("caster positions",CAP,Use::VERTEX),
            ids:buffer("caster survivors",INDICES as u64*4,Use::INDEX),
            command:buffer("caster draw",20,Use::INDIRECT|Use::COPY_DST),
            jobs:std::array::from_fn(|_| buffer("caster groups",JOBS as u64*16,Use::COPY_DST)) }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn record(&self, d:&Device, q:&GatedQueue, enc:&mut wgpu::CommandEncoder,
        k:usize, u:&Buffer, storage:Streams<'_>, source:&Buffer, plan:&mut Plan) {
        let jobs = &self.jobs[k-2];
        let n = plan.project.len();
        plan.project[0][0] = n as u32;
        plan.project.extend_from_slice(&plan.pack);
        q.write_buffer(jobs,0,bytemuck::cast_slice(&plan.project));
        // Only the count is reset between passes. One instance, all
        // offsets zero. Queue writes precede all encoded operations.
        q.write_buffer(&self.command,0,bytemuck::cast_slice(&[0u32,1,0,0,0]));
        enc.clear_buffer(&self.command,0,Some(4));
        let inputs = [u,storage.0,storage.1,jobs,&self.clips,source,&self.ids,&self.command];
        let groups: [(&[usize],u32);2] = [(&[0,1,2,3,4],n as u32-1),(&[3,4,5,6,7],plan.pack.len() as u32)];
        let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label:Some("sun caster sample grid"), timestamp_writes:None,
        });
        for (pipe,(ids,count)) in self.pipes.iter().zip(groups) {
            let entries:Vec<_> = ids.iter().map(|&i|wgpu::BindGroupEntry {
                binding:i as u32,resource:if i == 5 {
                    // The index bank may include more spare room than fits
                    // in a single storage binding. Only use the live prefix.
                    wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer:source,offset:0,size:std::num::NonZeroU64::new(u64::from(plan.source_end)*4),
                    })
                } else { inputs[i].as_entire_binding() },
            }).collect();
            let bind = d.create_bind_group(&wgpu::BindGroupDescriptor {
                label:Some("sun caster sample grid"),layout:&pipe.get_bind_group_layout(0),entries:&entries,
            });
            pass.set_pipeline(pipe);
            pass.set_bind_group(0,&bind,&[]);
            pass.dispatch_workgroups(count,1,1);
        }
    }

    pub(super) fn raster(&self, pass:&mut wgpu::RenderPass<'_>) {
        pass.set_pipeline(&self.draw);
        pass.set_vertex_buffer(0,self.clips.slice(..));
        pass.set_index_buffer(self.ids.slice(..),wgpu::IndexFormat::Uint32);
        pass.draw_indexed_indirect(&self.command,0);
    }
}
