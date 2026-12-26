//! Preserve the ordered alpha passes for soft PAL cards in an opaque packet.
//! The cutout path cannot represent their continuous coverage.
use super::*;

impl Gpu {
    pub(super) fn pass_soft_shrubs(&self, pass: &mut wgpu::RenderPass<'_>, scene: &Scene) {
        if scene.shrub_soft.is_empty() || scene.shrub_faded.is_empty() || dskip("shrub") {
            return;
        }
        let slots: std::collections::HashSet<_> = scene.tex_slots.iter()
            .filter(|(key, _)| scene.shrub_soft.binary_search(&(**key & crate::mobies::KEY_MASK)).is_ok())
            .map(|(_, &slot)| slot)
            .collect();
        let draws = scene.shrub_faded.iter()
            .map(|&i| &scene.shrubs.draws[i])
            .filter(|d| d.count == 6 && slots.contains(&d.texture));
        if draws.clone().next().is_none() {
            return;
        }
        pass.set_vertex_buffer(0, scene.shrubs.vbuf.slice(..));
        pass.set_index_buffer(scene.shrubs.ibuf.slice(..), wgpu::IndexFormat::Uint32);
        for pipeline in &self.shrub_pipelines[0..2] {
            pass.set_pipeline(pipeline);
            for d in draws.clone() {
                pass.set_bind_group(1, &scene.bind_groups[d.texture], &[]);
                pass.draw_indexed(d.start..d.start + d.count, 0, d.inst..d.inst + 1);
            }
        }
    }
}
