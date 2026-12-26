//! Bodies of the packet the eye stands in or behind: the culling leaves them out (visibility.wgsl `apart`) and they are drawn here one by
//! one, with their front sides only (inside.wgsl), of some only what stands away from the eye; one whose lines are empty is not drawn at all. An empty list costs one comparison of a word per instance.
use super::*;

/// Places in the list; the last one stays free (the culling stops at it).
pub const MOST: usize = 128;
/// A body or a part of it: instance, what is left out of it (inside.wgsl `leaves`), its runs of the index list, solid and cut-out.
pub type Part = (u32, u32, [Vec<std::ops::Range<u32>>; 2]);

/// The first program's text; its two entries become plain functions for the entries of inside.wgsl.
pub(super) fn module(d: &Device) -> ShaderModule {
    let mut text = include_str!("../visibility.wgsl").to_owned();
    for name in ["moving_solid", "cutout"] {
        let from = format!("@fragment fn {name}(");
        assert_eq!(text.matches(&from).count(), 1, "visibility.wgsl: {name}");
        text = text.replacen(&from, &format!("fn {name}("), 1);
    }
    // The list holds the instances, behind them what is left out of each: that goes to the pixels in the top bits of the page number.
    let from = "ink,u32(v.w),x,centre";
    assert_eq!(text.matches(from).count(), 1, "visibility.wgsl: vertex");
    text = text.replacen(from, &format!("ink,u32(v.w)|(survivors[index+{MOST}u]<<24u),x,centre"), 1);
    text.push_str(include_str!("../inside.wgsl"));
    programs::shader(d, ShaderModuleDescriptor { label: None, source: ShaderSource::Wgsl(text.into()) })
}
pub(super) fn boot(d: &Device) {
    let m = module(d);
    for name in ["inside_solid", "inside_cutout"] { rp_pipeline(d, &m, "vertex", name, false); }
}

pub struct Inside {
    pipes: [DrawJob; 2],
    pub(super) ids: Buffer,
    list: Vec<[Vec<std::ops::Range<u32>>; 2]>,
    named: Vec<[u32; 2]>,
}
impl Inside {
    pub(super) fn new(d: &Device, frame: &Buffer, instances: &Buffer, pages: &Buffer, views: &[TextureView], sampler: &Sampler) -> Self {
        use BindingResource::{Sampler as S, TextureView as V};
        let ids = d.create_buffer_init(&util::BufferInitDescriptor {
            label: Some("bodies round the eye"), contents: bytemuck::cast_slice(&[u32::MAX; 2 * MOST]), usage: BufferUsages::STORAGE | BufferUsages::COPY_DST });
        let m = module(d);
        let own = || vec![(0, frame.as_entire_binding()), (1, instances.as_entire_binding()), (9, ids.as_entire_binding())];
        let mut cut = own();
        cut.extend([(10, pages.as_entire_binding()), (11, V(&views[0])), (12, V(&views[1])), (13, V(&views[2])), (14, S(sampler))]);
        let pipes = [rp(d, &m, "vertex", "inside_solid", false, own()), rp(d, &m, "vertex", "inside_cutout", false, cut)];
        Self { pipes, ids, list: Vec::new(), named: Vec::new() }
    }
    /// The bodies of this picture, fewer than `MOST`.
    pub fn set(&mut self, q: &Queue, mut bodies: Vec<Part>) {
        bodies.truncate(MOST - 1);
        let named: Vec<[u32; 2]> = bodies.iter().map(|b| [b.0, b.1]).collect();
        self.list = bodies.into_iter().map(|b| b.2).collect();
        if named == self.named { return; }
        let all: [u32; 2 * MOST] = std::array::from_fn(|i| named.get(i % MOST).map_or(u32::MAX, |n| n[i / MOST]));
        q.write_buffer(&self.ids, 0, bytemuck::cast_slice(&all));
        self.named = named;
    }
    /// With the packet's own vertices and indices set.
    pub(super) fn draw(&self, pass: &mut RenderPass<'_>) {
        for (k, pipe) in self.pipes.iter().enumerate() {
            if self.list.iter().all(|r| r[k].is_empty()) { continue; }
            pass.set_pipeline(&pipe.0);
            pass.set_bind_group(0, &pipe.1, &[]);
            for (i, r) in self.list.iter().enumerate() { for run in &r[k] { pass.draw_indexed(run.clone(), 0, i as u32..i as u32 + 1); } }
        }
    }
}
