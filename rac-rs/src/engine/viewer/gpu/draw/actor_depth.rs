//! Seed depth with the visible opaque samples of the posed actor draw list.
//! Reuse the live slots, pose buffer, instance word, vertex shader and culling.
//! The regular colour draw retains LessEqual, the original order and all blends.
use super::*;
use crate::viewer::{compile_progress, pipe_guard};

impl Gpu {
	pub(super) fn actor_depth(&self, pass: &mut wgpu::RenderPass<'_>, scene: &Scene, draws: &[Draw], inst: &dyn Fn(&Draw) -> u32) {
		let Some(sj) = scene.props_sj.as_ref() else { return };
		if draws.is_empty() || crate::devtune::f32("studio_prop_z", 1.) < 0.5 { return; }
		let pg = &self.props_gpu;
		let Some(pipes) = self.boot_actor_depth() else { return };
		pass.set_bind_group(2, &pg.bind, &[]);
		pass.set_vertex_buffer(0, scene.props.vbuf.slice(..));
		pass.set_vertex_buffer(1, sj.slice(..));
		pass.set_index_buffer(scene.props.ibuf.slice(..), wgpu::IndexFormat::Uint32);
		let trimmed = if crate::devtune::f32("prop_depth_trim", 0.) > 0.5 {
			scene.actor_depth_draws(draws)
		} else { None };
		let draws = trimmed.as_deref().unwrap_or(draws);
		let (mut mode, mut texture) = (None, None);
		for d in draws {
			if mode != Some(d.cull) {
				pass.set_pipeline(&pipes[d.cull as usize]);
				mode = Some(d.cull);
			}
			if texture != Some(d.texture) {
				pass.set_bind_group(1, &scene.bind_groups[d.texture], &[]);
				texture = Some(d.texture);
			}
			let word = inst(d);
			pass.draw_indexed(d.start..d.start + d.count, 0, word..word + 1);
		}
		crate::viewer::passtime::lap(pass, "actors depth");
	}
}

impl Gpu {
    pub(in crate::viewer) fn boot_actor_depth(&self)->Option<&[wgpu::RenderPipeline;3]> {
        let pg=&self.props_gpu;
		pg.depth.get_or_init(|| {
			compile_progress::queued();
			let result = pipe_guard::optional(&self.device, "actor depth", || {
				[None, Some(wgpu::Face::Back), Some(wgpu::Face::Front)].map(|cull| {
					pg.maker.make(&self.device, "fs_actor_depth", None, true, crate::gs_state::ztest(), cull)
				})
			});
			compile_progress::completed();
			result
		}).as_ref()
    }
}
