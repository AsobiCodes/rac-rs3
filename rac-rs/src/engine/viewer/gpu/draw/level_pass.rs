//! The level pass's render pass (moved out of `draw_passes`, a pure move: the attachments and clear values are unchanged).

use super::*;

impl Gpu {
	/// Begins the level pass: the MSAA colour target resolving into the post scene (or the frame), depth and stencil cleared.
	/// `flags` = (post_on, part_on, water_on, rs): whether the colour result is stored.
	pub(super) fn begin_level_pass<'e>(&self, enc: &'e mut wgpu::CommandEncoder, scene: &Scene, view: &wgpu::TextureView, flags: (bool, bool, bool, bool)) -> wgpu::RenderPass<'e> {
		let (post_on, part_on, water_on, rs) = flags;
		// The particle pass loads this same multisample attachment and
		// resolves the complete picture before the post scene is sampled.
		#[cfg(feature="scene-winner")]
		let defer = post_on && part_on && self.msaa.texture().sample_count() == 4
			&& self.post.scene().is_some() && self.post.glow().is_some()
			&& self.metalenv.studio.winner.as_ref().is_some_and(|s| s.active())
			&& crate::devtune::f32("r5_resolve", 0.) > 0.5;
		#[cfg(not(feature="scene-winner"))]
		let defer = false;
		enc.begin_render_pass(&wgpu::RenderPassDescriptor {
			label: Some("level"),
			// At 1x the post scene itself holds the color through the particle pass.
			color_attachments: &[Some(crate::viewer::scene_msaa::level_att(&self.msaa, self.post.scene().filter(|_| post_on).unwrap_or(view), post_on, !defer, wgpu::Operations {
					load: wgpu::LoadOp::Clear(if crate::viewer::no_world::on() { wgpu::Color::BLACK } else { self.warp_fx.as_ref().filter(|_| scene.warp_shown).map_or(scene.clear, |w| w.clear) }), // [R&C2] no world: black (viewer/no_world.rs)
					store: if part_on || water_on || rs { wgpu::StoreOp::Store } else { wgpu::StoreOp::Discard },
				}))],
			depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
				view: &self.depth,
				depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
				// BRIDGE-64a: the shadow-volume counter starts at 128 every frame.
				stencil_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(super::shadowvol::STENCIL_CLEAR), store: wgpu::StoreOp::Discard }),
			}),
			timestamp_writes: crate::viewer::passtime::rw("level"),
			occlusion_query_set: super::sample_probe::start(self),
			multiview_mask: None,
		})
	}
}
