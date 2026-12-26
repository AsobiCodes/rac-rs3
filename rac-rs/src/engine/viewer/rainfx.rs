//! [PC] Our own rain, for every game with rain: fine streaks in three depths, a far sheet of them, rings on water and wet ground, spray
//! where a drop lands (rainfx.wgsl). The pack tells how the game's rain falls (`Gpu::rain`: strength, way, colour) and leaves the game's own
//! strips out while `ours()`; so it starts, stops, leans and takes its hue from the game. It lies in the world, takes the light of the
//! picture round it, leans with the gusts and with the eye's own speed, and stays out from under roofs (rainfx/roof.rs) and out of the
//! way between the eye and a hero who stands under one. No rain = no pass, no memory.
//! Amounts by the Particles row (Low, Medium, High; Original = the game's rain). `RAC_TUNE=rain=1` / `0` = on / off; knobs `rain_*`.
use super::heathaze::View;
use bytemuck::{Pod, Zeroable};
use std::sync::mpsc;
#[path = "rainfx/roof.rs"]
mod roof;

/// How the game's rain falls in this field.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fall {
	/// 0 .. 1 = as heavy as rain gets.
	pub strength: f32,
	/// The way a drop goes (any length, down).
	pub way: [f32; 3],
	/// The colour of the game's strips (its hue is taken, not its brightness).
	pub rgb: [f32; 3],
	pub hero: Option<[f32; 3]>,
	/// The part of the world it falls on (x0, y0, x1, y1), where the game rains on a part of the map only; it thins out over `EDGE` m
	/// beyond. None = everywhere.
	pub area: Option<[f32; 4]>,
	/// The height (world z) the drops fall from; what hangs higher is no roof.
	pub from: f32,
}

/// Per quality: (box side m, drops, fall speed m/s) of the three depths, landings, side of their place (m), far sheet's rings (m; 0 = none).
struct Amount {
	layers: [(f32, u32, f32); 3],
	lands: u32,
	side: f32,
	rings: [f32; 2],
}

const AMOUNTS: [Amount; 3] = [
	Amount { layers: [(9.0, 450, 11.0), (24.0, 1450, 12.0), (0.0, 0, 0.0)], lands: 1800, side: 18.0, rings: [0.0, 0.0] },
	Amount { layers: [(9.0, 800, 11.0), (24.0, 2700, 12.0), (0.0, 0, 0.0)], lands: 3600, side: 22.0, rings: [0.0, 28.0] },
	Amount { layers: [(9.0, 1260, 11.0), (24.0, 3960, 12.0), (64.0, 6300, 13.0)], lands: 6400, side: 28.0, rings: [18.0, 34.0] },
];
const PANELS: u32 = 24;
const EDGE: f32 = 9.0;
/// `RAC_TUNE rain` when not said: 1 once the player likes it.
const SEEN: f32 = 1.0;
const WATERS: usize = 8;

#[repr(C)]
#[derive(Clone, Copy, Default, Pod, Zeroable)]
struct Block {
	eye: [f32; 4],
	f: [f32; 4],
	r: [f32; 4],
	u: [f32; 4],
	size: [f32; 4],
	fall: [f32; 4],
	tint: [f32; 4],
	going: [f32; 4],
	roof: [f32; 4],
	lay: [[f32; 4]; 3],
	knob: [f32; 4],
	gust: [f32; 4],
	sheet: [f32; 4],
	look: [f32; 4],
	inner: [f32; 4],
	area: [f32; 4],
	edge: [f32; 4],
	wbox: [[f32; 4]; WATERS],
	wz: [[f32; 4]; WATERS / 4],
}

struct Pipes {
	format: wgpu::TextureFormat,
	streak: wgpu::RenderPipeline,
	sheet: wgpu::RenderPipeline,
	land: wgpu::RenderPipeline,
	layout: wgpu::BindGroupLayout,
	ubuf: wgpu::Buffer,
	sampler: wgpu::Sampler,
}

/// The roof map of the scene it was made from: on its way, or here.
enum Top {
	Coming(mpsc::Receiver<Option<roof::Roof>>),
	Here(Option<roof::Roof>, wgpu::TextureView),
}

#[derive(Default)]
pub(crate) struct Rain {
	/// What the pack said last.
	game: Option<Fall>,
	/// What falls now, following the game's softly.
	strength: f32,
	way: [f32; 3],
	rgb: [f32; 3],
	area: Option<[f32; 4]>,
	level: usize,
	last: Option<(f32, [f32; 3])>,
	going: [f32; 3],
	top: Option<(usize, Top)>,
	/// The height the map of `top` was made for, and the highest one the game's drops have had on this level.
	ceil: (f32, f32),
	pipes: Option<Pipes>,
	copy: Option<wgpu::Texture>,
}

fn t(name: &str, v: f32) -> f32 {
	crate::devtune::f32(name, v)
}

fn on() -> bool {
	t("rain", SEEN) > 0.5
}

/// Whether our rain stands in for the game's. With the split view the game's strips stay: both halves show the same list.
pub fn ours() -> bool {
	on() && crate::gfx::graphics().particles && !crate::splitview::active()
}

fn log_on() -> bool {
	t("rain_log", 0.0) > 0.5
}

impl Rain {
	/// A new picture at `now` (s; stands still while the game does): the rain follows the game's.
	fn step(&mut self, level: usize, now: f32, eye: [f32; 3]) {
		if self.level != level {
			(self.level, self.strength, self.last, self.game, self.ceil) = (level, 0.0, None, None, (f32::MIN, f32::MIN));
		}
		let (before, from) = self.last.replace((now, eye)).unwrap_or((now, eye));
		let dt = (now - before).clamp(0.0, 0.1);
		if dt > 1e-4 {
			// The eye's own speed; a jump of the camera is none.
			let v: [f32; 3] = std::array::from_fn(|k| (eye[k] - from[k]) / dt);
			let jump = v.iter().map(|x| x * x).sum::<f32>() > 40.0 * 40.0;
			let k = 1.0 - (-dt / 0.06).exp();
			self.going = std::array::from_fn(|i| self.going[i] + (if jump { 0.0 } else { v[i] } - self.going[i]) * k);
		}
		let want = self.game.map_or(0.0, |g| g.strength.clamp(0.0, 1.0));
		if let Some(g) = self.game {
			self.ceil.1 = self.ceil.1.max(g.from);
			let k = if self.strength <= 0.0 { 1.0 } else { 1.0 - (-dt / 0.4).exp() };
			self.way = std::array::from_fn(|i| self.way[i] + (g.way[i] - self.way[i]) * k);
			self.rgb = std::array::from_fn(|i| self.rgb[i] + (g.rgb[i] - self.rgb[i]) * k);
			self.area = match (self.area, g.area) {
				(Some(a), Some(b)) => Some(std::array::from_fn(|i| a[i] + (b[i] - a[i]) * k)),
				(_, b) => b,
			};
		}
		self.strength += (want - self.strength) * (1.0 - (-dt / if want > self.strength { 0.5 } else { 0.9 }).exp());
		if self.game.is_none() && self.strength < 0.01 {
			self.strength = 0.0;
		}
	}

	/// The map of `solid`: asked for at the first rain over it, on a thread of its own.
	fn cover(&mut self, device: &wgpu::Device, queue: &super::GatedQueue, solid: &super::lavafx::cover::Solid) {
		let id = solid.id();
		if self.top.as_ref().is_none_or(|t| t.0 != id) || self.ceil.1 > self.ceil.0 {
			let (tx, rx) = mpsc::channel();
			let list = solid.list();
			// Half a metre of room, so that the next drop from a little higher asks for no new map.
			let ceil = self.ceil.1 + 0.5;
			if std::thread::Builder::new().name("rain roof".into()).spawn(move || drop(tx.send(roof::build(&list, ceil)))).is_ok() {
				(self.top, self.ceil.0) = (Some((id, Top::Coming(rx))), ceil);
			}
		}
		let Some((_, Top::Coming(rx))) = &self.top else { return };
		let map = match rx.try_recv() {
			Ok(m) => m,
			Err(mpsc::TryRecvError::Empty) => return,
			Err(mpsc::TryRecvError::Disconnected) => None,
		};
		let (w, h) = map.as_ref().map_or((1, 1), |r| (r.w, r.h));
		let size = wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 };
		let tex = device.create_texture(&wgpu::TextureDescriptor { label: Some("rain roof"), size, mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2, format: wgpu::TextureFormat::R32Float, usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST, view_formats: &[] });
		let none = [roof::NONE];
		let data = map.as_ref().map_or(&none[..], |r| &r.top);
		queue.write_texture(tex.as_image_copy(), bytemuck::cast_slice(data), wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: None }, size);
		eprintln!("rain: roof map {w} x {h}, cell {:.2} m, under {:.1} m", map.as_ref().map_or(0.0, |r| r.cell), self.ceil.0);
		self.top = Some((id, Top::Here(map, tex.create_view(&Default::default()))));
	}

	/// With the other pipelines before the first picture, so the first drop does not stop the game.
	pub(super) fn boot(&mut self, device: &wgpu::Device, format: wgpu::TextureFormat) {
		if self.pipes.is_none() && on() {
			self.pipes = Some(build(device, format));
		}
	}

	fn block(&self, v: &View, far: f32, now: f32, (w, h): (f32, f32), a: &Amount, map: Option<&roof::Roof>) -> (Block, u32) {
		let x = |a: [f32; 3], w: f32| [a[0], a[1], a[2], w];
		let (mut lay, mut first) = ([[0.0; 4]; 3], 0);
		for (row, &(side, n, speed)) in lay.iter_mut().zip(&a.layers) {
			let n = (n as f32 * t("rain_count", 1.0).clamp(0.0, 4.0)) as u32;
			*row = [side, first as f32, n as f32, speed * t("rain_speed", 1.0)];
			first += n;
		}
		let long = self.way.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-4);
		let mean = (self.rgb.iter().sum::<f32>() / 3.0).max(1e-3);
		// The hue of the game's rain, half of it.
		let tint = self.rgb.map(|c| 0.5 + 0.5 * (c / mean).min(2.0));
		let hero = self.game.and_then(|g| g.hero);
		let inside = hero.is_some_and(|p| map.and_then(|m| m.at(p[0], p[1])).is_some_and(|z| z > p[2] + 2.2));
		let mut b = Block {
			eye: x(v.eye, now),
			f: x(v.f, super::projection::RETAIL_NEAR),
			r: x(v.r, v.tx),
			u: x(v.u, v.ty),
			size: [w, h, 1.0 / w, 1.0 / h],
			fall: x(self.way.map(|c| c / long), self.strength),
			tint: x(tint, t("rain_gain", 1.0)),
			going: x(self.going, t("rain_open", 0.055)),
			roof: map.map_or([0.0, 0.0, 1.0, 0.0], |m| [m.origin[0], m.origin[1], m.cell, 1.0]),
			lay,
			knob: [t("rain_streak", 1.0), t("rain_land", 1.0), t("rain_width", 0.0028), far],
			gust: [t("rain_gust", 0.55), 0.09, 5.0, t("rain_lean", 0.5)],
			sheet: [a.rings[0], a.rings[1], PANELS as f32, t("rain_sheet", 0.45)],
			look: [a.side, t("rain_bright", 0.09), 0.0, t("rain_haze", 0.16)],
			inner: x(hero.unwrap_or_default(), if inside { 1.0 } else { 0.0 }),
			area: self.area.unwrap_or_default(),
			edge: [t("rain_edge", EDGE).max(0.1), if self.area.is_some() { 1.0 } else { 0.0 }, 0.0, 0.0],
			..Default::default()
		};
		let half = a.side * 0.5 + 1.0;
		for (i, p) in super::waterspray::planes([v.eye[0] - half, v.eye[1] - half, v.eye[0] + half, v.eye[1] + half]).iter().take(WATERS).enumerate() {
			(b.wbox[i], b.wz[i / 4][i % 4]) = ([p[0], p[1], p[3], p[4]], p[2]);
			b.look[2] = i as f32 + 1.0;
		}
		(b, first)
	}

	/// Whether something is to be drawn in this picture (inside post.rs `encode`'s `mid`, after the water and the fog).
	pub(super) fn falls(&mut self, level: usize, now: f32, eye: [f32; 3]) -> bool {
		self.step(level, now, eye);
		if self.strength <= 0.0 {
			self.copy = None;
		}
		// The switch is read in every picture, so that the test server knows it as one that may change while the game runs.
		ours() && self.strength > 0.0
	}

	#[allow(clippy::too_many_arguments)]
	pub(super) fn run(&mut self, device: &wgpu::Device, queue: &super::GatedQueue, enc: &mut wgpu::CommandEncoder, scene: &wgpu::TextureView, depth: &wgpu::TextureView, v: &View, far: f32, now: f32, q: u8, solid: &super::lavafx::cover::Solid) {
		self.cover(device, queue, solid);
		let Some((_, Top::Here(map, top))) = &self.top else { return };
		let tex = scene.texture();
		let format = tex.format();
		if self.pipes.as_ref().is_none_or(|p| p.format != format) {
			self.pipes = Some(build(device, format));
		}
		if self.copy.as_ref().is_none_or(|c| c.size() != tex.size() || c.format() != format) {
			self.copy = Some(device.create_texture(&wgpu::TextureDescriptor { label: Some("rain back"), size: tex.size(), mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2, format, usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST, view_formats: &[] }));
		}
		let (Some(p), Some(copy)) = (&self.pipes, &self.copy) else { return };
		enc.copy_texture_to_texture(tex.as_image_copy(), copy.as_image_copy(), tex.size());
		let a = &AMOUNTS[(q.clamp(1, 3) - 1) as usize];
		let (block, drops) = self.block(v, far, now % 3600.0, (tex.width() as f32, tex.height() as f32), a, map.as_ref());
		if log_on() {
			eprintln!("rain: now {now:.2} strength {:.2} way {:.2?} rgb {:.2?} waters {} roof over the eye {:?} inside {}", self.strength, self.way, self.rgb, block.look[2], map.as_ref().and_then(|m| m.at(v.eye[0], v.eye[1])), block.inner[3]);
		}
		queue.write_buffer(&p.ubuf, 0, bytemuck::bytes_of(&block));
		let only = depth.texture().create_view(&wgpu::TextureViewDescriptor { aspect: wgpu::TextureAspect::DepthOnly, ..Default::default() });
		let back = copy.create_view(&Default::default());
		let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
			label: Some("rain"),
			layout: &p.layout,
			entries: &[
				wgpu::BindGroupEntry { binding: 0, resource: p.ubuf.as_entire_binding() },
				wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&only) },
				wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&back) },
				wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&p.sampler) },
				wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(top) },
			],
		});
		let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
			label: Some("rain"),
			color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: scene, resolve_target: None, depth_slice: None, ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store } })],
			depth_stencil_attachment: None,
			timestamp_writes: super::passtime::rw("rain"),
			occlusion_query_set: None,
			multiview_mask: None,
		});
		pass.set_bind_group(0, &group, &[]);
		let sheet = if a.rings[0] > 0.0 { 0 } else { PANELS }..if a.rings[1] > 0.0 { 2 * PANELS } else { PANELS };
		if !sheet.is_empty() {
			pass.set_pipeline(&p.sheet);
			pass.draw(0..4, sheet);
		}
		pass.set_pipeline(&p.land);
		pass.draw(0..4, 0..(a.lands as f32 * t("rain_lands", 1.0).clamp(0.0, 4.0)) as u32);
		pass.set_pipeline(&p.streak);
		pass.draw(0..4, 0..drops);
	}
}

fn build(device: &wgpu::Device, format: wgpu::TextureFormat) -> Pipes {
	use wgpu::{BindingType as B, ShaderStages as S};
	use crate::viewer::registry;
	let source = crate::devtune::wgsl("rainfx", include_str!("rainfx.wgsl").into());
	let shader = registry::shader(device, wgpu::ShaderModuleDescriptor { label: Some("rain"), source: wgpu::ShaderSource::Wgsl(source) });
	let row = |binding, ty| wgpu::BindGroupLayoutEntry { binding, visibility: S::VERTEX_FRAGMENT, ty, count: None };
	let tex = |sample_type, multisampled| B::Texture { sample_type, view_dimension: wgpu::TextureViewDimension::D2, multisampled };
	let layout = registry::group(device, &wgpu::BindGroupLayoutDescriptor {
		label: Some("rain"),
		entries: &[
			row(0, B::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }),
			row(1, tex(wgpu::TextureSampleType::Depth, crate::viewer::scene_msaa::msaa() > 1)),
			row(2, tex(wgpu::TextureSampleType::Float { filterable: true }, false)),
			row(3, B::Sampler(wgpu::SamplerBindingType::Filtering)),
			row(4, tex(wgpu::TextureSampleType::Float { filterable: false }, false)),
		],
	});
	let pl = registry::layout(device, &wgpu::PipelineLayoutDescriptor { label: Some("rain"), bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
	let pipe = |vs, fs| registry::render(device, &wgpu::RenderPipelineDescriptor {
		label: Some("rain"),
		layout: Some(&pl),
		vertex: wgpu::VertexState { module: &shader, entry_point: Some(vs), compilation_options: Default::default(), buffers: &[] },
		fragment: Some(wgpu::FragmentState { module: &shader, entry_point: Some(fs), compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format, blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING), write_mask: wgpu::ColorWrites::COLOR })] }),
		primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, ..Default::default() },
		depth_stencil: None,
		multisample: Default::default(),
		multiview_mask: None,
		cache: None,
	});
	Pipes {
		format,
		streak: pipe("vs_streak", "fs_streak"),
		sheet: pipe("vs_sheet", "fs_sheet"),
		land: pipe("vs_land", "fs_land"),
		ubuf: device.create_buffer(&wgpu::BufferDescriptor { label: Some("rain"), size: std::mem::size_of::<Block>() as u64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false }),
		sampler: device.create_sampler(&wgpu::SamplerDescriptor { mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() }),
		layout,
	}
}

impl super::Gpu {
	/// The game's rain of this field; None = it does not rain. The pack leaves the game's strips out while `rainfx::ours()`.
	pub fn rain(&mut self, fall: Option<Fall>) {
		self.rainfx.game = fall;
	}
}
