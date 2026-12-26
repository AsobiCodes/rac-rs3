//! [PC] Split view: the left half from a picture the game pack hands in (`Gpu::split_give`: the console's own picture of the same moment)
//! instead of a Classic pass of ours. One full-screen pass before the HUD pass brings it to the camera of this frame (split_given.wgsl) into the
//! picture `SPLIT_TEX` stands for; it lies under the HUD then, so the HUD is there once and whole. Depth and motion come from the upscaler's inputs
//! (viewer/upscale.rs, made without an upscaler too while a picture is given). Nothing is kept once none is given.
use super::*;
use crate::gsfine::FinePic;
use std::cell::RefCell;

/// A picture and its camera seen from the shown one.
pub struct Side {
	pub pic: FinePic,
	/// Rows: a point (right, down, forward, 1) of the shown camera in this picture's camera, metres.
	pub turn: [[f32; 4]; 3],
	/// Tangents of half the picture's width and height.
	pub tan: [f32; 2],
}

pub struct Given {
	pub newer: Side,
	/// The field before; None: `newer` alone.
	pub older: Option<Side>,
	/// The frame's place between the two (1 = the newer one).
	pub t: f32,
	/// The same as a running number of fields, for the speed of what moves.
	pub at: f64,
	/// The shown camera's tangent of half the height.
	pub tan_half: f32,
}

struct Pipes {
	dev: wgpu::Device,
	one: wgpu::BindGroupLayout,
	two: wgpu::BindGroupLayout,
	pipe: wgpu::RenderPipeline,
	ubuf: wgpu::Buffer,
	samp: wgpu::Sampler,
	/// In place of motion and depth in a frame without them.
	none: (wgpu::Buffer, wgpu::TextureView),
}

#[derive(Default)]
struct State {
	given: Option<Given>,
	pipes: Option<Pipes>,
	last: f64,
}

thread_local! {
	static ST: RefCell<State> = RefCell::default();
}

/// The left half of the next frame is a picture that was handed in.
pub(in crate::viewer) fn given() -> bool {
	ST.with(|s| s.borrow().given.is_some())
}

/// Fields per frame, inverted; 0 = no use (the same moment again, a jump).
fn pace(last: f64, at: f64) -> f32 {
	let d = at - last;
	if (0.02..=2.0).contains(&d) { (1.0 / d) as f32 } else { 0.0 }
}

impl Gpu {
	/// Before `draw`: this frame's left half, or None (no split, no such picture: the frame is ours alone and nothing of the split stays).
	pub fn split_give(&mut self, g: Option<Given>) {
		ST.with(|s| {
			let mut s = s.borrow_mut();
			if g.is_none() && s.pipes.is_some() {
				*s = State::default();
				split::drop_target();
			}
			s.given = g;
		});
	}

	/// The picture and the divider under the HUD, over the game's own effects of our half; how many quads went in at which place.
	pub(super) fn split_quads(&mut self, over: &mut Vec<Quad>) -> std::ops::Range<usize> {
		let at = self.hud.iter().rposition(|q| q.tex == crate::viewer::targets::RETAIL_OV_TEX).map_or(0, |i| i + 1);
		let (front, labels) = crate::splitview::parts(self.config.width as f32, self.config.height as f32, true);
		let n = front.len();
		self.hud.splice(at..at, front);
		over.extend(labels);
		at..at + n
	}

	/// Between the level and the HUD pass (upscale.rs `upscale_encode`).
	pub(in crate::viewer) fn split_compose(&self, enc: &mut wgpu::CommandEncoder) {
		ST.with(|s| {
			let s = &mut *s.borrow_mut();
			let Some(g) = &s.given else { return };
			let (w, h) = self.win_size();
			let target = split::given_target(self, w.max(1), h.max(1));
			let p = match &s.pipes {
				Some(p) if p.dev == self.device => p,
				_ => s.pipes.insert(self.split_pipes()),
			};
			let mv = self.upscale.split_inputs();
			let old = g.older.as_ref().unwrap_or(&g.newer);
			let aspect = self.config.width as f32 / self.config.height.max(1) as f32;
			let u: [[f32; 4]; 9] = [
				g.newer.turn[0], g.newer.turn[1], g.newer.turn[2], old.turn[0], old.turn[1], old.turn[2],
				[g.newer.tan[0], g.newer.tan[1], old.tan[0], old.tan[1]],
				[g.tan_half * aspect, g.tan_half, crate::viewer::projection::RETAIL_NEAR, self.world_far()],
				[g.t, pace(s.last, g.at), g.older.is_some() as u8 as f32, mv.is_some() as u8 as f32],
			];
			s.last = g.at;
			self.queue.write_buffer(&p.ubuf, 0, bytemuck::cast_slice(&u));
			let tex = |binding, v| wgpu::BindGroupEntry { binding, resource: wgpu::BindingResource::TextureView(v) };
			let (a, b) = (g.newer.pic.tex.create_view(&Default::default()), old.pic.tex.create_view(&Default::default()));
			let one = self.device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("split given"), layout: &p.one, entries: &[
				wgpu::BindGroupEntry { binding: 0, resource: p.ubuf.as_entire_binding() }, tex(1, &a), tex(2, &b),
				wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&p.samp) },
			] });
			let (ub, m, d) = mv.unwrap_or((&p.none.0, &p.none.1, &p.none.1));
			let two = self.device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("split motion"), layout: &p.two, entries: &[
				wgpu::BindGroupEntry { binding: 0, resource: ub.as_entire_binding() }, tex(1, m), tex(2, d),
			] });
			let att = wgpu::RenderPassColorAttachment { view: &target, resolve_target: None, depth_slice: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } };
			let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor { label: Some("split given"), color_attachments: &[Some(att)], depth_stencil_attachment: None, timestamp_writes: crate::viewer::passtime::rw("split given"), occlusion_query_set: None, multiview_mask: None });
			// Only what will be seen: left of the line.
			let wide = ((crate::splitview::line() * w as f32).ceil() as u32 + 2).min(w.max(1));
			pass.set_scissor_rect(0, 0, wide, h.max(1));
			pass.set_pipeline(&p.pipe);
			pass.set_bind_group(0, &one, &[]);
			pass.set_bind_group(1, &two, &[]);
			pass.draw(0..3, 0..1);
		});
	}

	fn split_pipes(&self) -> Pipes {
		use wgpu::{BindingType as T, ShaderStages as S};
		let dev = &self.device;
		let e = |binding, ty| wgpu::BindGroupLayoutEntry { binding, visibility: S::FRAGMENT, ty, count: None };
		let uni = T::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None };
		let tex = |filterable| T::Texture { sample_type: wgpu::TextureSampleType::Float { filterable }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false };
		let one = crate::viewer::registry::group(dev, &wgpu::BindGroupLayoutDescriptor { label: Some("split given"), entries: &[e(0, uni), e(1, tex(true)), e(2, tex(true)), e(3, T::Sampler(wgpu::SamplerBindingType::Filtering))] });
		let two = crate::viewer::registry::group(dev, &wgpu::BindGroupLayoutDescriptor { label: Some("split motion"), entries: &[e(0, uni), e(1, tex(false)), e(2, tex(false))] });
		let layout = crate::viewer::registry::layout(dev, &wgpu::PipelineLayoutDescriptor { label: Some("split given"), bind_group_layouts: &[Some(&one), Some(&two)], immediate_size: 0 });
		let text = crate::devtune::wgsl("split given", include_str!("split_given.wgsl").into());
		let module = crate::viewer::registry::shader(dev, wgpu::ShaderModuleDescriptor { label: Some("split given"), source: wgpu::ShaderSource::Wgsl(text) });
		let pipe = crate::viewer::registry::render(dev, &wgpu::RenderPipelineDescriptor {
			label: Some("split given"),
			layout: Some(&layout),
			vertex: wgpu::VertexState { module: &module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
			fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some("fs"), compilation_options: Default::default(), targets: &[Some(split::GIVEN.into())] }),
			primitive: Default::default(),
			depth_stencil: None,
			multisample: Default::default(),
			multiview_mask: None,
			cache: None,
		});
		let buf = |size| dev.create_buffer(&wgpu::BufferDescriptor { label: Some("split given"), size, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
		let blank = dev.create_texture(&wgpu::TextureDescriptor { label: Some("split given"), size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 }, mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2, format: wgpu::TextureFormat::Rgba8Unorm, usage: wgpu::TextureUsages::TEXTURE_BINDING, view_formats: &[] });
		let samp = dev.create_sampler(&wgpu::SamplerDescriptor { mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() });
		Pipes { dev: dev.clone(), one, two, pipe, ubuf: buf(144), samp, none: (buf(416), blank.create_view(&Default::default())) }
	}
}

#[cfg(test)]
mod tests {
	#[test]
	fn the_speed_is_known_only_from_a_real_step() {
		assert_eq!(super::pace(10.0, 10.5), 2.0);
		assert_eq!((super::pace(10.0, 10.0), super::pace(10.0, 9.5), super::pace(0.0, 10.0)), (0.0, 0.0, 0.0));
	}
}
