//! [PC] b75 SH (R&C3 G8, `Looks::sun_roof_free`): a world surface with a roof straight above it takes no cast sun shadow on its
//! baked colour. The PS2 lights a room, a hall or a town under a hull by its own baked vertex colours (lamps, bounce): the sun
//! cascades laid the roof's shadow over all of it, so the native picture of every interior was far darker than the PS2's
//! (R&C3 Daxx interiors, the Phoenix hub, the airship town). Outdoors (open sky above) the cast shadows stay.
//!
//! The roof map: the static world (world batch, ties, tfrags) drawn from straight above into one more layer of the sun map array
//! (`LAYER`; the world shaders already bind the array, so no new binding), depth = the height of the highest surface over each
//! texel. Toroidal: world texel (floor(x / T), floor(y / T)) mod N, so the shader needs no window centre: it trusts the map within
//! `REACH` of the eye (the window is redrawn when the camera has moved `MOVE` from its centre, so a point within `HALF - MOVE` of
//! the eye always lies inside it). The window wraps the layer's N x N corner in up to four pieces. sunrecv.wgsl `sun_roof` reads it
//! (its `ROOF_*` constants are these numbers; `the_shader_knows_the_numbers` checks them).

use super::*;

/// The map array's layer of the roof map: after the cascades and the point lights' atlas (layer `CASCADES`).
pub(super) const LAYER: u32 = CASCADES as u32 + 1;
/// Texels across the window, world units per texel, half the window.
pub(super) const N: u32 = 1024;
pub(super) const T: f32 = 0.25;
const HALF: f32 = N as f32 * T * 0.5;
/// The window centre snaps to this grid (a multiple of `T`); the window is redrawn when the camera is this far from its centre.
const SNAP: f32 = 4.0;
pub(super) const MOVE: f32 = 16.0;
/// How far from the eye (along x and along y) the shader trusts the map.
pub(super) const REACH: f32 = HALF - MOVE;
/// Heights: depth 0 at `ZTOP`, 1 at `ZTOP - ZRANGE` (fixed, so the shader needs no height window).
pub(super) const ZTOP: f32 = 4096.0;
pub(super) const ZRANGE: f32 = 8192.0;
/// With ties a game moves (`Scene::tie_home`), the map is redrawn at least every this many frames.
const MOVED_EVERY: u32 = 30;

pub(super) struct Roof {
	view: wgpu::TextureView,
	ubuf: [wgpu::Buffer; 4],
	ubind: [wgpu::BindGroup; 4],
	pipeline: wgpu::RenderPipeline,
	/// (level, world vertex count, tie hide generation), window centre.
	built: Option<((usize, usize, u64), f32, f32)>,
	age: u32,
	/// The map is real (not the 1 x 1 stand-in of an out-of-memory start).
	ok: bool,
}

impl Roof {
	pub(super) fn retarget(&mut self, tex: &wgpu::Texture) {
		self.view = tex.create_view(&wgpu::TextureViewDescriptor {
			dimension: Some(wgpu::TextureViewDimension::D2), base_array_layer: LAYER,
			array_layer_count: Some(1), ..Default::default()
		});
		self.ok = tex.width() >= N;
		self.built = None;
	}

	pub(super) fn new(device: &wgpu::Device, ulayout: &wgpu::BindGroupLayout, tex: &wgpu::Texture) -> Roof {
		let ok = tex.width() >= N && tex.height() >= N && tex.depth_or_array_layers() > LAYER;
		let view = tex.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2), base_array_layer: LAYER.min(tex.depth_or_array_layers() - 1), array_layer_count: Some(1), ..Default::default() });
		let ubuf: [wgpu::Buffer; 4] = std::array::from_fn(|_| device.create_buffer(&wgpu::BufferDescriptor { label: Some("sun roof map"), size: super::grow::SU_BYTES, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false }));
		let ubind = std::array::from_fn(|k| device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("sun roof map"), layout: ulayout, entries: &[wgpu::BindGroupEntry { binding: 0, resource: ubuf[k].as_entire_binding() }] }));
		let shader = crate::viewer::registry::shader(&device, wgpu::ShaderModuleDescriptor { label: Some("sun roof map"), source: wgpu::ShaderSource::Wgsl(crate::devtune::wgsl("sun roof map", SUN_SHADER.into())) });
		let pl = crate::viewer::registry::layout(&device, &wgpu::PipelineLayoutDescriptor { label: Some("sun roof map"), bind_group_layouts: &[None, Some(ulayout)], immediate_size: 0 });
		let vertex = wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<Vertex>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &wgpu::vertex_attr_array![0 => Float32x3] };
		// Depth only, both faces (a ceiling modelled as one face seen from below still counts), no slope bias (a pitched roof keeps
		// its height).
		let pipeline = crate::viewer::registry::render(&device, &wgpu::RenderPipelineDescriptor {
			label: Some("sun roof map"),
			layout: Some(&pl),
			vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs_sh"), compilation_options: Default::default(), buffers: &[Some(vertex)] },
			fragment: None,
			primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
			depth_stencil: Some(wgpu::DepthStencilState {
				format: wgpu::TextureFormat::Depth32Float,
				depth_write_enabled: Some(true),
				depth_compare: Some(wgpu::CompareFunction::Less),
				stencil: Default::default(),
				bias: wgpu::DepthBiasState::default(),
			}),
			multisample: Default::default(),
			multiview_mask: None,
			cache: None,
		});
		Roof { view, ubuf, ubind, pipeline, built: None, age: 0, ok }
	}

	/// Keeps the map for the camera at `eye` on `level`: redraws it when the level, its world or its hidden ties changed, the camera
	/// left the window's middle, or (moved ties) every `MOVED_EVERY` frames.
	fn encode(&mut self, queue: &GatedQueue, enc: &mut wgpu::CommandEncoder, scene: &Scene, level: usize, eye: [f32; 3]) {
		if !self.ok {
			return;
		}
		let key = (level, scene.world_verts.len(), scene.tie_hid_gen as u64);
		self.age = self.age.saturating_add(1);
		let fits = self.built.is_some_and(|(k, cx, cy)| k == key && (eye[0] - cx).abs() < MOVE && (eye[1] - cy).abs() < MOVE);
		if fits && (scene.tie_home.is_empty() || self.age < MOVED_EVERY) {
			return;
		}
		if !(eye[0].is_finite() && eye[1].is_finite()) {
			return;
		}
		self.age = 0;
		let (cx, cy) = ((eye[0] / SNAP).round() * SNAP, (eye[1] / SNAP).round() * SNAP);
		self.built = Some((key, cx, cy));
		self.draw(queue, enc, scene, cx, cy);
	}

	fn draw(&self, queue: &GatedQueue, enc: &mut wgpu::CommandEncoder, scene: &Scene, cx: f32, cy: f32) {
		let rects = pieces(cx - HALF, cy - HALF);
		for (i, r) in rects.iter().enumerate() {
			queue.write_buffer(&self.ubuf[i], 0, bytemuck::cast_slice(&uniform(r)));
		}
		let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
			label: Some("sun roof map"),
			color_attachments: &[],
			depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: &self.view, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }), stencil_ops: None }),
			timestamp_writes: crate::viewer::passtime::rw("sun roof map"),
			occlusion_query_set: None,
			multiview_mask: None,
		});
		pass.set_pipeline(&self.pipeline);
		for (i, r) in rects.iter().enumerate() {
			pass.set_viewport(r.col as f32, r.row as f32, r.w as f32, r.h as f32, 0.0, 1.0);
			pass.set_scissor_rect(r.col, r.row, r.w, r.h);
			pass.set_bind_group(super::G_SU, &self.ubind[i], &[]);
			let near = |c: [f32; 3], rad: f32| c[0] + rad > r.x0 && c[0] - rad < r.x1 && c[1] + rad > r.y0 && c[1] - rad < r.y1;
			if !scene.world.draws.is_empty() {
				pass.set_vertex_buffer(0, scene.world.vbuf.slice(..));
				pass.set_index_buffer(scene.world.ibuf.slice(..), wgpu::IndexFormat::Uint32);
				for d in &scene.world.draws {
					pass.draw_indexed(d.start..d.start + d.count, 0, 0..1);
				}
			}
			if !scene.tie_draws.is_empty() {
				pass.set_vertex_buffer(0, scene.ties.vbuf.slice(..));
				pass.set_index_buffer(scene.ties.ibuf.slice(..), wgpu::IndexFormat::Uint32);
				for (t, c) in scene.tie_cull.iter().enumerate() {
					if !near(c.centre, c.radius) || scene.tie_hid.get(t) == Some(&true) {
						continue;
					}
					let Some(rg) = scene.tie_ranges.get(t).map(|g| g[0].clone()) else { continue };
					for d in scene.tie_draws.get(rg.start as usize..rg.end as usize).unwrap_or(&[]) {
						pass.draw_indexed(d.start..d.start + d.count, 0, 0..1);
					}
				}
			}
			if !scene.tfrag_draws.is_empty() {
				pass.set_vertex_buffer(0, scene.tfrags.vbuf.slice(..));
				pass.set_index_buffer(scene.tfrags.ibuf.slice(..), wgpu::IndexFormat::Uint32);
				for (t, s) in scene.tfrag_set.iter().enumerate() {
					if !near(s.cull.centre, s.cull.radius) {
						continue;
					}
					let Some(rg) = scene.tfrag_ranges.get(t).map(|g| g[0].clone()) else { continue };
					for d in scene.tfrag_draws.get(rg.start as usize..rg.end as usize).unwrap_or(&[]) {
						pass.draw_indexed(d.start..d.start + d.count, 0, 0..1);
					}
				}
			}
		}
	}
}

/// One piece of the window: the world rectangle [x0, x1) x [y0, y1) and its texels (col, row, w, h) in the layer's N x N corner.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Piece {
	x0: f32,
	x1: f32,
	y0: f32,
	y1: f32,
	col: u32,
	row: u32,
	w: u32,
	h: u32,
}

/// The texel index (mod N) of the world line `a` (a multiple of `T`).
fn wrap(a: f32) -> u32 {
	((a / T).round() as i64).rem_euclid(N as i64) as u32
}

/// The 1, 2 or 4 pieces of the window whose low corner is (x0, y0) (multiples of `T`): split where the texel index wraps.
fn pieces(x0: f32, y0: f32) -> Vec<Piece> {
	let split = |a0: f32| -> Vec<(f32, f32, u32, u32)> {
		let c = wrap(a0);
		let first = N - c;
		let mut v = vec![(a0, a0 + first as f32 * T, c, first)];
		if c > 0 {
			v.push((a0 + first as f32 * T, a0 + N as f32 * T, 0, c));
		}
		v
	};
	let mut out = Vec::new();
	for &(x0, x1, col, w) in &split(x0) {
		for &(y0, y1, row, h) in &split(y0) {
			out.push(Piece { x0, x1, y0, y1, col, row, w, h });
		}
	}
	out
}

/// The `SU` uniform of a piece (grow.rs layout): straight down, x0 -> left edge, y0 -> top row (rows grow with world y, as the
/// shader's texel index), height `ZTOP` -> depth 0 and `ZTOP - ZRANGE` -> 1; grow 0.
fn uniform(r: &Piece) -> [f32; 20] {
	let (dx, dy) = (r.x1 - r.x0, r.y1 - r.y0);
	let (sx, tx) = (2.0 / dx, -1.0 - 2.0 * r.x0 / dx);
	let (sy, ty) = (-2.0 / dy, 1.0 + 2.0 * r.y0 / dy);
	[sx, 0.0, 0.0, 0.0, 0.0, sy, 0.0, 0.0, 0.0, 0.0, -1.0 / ZRANGE, 0.0, tx, ty, ZTOP / ZRANGE, 1.0, 0.0, 0.0, 0.0, 0.0]
}

impl SunShadow {
	/// Whether the roof map can be drawn (prepare.rs sets the shader flag only then).
	pub(in crate::viewer) fn roof_ok(&self) -> bool {
		self.roof.ok
	}

	/// The roof map for this frame (prepare.rs, after the cascades, before the level pass), only while the shader flag is set.
	pub(in crate::viewer) fn roof_encode(&mut self, queue: &GatedQueue, enc: &mut wgpu::CommandEncoder, scene: &Scene, level: usize, eye: [f32; 3]) {
		self.roof.encode(queue, enc, scene, level, eye);
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	/// Every texel of the N x N corner is written once, and a world point lands on the texel the shader computes.
	#[test]
	fn pieces_tile_the_corner_and_match_the_shader_index() {
		for (x0, y0) in [(-128.0f32, 64.0f32), (0.0, 0.0), (1000.25, -333.5), (-4000.0, 3999.75)] {
			let ps = pieces(x0, y0);
			assert!(!ps.is_empty() && ps.len() <= 4);
			let area: u64 = ps.iter().map(|p| p.w as u64 * p.h as u64).sum();
			assert_eq!(area, N as u64 * N as u64);
			for p in &ps {
				let (mx, my) = ((p.x0 + p.x1) * 0.5, (p.y0 + p.y1) * 0.5);
				let u = uniform(p);
				let (nx, ny) = (u[0] * mx + u[12], u[5] * my + u[13]);
				// NDC -> texel in the piece's viewport, against floor(world / T) mod N
				let (tx, ty) = (p.col as f32 + (nx + 1.0) * 0.5 * p.w as f32, p.row as f32 + (1.0 - ny) * 0.5 * p.h as f32);
				let (ix, iy) = (((mx / T).floor() as i64).rem_euclid(N as i64), ((my / T).floor() as i64).rem_euclid(N as i64));
				assert!((tx - ix as f32).abs() <= 1.0 && (ty - iy as f32).abs() <= 1.0, "{p:?}: ({tx}, {ty}) vs ({ix}, {iy})");
			}
		}
	}

	/// sunrecv.wgsl `sun_roof` reads the layer with these numbers.
	#[test]
	fn the_shader_knows_the_numbers() {
		let s = include_str!("../sunrecv.wgsl");
		for (name, v) in [("ROOF_LAYER: i32", format!("{LAYER}")), ("ROOF_N: i32", format!("{N}")), ("ROOF_T: f32", format!("{T:?}")), ("ROOF_REACH: f32", format!("{REACH:?}")), ("ROOF_ZTOP: f32", format!("{ZTOP:?}")), ("ROOF_ZRANGE: f32", format!("{ZRANGE:?}"))] {
			assert!(s.contains(&format!("const {name} = {v};")), "{name} = {v}");
		}
	}
}
