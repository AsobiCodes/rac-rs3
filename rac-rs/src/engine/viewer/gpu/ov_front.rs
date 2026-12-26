//! The GS overlay's front layer in the window (`gsfull/gs_front.rs`): the effect pixels in front of the field's mobies as a second
//! picture with its own depth and boost planes. It is drawn like the overlay itself (same quad, pipelines, uniform and warp;
//! `ov_depth.rs draw_overlay_part`), just before it: fire in front of a piece of debris covers the native piece, while the fire
//! behind it stays in the overlay, where the depth test hides it under the piece. The HUD is in the overlay, drawn after, on top.
//! Child of `ov_depth.rs` (its private fields and helpers). Nothing is made until a pack's frame carries a front picture.

use super::*;

pub(in crate::viewer) struct OvFront {
	size: (u32, u32),
	col: wgpu::Texture,
	col_bind: wgpu::BindGroup,
	depth: wgpu::Texture,
	boost_tex: wgpu::Texture,
	/// Group 1 of the draw (`depth`, the overlay's uniform, `boost_tex`).
	bind: wgpu::BindGroup,
	/// This frame has a front picture, with a boost share above 1 / above 2.
	on: bool,
	boost: bool,
	boost2: bool,
}

/// The texel the window blends (out = Cs + As * Cd): premultiplied rgb as it is, alpha = the see-through share.
fn texels(rgba: &[u8]) -> Vec<[u8; 4]> {
	rgba.chunks_exact(4).map(|p| [p[0], p[1], p[2], 255 - p[3]]).collect()
}

impl Gpu {
	/// The front layer of the overlay `set_retail_overlay` + `set_retail_overlay_depth` set this frame (`w` x `rows`: rgba premultiplied
	/// with alpha = the covered share, view depth per pixel, the boost plane or empty), or None: no front layer. Call after
	/// `set_retail_overlay_depth`.
	pub fn set_retail_overlay_front(&mut self, w: u32, rows: u32, front: Option<(&[u8], &[f32], &[u8])>) {
		let n = (w * rows) as usize;
		let Some(o) = self.ov_depth.as_mut() else { return };
		let Some((rgba, depth, boost)) = front.filter(|f| o.on && n != 0 && f.0.len() == n * 4 && f.1.len() == n) else {
			if let Some(f) = &mut o.front {
				f.on = false;
			}
			return;
		};
		if !o.front.as_ref().is_some_and(|f| f.size == (w, rows)) {
			let col = self.device.create_texture(&wgpu::TextureDescriptor {
				label: Some("overlay front"),
				size: wgpu::Extent3d { width: w, height: rows, depth_or_array_layers: 1 },
				mip_level_count: 1,
				sample_count: 1,
				dimension: wgpu::TextureDimension::D2,
				format: wgpu::TextureFormat::Rgba8Unorm,
				usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
				view_formats: &[],
			});
			let view = col.create_view(&Default::default());
			let col_bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
				label: Some("overlay front"),
				layout: &self.tex_layout,
				entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.clamp_sampler) }],
			});
			let (dt, bt) = (r32(&self.device, w, rows), r8(&self.device, w, rows));
			let (dview, bview) = (dt.create_view(&Default::default()), bt.create_view(&Default::default()));
			let entries = [(0, wgpu::BindingResource::TextureView(&dview)), (1, o.ubuf.as_entire_binding()), (2, wgpu::BindingResource::TextureView(&bview))];
			let entries = entries.map(|(binding, resource)| wgpu::BindGroupEntry { binding, resource });
			let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("overlay front depth"), layout: &o.layout, entries: &entries });
			o.front = Some(OvFront { size: (w, rows), col, col_bind, depth: dt, boost_tex: bt, bind, on: false, boost: false, boost2: false });
		}
		let f = o.front.as_mut().unwrap();
		let size = wgpu::Extent3d { width: w, height: rows, depth_or_array_layers: 1 };
		let px = texels(rgba);
		self.queue.write_texture(f.col.as_image_copy(), bytemuck::cast_slice(&px), wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(rows) }, size);
		self.queue.write_texture(f.depth.as_image_copy(), bytemuck::cast_slice(depth), wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(rows) }, size);
		(f.on, f.boost, f.boost2) = (true, boost.len() == n, false);
		if f.boost {
			self.queue.write_texture(f.boost_tex.as_image_copy(), boost, wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w), rows_per_image: Some(rows) }, size);
			f.boost2 = needs_boost2(boost);
		}
	}
}

/// The front layer's draws (its boost passes, then its colour) with the overlay's pipelines; the caller has written the uniform and
/// sets its own bind groups afterwards.
pub(super) fn draw(o: &OvDepth, pass: &mut wgpu::RenderPass<'_>, range: std::ops::Range<u32>) {
	let Some(f) = o.front.as_ref().filter(|f| f.on) else { return };
	pass.set_bind_group(0, &f.col_bind, &[]);
	pass.set_bind_group(1, &f.bind, &[]);
	if f.boost {
		pass.set_pipeline(&o.boost_pipe);
		pass.draw_indexed(range.clone(), 0, 0..1);
		if f.boost2 {
			pass.set_pipeline(&o.boost2_pipe);
			pass.draw_indexed(range.clone(), 0, 0..1);
		}
	}
	pass.set_pipeline(&o.pipeline);
	pass.draw_indexed(range, 0, 0..1);
}

#[cfg(test)]
mod tests {
	#[test]
	fn the_window_texel_keeps_the_colour_and_turns_the_cover_into_the_see_through_share() {
		assert_eq!(super::texels(&[10, 20, 30, 255, 0, 0, 0, 0, 1, 2, 3, 55]), vec![[10, 20, 30, 0], [0, 0, 0, 255], [1, 2, 3, 200]]);
	}
}
