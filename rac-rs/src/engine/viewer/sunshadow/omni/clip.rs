//! Conservative clipping of fully posed, opaque index ranges per fire-light
//! face. The current pose and index bank are consumed in command order.
//! Other draws keep their original arguments, including mixed alpha cuts.
use super::{Cascade, Scratch, Src, GatedQueue, fetch};
use crate::viewer::registry;
use wgpu::{Buffer, BufferUsages as Use, Device};
mod plan;

const LABEL: &str = "fire shadow blocks";
const ARG_BYTES: u64 = 131_072 * 20;
type Run = (usize, Src, u64, u32);

pub(super) struct Clip {
    pipe: wgpu::ComputePipeline,
    plan: plan::Plan,
    jobs: Buffer,
    data: Buffer,
    eyes: Buffer,
    args: Buffer,
    report: bool,
    samples: u64,
    active: bool,
}

impl Clip {
    pub(super) fn new(d: &Device) -> Option<Self> {
        let mode = crate::devtune::f32("omni_clip", 0.);
        let l = d.limits();
        if mode <= 0.5 || !fetch::available(d) || crate::viewer::gfxq::sun_nocull()
            || l.max_storage_buffers_per_shader_stage < 7 || l.max_buffer_size < ARG_BYTES
            || u64::from(l.max_storage_buffer_binding_size) < ARG_BYTES
            || l.max_compute_workgroups_per_dimension < 65535
            || l.max_compute_invocations_per_workgroup < 128 || l.max_compute_workgroup_size_x < 128
            || l.max_compute_workgroup_storage_size < 4096 { return None; }
        // A failed pipeline can remain in the boot registry. Never retry
        // an optional clip with a cached failed handle in the same process.
        use std::sync::atomic::{AtomicBool, Ordering};
        static REJECTED: AtomicBool = AtomicBool::new(false);
        if REJECTED.load(Ordering::Acquire) { return None; }
        let clip = crate::viewer::pipe_guard::optional(d, LABEL, || Self::create(d, mode));
        if clip.is_none() { REJECTED.store(true, Ordering::Release); }
        clip
    }

    fn create(d: &Device, mode: f32) -> Self {
        let shader = registry::shader(d, wgpu::ShaderModuleDescriptor {
            label: Some(LABEL),
            source: wgpu::ShaderSource::Wgsl(crate::devtune::wgsl(LABEL, include_str!("clip/cubes.wgsl").into())),
        });
        let pipe = registry::compute(d, &wgpu::ComputePipelineDescriptor {
            label: Some(LABEL), layout: None, module: &shader, entry_point: Some("clip_faces"),
            compilation_options: Default::default(), cache: None,
        });
        let buffer = |size, extra| d.create_buffer(&wgpu::BufferDescriptor {
            label: Some(LABEL), size, usage: Use::STORAGE | Use::COPY_DST | extra, mapped_at_creation: false,
        });
        Self { pipe, plan: plan::Plan::default(), jobs: buffer(65535*16, Use::empty()),
            data: buffer(32768*16, Use::empty()), eyes: buffer(24*16, Use::empty()),
            args: buffer(ARG_BYTES, Use::INDIRECT | Use::COPY_SRC), report: mode > 1.5,
            samples: 0, active: false }
    }

    pub(super) fn draw(&self) -> (&Buffer, &[Run]) { (&self.args, &self.plan.runs) }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn encode(&mut self, d: &Device, q: &GatedQueue, enc: &mut wgpu::CommandEncoder,
        faces: &[Cascade], streams: fetch::Streams<'_>, indices: &Buffer, sc: &Scratch) -> bool {
        let (inst, poses) = streams;
        let max = u64::from(d.limits().max_storage_buffer_binding_size);
        if faces.is_empty() || faces.len() > 24 || faces.len() % 6 != 0
            || [inst, poses, indices].iter().any(|b| !b.usage().contains(Use::STORAGE)
                || b.size() % 4 != 0 || b.size() == 0)
            || inst.size() > max || poses.size() > max || !self.plan.fill(sc) { return false; }
        let end = u64::from(self.plan.source_end)*4;
        if end == 0 || end > max.min(indices.size()) || self.plan.input_tris < 131072 { return false; }
        let mut eyes = [[0f32; 4]; 24];
        for (i, (c, e)) in faces.iter().zip(&mut eyes).enumerate() {
            let Some([x,y,z]) = c.eye else { return false; };
            *e = [x,y,z,c.z[0]];
            if !e.iter().all(|v| v.is_finite() && v.abs() < 8192.) || c.z[0] < super::NEAR
                || c.r != super::SCALE || c.texel != 0. || !c.vp.iter().flatten().all(|v| v.is_finite())
                || c.basis != super::face([x,y,z], c.z[1], c.z[0], i % 6).basis { return false; }
        }
        // Each command belongs to one source draw and face only. Invisible
        // blocks retain a zero-sized draw from this frame's initialization.
        q.write_buffer(&self.jobs, 0, bytemuck::cast_slice(&self.plan.jobs));
        q.write_buffer(&self.data, 0, bytemuck::cast_slice(&self.plan.data));
        q.write_buffer(&self.eyes, 0, bytemuck::cast_slice(&eyes));
        q.write_buffer(&self.args, 0, bytemuck::cast_slice(&self.plan.args));
        let buffers = [inst, poses, indices, &self.jobs, &self.data, &self.eyes, &self.args];
        let entries: [_; 7] = std::array::from_fn(|i| wgpu::BindGroupEntry {
            binding: i as u32, resource: if i == 2 {
                wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: indices, offset: 0, size: std::num::NonZeroU64::new(end),
                })
            } else { buffers[i].as_entire_binding() },
        });
        let bind = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(LABEL), layout: &self.pipe.get_bind_group_layout(0), entries: &entries,
        });
        {
            let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some(LABEL), timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipe);
            pass.set_bind_group(0, &bind, &[]);
            pass.dispatch_workgroups(self.plan.jobs.len() as u32, 1, 1);
        }
        if !self.active {
            eprintln!("omni_clip active: {} blocks for {} input triangles", self.plan.jobs.len(), self.plan.input_tris);
            self.active = true;
        }
        if self.report { self.count(d, enc); }
        true
    }

    // Diagnostic only. Sample triangle counts after clipping without
    // inserting a wait into the rendering thread or recording pass times.
    fn count(&mut self, d: &Device, enc: &mut wgpu::CommandEncoder) {
        self.samples += 1;
        if self.samples % 19 != 1 { return; }
        let field = crate::viewer::framecsv::FIELD.load(std::sync::atomic::Ordering::Relaxed);
        let total = self.plan.input_tris;
        let ranges: Vec<_> = self.plan.runs.iter().filter(|r| matches!(r.1, Src::ActorStream | Src::PropStream))
            .map(|&(_,_,off,n)| off as usize / 20 .. off as usize / 20 + n as usize).collect();
        let tiny: u64 = ranges.iter().flat_map(|r| &self.plan.args[r.clone()]).map(|a| u64::from(a[0]/3)).sum();
        let size = self.plan.args.len() as u64 * 20;
        let read = d.create_buffer(&wgpu::BufferDescriptor {
            label: Some("fire shadow totals"), size, usage: Use::COPY_DST | Use::MAP_READ, mapped_at_creation: false,
        });
        enc.copy_buffer_to_buffer(&self.args, 0, &read, 0, size);
        let b = read.clone();
        enc.map_buffer_on_submit(&read, wgpu::MapMode::Read, .., move |status| {
            if status.is_err() { return; }
            let Ok(bytes) = b.slice(..).get_mapped_range() else { return; };
            let rows = bytemuck::cast_slice::<u8, [u32;5]>(&bytes);
            let kept: u64 = ranges.iter().flat_map(|r| &rows[r.clone()]).map(|a| u64::from(a[0]/3)).sum();
            eprintln!("omni_clip field={field} input={} kept={kept} tiny={tiny}", total+tiny);
        });
    }
}
