//! Same-frame deformation shared by the vertices of each packed clump.
//! The existing Lush grouping uploads the exact Instance stream read below.
//! Non-packed plans and any tail beyond CAP still evaluate the vertex path.
use super::{GatedQueue, Plan, VegFx, VegInst, shader};
use crate::viewer::registry;
const CAP: usize = 32768;
const SIZE: u64 = 16 + 32 * CAP as u64;

const CELLS: &str = r#"
struct PlantData { touch: vec4f, wind: vec4f }
struct PlantFrame { valid: vec4u, cells: array<PlantData> }
"#;
const LOOKUP: &str = r#"
@group(3) @binding(2) var<storage, read> plantFrame: PlantFrame;
fn plantRead(index: u32, center: vec3f, phase: f32) -> PlantData {
    if (index < plantFrame.valid.x) { return plantFrame.cells[index]; }
    return PlantData(vec4f(veg_touch(center), 0.), vec4f(veg_wind(center,phase), 0., 0.));
}
"#;
const STEP: &str = r#"
struct PlantRoot { a: vec4f, b: vec4f, c: vec4f, d: vec4f }
@group(0) @binding(0) var<uniform> veg: VegU;
@group(0) @binding(1) var<storage, read> plantRoots: array<PlantRoot>;
@group(0) @binding(2) var<storage, read_write> plantOut: PlantFrame;
@compute @workgroup_size(64) fn plantStep(@builtin(global_invocation_id) id: vec3u) {
    if (id.x >= plantOut.valid.x) { return; }
    let center = plantRoots[id.x].a.xyz;
    let phase = plantRoots[id.x].b.w;
    plantOut.cells[id.x] = PlantData(vec4f(veg_touch(center), 0.), vec4f(veg_wind(center,phase), 0., 0.));
}
"#;

pub(super) struct Motion {
    pipe: wgpu::ComputePipeline,
    pub(super) data: wgpu::Buffer,
    log: bool,
    pub(super) blades: bool,
    pub(super) instances: bool,
}

impl Motion {
    pub(super) fn new(d: &wgpu::Device, src: &mut String) -> Option<Self> {
        let mode = crate::devtune::f32("plant_motion", 0.);
        if mode < 0.5 || !cfg!(feature="scene-winner") ||
            ["RAC_WGSL_DIR","RAC_E28_TAP"].iter().any(|k| std::env::var_os(k).is_some()) {
            return None;
        }
        let limits = d.limits();
        if limits.max_storage_buffers_per_shader_stage < 2 ||
            (limits.max_storage_buffer_binding_size as u64) < SIZE || limits.max_buffer_size < SIZE {
            return None;
        }
        let w = shader::source(super::touch_grid::active(src));
        let uniforms = w.get(w.find("struct BurnU ")?..w.find("@group(3)")?)?;
        let ops = w.get(w.find("fn veg_wind(")?..w.find("fn veg_ss(")?)?;
        let instances = mode >= 4.5;
        if instances && (limits.max_vertex_attributes < 15 || limits.max_vertex_buffers < 3
            || u64::from(limits.max_vertex_buffer_array_stride) < shader::instances::STRIDE) {
            return None;
        }
        let blades = mode >= 2.5 && !instances;
        let size = if instances { 16 + shader::instances::STRIDE * CAP as u64 }
            else if blades { 16 + 48 * CAP as u64 } else { SIZE };
        if (limits.max_storage_buffer_binding_size as u64) < size || limits.max_buffer_size < size {
            return None;
        }
        let (raster, code) = if instances {
            shader::instances::program(src, uniforms, STEP, ops)?
        } else if blades {
            super::blade::program(src, uniforms, STEP, ops)?
        } else {
            let touch = "let touch = veg_touch(ia.xyz);";
            let wind = "veg_wind(ia.xyz, ib.w)";
            if src.matches(touch).count()!=2 || src.matches(wind).count()!=3 ||
                src.matches("@vertex fn vs_veg_").count()!=3 || src.matches("-> VegOut {").count()!=3 {
                return None;
            }
            let mut raster = src.replace(touch, "let touch = plant.touch.xyz;")
                .replace(wind, "plant.wind.xy")
                .replace("-> VegOut {", "-> VegOut {\n let plant = plantRead(plantIndex,ia.xyz,ib.w);");
            for name in ["blade", "mesh", "leaf"] {
                let at = format!("@vertex fn vs_veg_{name}(");
                let pos = raster.find(&at)? + at.len();
                raster.insert_str(pos, "@builtin(instance_index) plantIndex: u32, ");
            }
            raster.push_str(CELLS);
            raster.push_str(LOOKUP);
            (raster, [uniforms, CELLS, STEP, ops].concat())
        };
        *src = raster;
        let module = registry::shader(d, wgpu::ShaderModuleDescriptor {
            label: Some("plant motion"), source: wgpu::ShaderSource::Wgsl(code.into()),
        });
        let pipe = registry::compute(d, &wgpu::ComputePipelineDescriptor {
            label: Some("plant motion"), layout: None, module: &module, entry_point: Some("plantStep"),
            compilation_options: Default::default(), cache: None,
        });
        let data = d.create_buffer(&wgpu::BufferDescriptor {
            label: Some("packed motion"), size,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST
                | if instances { wgpu::BufferUsages::VERTEX } else { wgpu::BufferUsages::empty() },
            mapped_at_creation: false,
        });
        let log = if instances { mode >= 5.5 } else if blades { mode >= 3.5 } else { mode >= 1.5 };
        Some(Self { pipe, data, blades, instances, log })
    }

    pub(super) fn layout() -> wgpu::BindGroupLayoutEntry {
        wgpu::BindGroupLayoutEntry {
            binding: 2, visibility: wgpu::ShaderStages::VERTEX,
            ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only:true },
                has_dynamic_offset:false, min_binding_size:None },
            count: None,
        }
    }

    pub(super) fn bind(&self, d:&wgpu::Device, uni:&wgpu::Buffer, inst:&wgpu::Buffer) -> Option<wgpu::BindGroup> {
        if !inst.usage().contains(wgpu::BufferUsages::STORAGE) ||
            inst.size() < std::mem::size_of::<VegInst>() as u64 ||
            inst.size() > d.limits().max_storage_buffer_binding_size as u64 {
            return None;
        }
        let entries = [uni, inst, &self.data].map(|b| b.as_entire_binding());
        let bound: Vec<_> = entries.into_iter().enumerate().map(|(i,resource)| {
            wgpu::BindGroupEntry { binding:i as u32, resource }
        }).collect();
        Some(d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("plant input"), layout:&self.pipe.get_bind_group_layout(0), entries:&bound,
        }))
    }

    pub(super) fn count(plan:&Plan) -> u32 {
        if plan.motion_bind.is_none() { return 0; }
        let limit = (plan.inst.size() as usize / std::mem::size_of::<VegInst>()).min(CAP);
        plan.kit.as_ref().map_or(0, |k| k.packed.len().min(limit) as u32)
    }

    pub(super) fn stage(&self, q:&GatedQueue, plan:&Plan, draws:&[(u32,u32,u32)], eye:[f32;3]) {
        let count = Self::count(plan);
        let header=[count,eye[0].to_bits(),eye[1].to_bits(),eye[2].to_bits()];
        q.write_buffer(&self.data, 0, bytemuck::cast_slice(&header));
        if self.log && !draws.is_empty() {
            let tris:u64 = draws.iter().map(|&(m,_,n)| {
                plan.models[m as usize].subs.iter().map(|&(_,_,k)| (k/3) as u64 * n as u64).sum::<u64>()
            }).sum();
            eprintln!("veg: motion {count} packed, {tris} triangles");
        }
    }
}

impl VegFx {
    pub(in crate::viewer) fn plant_step(&self, enc:&mut wgpu::CommandEncoder) {
        let (Some(m),Some(p)) = (&self.motion,&self.plan) else {return};
        let Some(bind) = &p.motion_bind else {return};
        let n = Motion::count(p);
        if n == 0 || self.draws.is_empty() || (m.instances && p.kit.as_ref().is_none_or(|k| k.packed.len() != n as usize)) {return;}
        let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("plant motion"), timestamp_writes: crate::viewer::passtime::cw("plant motion"),
        });
        pass.set_pipeline(&m.pipe);
        pass.set_bind_group(0, bind, &[]);
        pass.dispatch_workgroups(n.div_ceil(64), 1, 1);
    }
}
