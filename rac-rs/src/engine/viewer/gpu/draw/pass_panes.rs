//! The glass that stands over water (`gpu/pane_water.rs`), drawn after the water pass over its picture. The draws are recorded into a bundle
//! before the post chain starts, with the level pass's own pipelines, and played into the scene picture and the level's depth. At 4 samples
//! the picture goes into the multisampled target first (every sample the same) and is resolved back. The effects were drawn with the level, and the
//! PS2 draws them over such glass: where they cover the picture (as the water keeps them, waterfx/rim.rs), it is put back over the glass.
use super::*;
use crate::viewer::gpu::tail_order::{TAIL_WATER, TailOrder};

const BLIT: &str = "@group(0) @binding(0) var pic: texture_2d<f32>;
@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
	return vec4<f32>(f32((i << 1u) & 2u) * 2.0 - 1.0, 1.0 - f32(i & 2u) * 2.0, 0.0, 1.0);
}
@fragment fn fs(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> { return textureLoad(pic, vec2<i32>(p.xy), 0); }";

const EFFECTS: &str = "@group(0) @binding(0) var pic: texture_2d<f32>;
@group(0) @binding(1) var glow: texture_2d<f32>;
@vertex fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
	return vec4<f32>(f32((i << 1u) & 2u) * 2.0 - 1.0, 1.0 - f32(i & 2u) * 2.0, 0.0, 1.0);
}
@fragment fn fs(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
	let c = vec2<i32>(p.xy);
	let cover = clamp(textureLoad(glow, c, 0).a * 1.5, 0.0, 1.0);
	if (cover <= 0.0) { discard; }
	return vec4<f32>(textureLoad(pic, c, 0).rgb, cover);
}";

/// The recorded glass and, at 4 samples, the copy into their target.
pub(super) struct Panes {
	glass: wgpu::RenderBundle,
	blit: Option<(wgpu::RenderPipeline, wgpu::BindGroup)>,
	rect: Option<[u32; 4]>,
	/// The effects over it, and the picture they are kept in.
	fx: Option<(wgpu::RenderPipeline, wgpu::BindGroup, wgpu::Texture)>,
}

impl Gpu {
	/// This frame's glass goes behind the water: only a graded picture has a water pass (`post_frame`).
	pub(super) fn panes_after(&self, post_on: bool, warp: bool) -> bool {
		post_on && !warp && crate::viewer::gpu::pane_water::on()
	}

	/// None: no such glass is shown.
	pub(super) fn record_panes(&self, scene: &Scene, post_on: bool, part_on: bool, vp: &[[f32; 4]; 4]) -> Option<Panes> {
		if !scene.props_shown || !self.panes_after(post_on, scene.warp_shown) || !scene.tail.any_over() {
			return None;
		}
		let (sj, out) = (scene.props_sj.as_ref()?, self.post.scene()?);
		let samples = crate::viewer::scene_msaa::msaa();
		let mut b = self.device.create_render_bundle_encoder(&wgpu::RenderBundleEncoderDescriptor {
			label: Some("glass over water"),
			color_formats: &[Some(out.texture().format())],
			depth_stencil: Some(wgpu::RenderBundleDepthStencil { format: self.depth_format, depth_read_only: false, stencil_read_only: false }),
			sample_count: samples,
			multiview: None,
		});
		let word = |d: &Draw| {
			use crate::viewer::{gpu::scene_ctx::GS_LEVELS, metalfx::SURFACE_FLAGS};
			let w = scene.slot_words.get(d.texture).copied().unwrap_or(0);
			d.inst | (w & SURFACE_FLAGS) | if w & GS_LEVELS != 0 { w & !(SURFACE_FLAGS | GS_LEVELS) } else { 0 }
		};
		b.set_bind_group(0, &self.ubind, &[]);
		self.pane_metal(&mut b, scene, 1);
		b.set_bind_group(2, &self.props_gpu.bind, &[]);
		let optics = {
			#[cfg(feature = "scene-winner")]
			let o = self.metalenv.studio.winner.as_ref().and_then(|s| s.optics.as_ref());
			#[cfg(not(feature = "scene-winner"))]
			let o: Option<&()> = None;
			o
		};
		#[cfg(feature = "scene-winner")]
		let visor = crate::viewer::studio::visor::slot(scene);
		let own = scene.props_live_draws(|s| scene.tail.group(s) == TAIL_WATER);
		for (batch, draws, posed) in [(&scene.props, &own[..], true), (&scene.clip_batch, scene.clip_group(TAIL_WATER as usize), false)] {
			if draws.is_empty() {
				continue;
			}
			b.set_vertex_buffer(0, batch.vbuf.slice(..));
			b.set_index_buffer(batch.ibuf.slice(..), wgpu::IndexFormat::Uint32);
			if posed {
				b.set_vertex_buffer(1, sj.slice(..));
			}
			let pg = &self.props_gpu;
			let (plain, culled) = if posed { (&pg.moby_pipelines, &pg.moby_cull) } else { (&self.moby_pipelines, &self.moby_cull) };
			for k in 0..2 {
				for d in draws {
					let hi = scene.tie_alpha.bound(d.texture).1;
					if hi == 0 || (k == 0 && hi <= 186) {
						continue;
					}
					#[cfg(feature = "scene-winner")]
					if visor == Some(d.texture) {
						if k == 1 && let Some(w) = self.metalenv.studio.winner.as_ref() {
							b.set_pipeline(w.visor.get(&self.device, &pg.maker, !posed));
							b.set_bind_group(1, &scene.bind_groups[d.texture], &[]);
							b.set_bind_group(2, &pg.bind, &[]);
							let i = word(d);
							b.draw_indexed(d.start..d.start + d.count, 0, i..i + 1);
						}
						continue;
					}
					#[cfg(feature = "scene-winner")]
					if optics.is_some_and(|c| c.draw(&mut b, scene, d, || word(d), (!posed).then_some(&pg.bind), k)) {
						continue;
					}
					let _ = optics;
					b.set_pipeline(if d.cull == 0 { &plain[k] } else { &culled[2 * (d.cull as usize - 1) + k] });
					b.set_bind_group(1, &scene.bind_groups[d.texture], &[]);
					let i = word(d);
					b.draw_indexed(d.start..d.start + d.count, 0, i..i + 1);
				}
			}
		}
		self.pane_metal(&mut b, scene, 0);
		let glass = b.finish(&wgpu::RenderBundleDescriptor { label: Some("glass over water") });
		let fx = if part_on { self.pane_effects(out) } else { None };
		let rect = if fx.is_some() && samples == 1 && crate::devtune::f32("pane_rect", 0.) > 0.5
			&& std::env::var_os("RAC_WGSL_DIR").is_none()
			&& crate::viewer::scene_msaa::post_direct(&self.msaa)
			&& matches!(out.texture().format(), wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm)
			&& scene.clip_group(TAIL_WATER as usize).is_empty()
			&& !self.metal.props.as_ref().is_some_and(|batch| !TailOrder::group_slice(&scene.tail.metal_ends, TAIL_WATER as usize, &batch.draws).is_empty())
		{
			#[cfg(feature = "scene-winner")]
			let special = own.iter().any(|d| visor == Some(d.texture) || optics.is_some_and(|o| o.pane_slot(d.texture)));
			#[cfg(not(feature = "scene-winner"))]
			let special = false;
			if special { None } else { crate::viewer::gpu::pane_water::bounds(self, scene, vp, out.texture().size(), &own) }
		} else { None };
		Some(Panes { glass, blit: (samples > 1).then(|| self.pane_blit(out)), fx, rect })
	}

	/// The shine of those bodies: `texture` 1 = glass, under the faces, 0 = chrome, over them.
	fn pane_metal<'a>(&'a self, b: &mut wgpu::RenderBundleEncoder<'a>, scene: &Scene, texture: usize) {
		let Some((batch, tex)) = self.metal.props.as_ref().zip(self.metal.tex.as_ref()) else { return };
		let draws = TailOrder::group_slice(&scene.tail.metal_ends, TAIL_WATER as usize, &batch.draws);
		if !draws.iter().any(|d| d.texture == texture) {
			return;
		}
		b.set_vertex_buffer(0, batch.vbuf.slice(..));
		b.set_index_buffer(batch.ibuf.slice(..), wgpu::IndexFormat::Uint32);
		let solid = |d: &Draw| if d.cull != 0 { &self.pipeline_cull[d.cull as usize - 1] } else { &*self.pipeline };
		for k in 0..3 {
			for d in draws.iter().filter(|d| d.texture == texture) {
				b.set_pipeline(if k == 0 { solid(d) } else { &self.moby_pipelines[k - 1] });
				b.set_bind_group(1, &tex[d.texture], &[]);
				let i = crate::viewer::metalfx::chrome_instance(d);
				b.draw_indexed(d.start..d.start + d.count, 0, i..i + 1);
			}
		}
	}

	/// None: no cover of the effects, or no picture of that size to keep them in.
	fn pane_effects(&self, out: &wgpu::TextureView) -> Option<(wgpu::RenderPipeline, wgpu::BindGroup, wgpu::Texture)> {
		let (keep, glow) = (self.waterfx.gi_mask()?.2, self.post.glow()?);
		let (a, b) = (keep, out.texture());
		if a.size() != b.size() || a.format() != b.format() || glow.texture().size() != b.size() {
			return None;
		}
		let pipe = self.waterfx.over.fx.get_or_init(|| {
			let m = self.device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("effects over glass"), source: wgpu::ShaderSource::Wgsl(EFFECTS.into()) });
			self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
				label: Some("effects over glass"),
				layout: None,
				vertex: wgpu::VertexState { module: &m, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
				fragment: Some(wgpu::FragmentState { module: &m, entry_point: Some("fs"), compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format: b.format(), blend: Some(wgpu::BlendState::ALPHA_BLENDING), write_mask: wgpu::ColorWrites::COLOR })] }),
				primitive: Default::default(),
				depth_stencil: None,
				multisample: Default::default(),
				multiview_mask: None,
				cache: None,
			})
		}).clone();
		let pic = keep.create_view(&Default::default());
		let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("effects over glass"), layout: &pipe.get_bind_group_layout(0), entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&pic) }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(glow) }] });
		Some((pipe, bind, keep.clone()))
	}

	fn pane_blit(&self, out: &wgpu::TextureView) -> (wgpu::RenderPipeline, wgpu::BindGroup) {
		let pipe = self.waterfx.over.blit(&self.device, |device| {
			let m = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("glass over water copy"), source: wgpu::ShaderSource::Wgsl(BLIT.into()) });
			device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
				label: Some("glass over water copy"),
				layout: None,
				vertex: wgpu::VertexState { module: &m, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
				fragment: Some(wgpu::FragmentState { module: &m, entry_point: Some("fs"), compilation_options: Default::default(), targets: &[Some(out.texture().format().into())] }),
				primitive: Default::default(),
				depth_stencil: None,
				multisample: wgpu::MultisampleState { count: crate::viewer::scene_msaa::msaa(), ..Default::default() },
				multiview_mask: None,
				cache: None,
			})
		});
		let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("glass over water copy"), layout: &pipe.get_bind_group_layout(0), entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(out) }] });
		(pipe, bind)
	}
}

/// Into the scene picture `scene`, right after the water. No pass may be open.
pub(super) fn paint(p: &Panes, enc: &mut wgpu::CommandEncoder, scene: &wgpu::TextureView, msaa: &wgpu::TextureView, depth: &wgpu::TextureView) {
	let rect = p.rect.filter(|_| scene.texture().sample_count() == 1 && depth.texture().size() == scene.texture().size()
		&& p.fx.as_ref().is_some_and(|(_, _, keep)| keep.size() == scene.texture().size() && keep.format() == scene.texture().format()));
	if let Some((_, _, keep)) = &p.fx {
		let mut src = scene.texture().as_image_copy();
		let mut dst = keep.as_image_copy();
		let mut extent = keep.size();
		if let Some([x, y, w, h]) = rect {
			src.origin = wgpu::Origin3d { x, y, z: 0 };
			dst.origin = src.origin;
			extent.width = w;
			extent.height = h;
		}
		enc.copy_texture_to_texture(src, dst, extent);
	}
	if let Some((pipe, bind)) = &p.blit {
		let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
			label: Some("glass over water copy"),
			color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: msaa, resolve_target: None, depth_slice: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })],
			depth_stencil_attachment: None,
			timestamp_writes: None,
			occlusion_query_set: None,
			multiview_mask: None,
		});
		pass.set_pipeline(pipe);
		pass.set_bind_group(0, bind, &[]);
		pass.draw(0..3, 0..1);
	}
	let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
		label: Some("glass over water"),
		color_attachments: &[Some(crate::viewer::scene_msaa::level_att(msaa, scene, true, true, wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store }))],
		depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
			view: depth,
			depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store }),
			stencil_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(128), store: wgpu::StoreOp::Discard }),
		}),
		timestamp_writes: crate::viewer::passtime::rw("glass over water"),
		occlusion_query_set: None,
		multiview_mask: None,
	});
	pass.execute_bundles([&p.glass]);
	drop(pass);
	let Some((pipe, bind, _)) = &p.fx else { return };
	crate::viewer::scene_msaa::flush(enc);
	let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
		label: Some("effects over glass"),
		color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: scene, resolve_target: None, depth_slice: None, ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store } })],
		depth_stencil_attachment: None,
		timestamp_writes: None,
		occlusion_query_set: None,
		multiview_mask: None,
	});
	pass.set_pipeline(pipe);
	pass.set_bind_group(0, bind, &[]);
	// Outside the glass, EFFECTS blends the same 8-bit RGB over itself
	// and never writes alpha. The geometry bundle above stays unscissored.
	if let Some([x, y, w, h]) = rect { pass.set_scissor_rect(x, y, w, h); }
	pass.draw(0..3, 0..1);
}
