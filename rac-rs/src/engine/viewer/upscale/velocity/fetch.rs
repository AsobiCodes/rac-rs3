//! Take dense runs out of the ordinary motion draw in index order.
//! Only record metadata is mirrored here. All current and prior positions
//! and transforms come directly from the buffers used by vs_props.
use super::PropsIn;
use crate::viewer::{Scene, gpuskin::{KIND_ACTOR, KIND_PROP, PoseEntry, PropInst}};
use std::mem::{offset_of, size_of};
use wgpu::{Buffer, BufferUsages, VertexAttribute, VertexBufferLayout, VertexFormat, VertexStepMode};

const POSE: u64 = size_of::<PoseEntry>() as u64;
const INST: u64 = size_of::<PropInst>() as u64;
const MIN: u32 = 3072;

pub(super) fn enabled(device: &wgpu::Device) -> bool {
    let limits = device.limits();
    crate::devtune::f32("motion_fetch", 0.) > 0.5
        && crate::devtune::f32("shadow_fetch", 0.) > 0.5
        && std::env::var_os("RAC_WGSL_DIR").is_none()
        && limits.max_vertex_attributes >= 13 && limits.max_vertex_buffers >= 4
        && limits.max_vertex_buffer_array_stride as u64 >= INST
}

const fn xyz(location: u32, offset: u64) -> VertexAttribute {
    VertexAttribute { shader_location: location, offset, format: VertexFormat::Float32x3 }
}

const fn scale(location: u32) -> VertexAttribute {
    VertexAttribute { shader_location: location, offset: offset_of!(PropInst, a) as u64, format: VertexFormat::Float32 }
}

const CURRENT: [VertexAttribute; 6] = [
    xyz(2, 0), xyz(3, 16), xyz(4, 32), xyz(5, 48), scale(6),
    VertexAttribute { shader_location: 7, offset: offset_of!(PropInst, k) as u64, format: VertexFormat::Uint32 },
];
const PRIOR: [VertexAttribute; 5] = [xyz(8, 0), xyz(9, 16), xyz(10, 32), xyz(11, 48), scale(12)];
const Q: [VertexAttribute; 1] = [xyz(0, 0)];
const R: [VertexAttribute; 1] = [xyz(1, 0)];

pub(super) fn layouts() -> [Option<VertexBufferLayout<'static>>; 4] {
    let position = |attributes: &'static [VertexAttribute]| Some(VertexBufferLayout {
        array_stride: POSE, step_mode: VertexStepMode::Vertex, attributes,
    });
    let record = |attributes: &'static [VertexAttribute]| Some(VertexBufferLayout {
        array_stride: INST, step_mode: VertexStepMode::Instance, attributes,
    });
    [position(&Q), position(&R), record(&CURRENT), record(&PRIOR)]
}

pub(super) struct Cut {
    start: u32, end: u32, slot: u32, base: i32, now: u64, prior: u64,
}

#[derive(Default)]
pub(super) struct History {
    keys: Vec<[u32; 4]>,
    pub(super) cuts: Vec<Cut>,
    errors: u32,
}

impl History {
    // Called before ensure: a first frame or a growth copies current
    // buffers into both sides. Use the original path for that draw.
    pub(super) fn prepare(&mut self, scene: Option<&Scene>, props: Option<&PropsIn>, prev: &[Buffer]) {
        self.cuts.clear();
        let errors = crate::viewer::gpu_errors::count();
        if self.errors != errors {
            self.errors = errors;
            self.keys.clear();
        }
        let Some((scene, p)) = scene.zip(props) else { self.keys.clear(); return };
        let count = scene.props_inst.len();
        if crate::splitview::two_passes() || count == 0 || count != scene.props_ranges.len() || count != scene.slot_runs.len()
            || !p.4.usage().contains(BufferUsages::VERTEX) || !p.5.usage().contains(BufferUsages::VERTEX)
            || count as u64 * INST > p.4.size() || count >= u32::MAX as usize
        {
            self.keys.clear();
            return;
        }
        if prev.len() == 2 && prev[0].size() == p.4.size() && prev[1].size() == p.5.size() {
            self.collect(scene, p);
        }
        self.keys.clear();
        self.keys.extend(scene.props_inst.iter().map(|s| s.k));
    }

    fn collect(&mut self, scene: &Scene, p: &PropsIn) {
        for (slot, (inst, old)) in scene.props_inst.iter().zip(&self.keys).enumerate() {
            let k = inst.k;
            let kind = k[0] & 0x1ff;
            if !matches!(kind, KIND_PROP | KIND_ACTOR) || old[0] & 0x1ff != kind || old[3] != k[3] {
                continue;
            }
            let model = &scene.props_ranges[slot];
            if model.is_empty() || model.len() > k[3] as usize || model.end > i32::MAX as usize
                || scene.clip_masked.iter().any(|&(s,_)| s as usize == slot)
            { continue; }
            let now = u64::from(k[2]) * POSE;
            let prior = u64::from(old[2]) * POSE;
            let end = now.max(prior) + model.len() as u64 * POSE;
            if end > p.5.size() || end > u32::MAX as u64 { continue; }
            for &(di, start, n) in &scene.slot_runs[slot] {
                let Some(draw) = scene.props.draws.get(di as usize) else { continue };
                let Some(end) = start.checked_add(n) else { continue };
                if n == 0 || n % 3 != 0 || start < draw.start
                    || end > draw.start.saturating_add(draw.count) || end as u64 * 4 > p.2.size()
                { continue; }
                self.cuts.push(Cut { start, end, slot: slot as u32, base: -(model.start as i32), now, prior });
            }
        }
        self.cuts.sort_unstable_by_key(|r| r.start);
        if self.cuts.windows(2).any(|w| w[0].end > w[1].start) {
            self.cuts.clear();
            return;
        }
        // Merge contiguous pieces only inside one slot. The original
        // live draws below remain the sole authority on coverage.
        self.cuts.dedup_by(|b,a| {
            if a.slot != b.slot || a.end != b.start { return false; }
            a.end = b.end;
            true
        });
        self.cuts.retain(|r| r.end - r.start >= MIN);
    }

    pub(super) fn draw(&self, pass: &mut wgpu::RenderPass<'_>, p: &PropsIn, prev: &[Buffer],
        plain: &wgpu::RenderPipeline, direct: &wgpu::RenderPipeline) {
        let mut active = false;
        for d in &p.3 {
            let mut cursor = d.start;
            let end = d.start + d.count;
            let first = self.cuts.partition_point(|r| r.end <= cursor);
            for cut in &self.cuts[first..] {
                if cut.start >= end { break; }
                let lo = cut.start.max(cursor);
                let hi = cut.end.min(end);
                if hi - lo < MIN || (lo - cursor) % 3 != 0 || (hi - lo) % 3 != 0 { continue; }
                if cursor < lo {
                    restore(pass, p, plain, &mut active);
                    pass.draw_indexed(cursor..lo, 0, 0..1);
                }
                if !active {
                    pass.set_pipeline(direct);
                    pass.set_vertex_buffer(2, p.4.slice(..));
                    pass.set_vertex_buffer(3, prev[0].slice(..));
                    active = true;
                }
                pass.set_vertex_buffer(0, p.5.slice(cut.now..));
                pass.set_vertex_buffer(1, prev[1].slice(cut.prior..));
                pass.draw_indexed(lo..hi, cut.base, cut.slot..cut.slot+1);
                cursor = hi;
            }
            if cursor < end {
                restore(pass, p, plain, &mut active);
                pass.draw_indexed(cursor..end, 0, 0..1);
            }
        }
    }
}

fn restore(pass: &mut wgpu::RenderPass<'_>, p: &PropsIn, plain: &wgpu::RenderPipeline, active: &mut bool) {
    if *active {
        pass.set_pipeline(plain);
        pass.set_vertex_buffer(0, p.0.slice(..));
        pass.set_vertex_buffer(1, p.1.slice(..));
        *active = false;
    }
}
