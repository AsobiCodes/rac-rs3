//! [PC] The feet of rocks and towers that the game itself lets fade into the sky. The pack hands in the heights of these feet (`Foot`);
//! `Field::new` makes a smooth sheet of (solid height, foot) over the whole plan from them. Each frame the sky alone is drawn once more
//! into a picture of a third of the size (`sky`), and one blended pass over the scene (feetmist.wgsl) lets everything below the solid height
//! give way to it, all of it at the foot: the piece dissolves into the very sky behind it, whatever its colour, in play, films and the
//! free camera. A level without such feet has no field: no pass, no cost.
//! Cities whose towers keep the game's strip take the closer sheet of feetmist_near.rs instead. Off: `RAC_TUNE=feet_mist=0`. Trials: feet_mist_wave (how far
//! the edge drifts, part of the strip), feet_mist_gain (more = denser), feet_mist_rise (metres the haze may start above the solid height).
use super::cloudsea::{self, Ground, Sea};
use super::heathaze::View;
use super::{Gpu, Scene, Uniforms};
use bytemuck::{Pod, Zeroable};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};

#[path = "feetmist_near.rs"]
pub mod near;

/// One faded foot: its lowest point and the height from which the piece is solid.
#[derive(Clone, Copy, Debug)]
pub struct Foot {
	pub at: [f32; 3],
	pub full: f32,
	/// The tie it belongs to and the texture of its strip.
	pub tie: u32,
	pub key: u32,
	/// The lowest corner of a piece; the others fill its width for the closer sheet.
	pub corner: bool,
}

/// `Foot::tie` of a foot of the ground itself.
pub const GROUND: u32 = u32::MAX;
const SIDE: usize = 96;
/// The sheet reaches this far past the outermost foot; beyond it goes on at the height of its rim.
const RIM: f32 = 120.;
const BIN: f32 = 12.;

/// (Solid height, foot) at `side` x `side` places.
struct Sheet {
	side: usize,
	origin: [f32; 2],
	step: f32,
	rows: Vec<[f32; 2]>,
	highest: f32,
}

pub struct Field {
	/// One smooth sea; and each foot for itself (feetmist_near.rs).
	sea: Sheet,
	near: Option<Sheet>,
	/// Ties with a free foot, with the textures of their strips.
	strips: HashMap<u32, HashSet<u32>>,
	/// Textures of the ground that fade so.
	ground: HashSet<u32>,
	whole: AtomicBool,
	/// Lowest and highest solid height.
	pub range: (f32, f32),
}

impl Field {
	/// `floors`: what can be walked on, the haze stays below it.
	pub fn new(feet: &[Foot], floors: impl Iterator<Item = [[f32; 3]; 3]>) -> Option<Field> {
		if feet.is_empty() || crate::devtune::f32("feet_mist", 1.) < 0.5 {
			return None;
		}
		let floors: Vec<_> = floors.collect();
		let near = near::sheet(feet, &floors);
		let mut strips: HashMap<u32, HashSet<u32>> = HashMap::new();
		let ground: HashSet<u32> = feet.iter().filter(|f| f.tie == GROUND).map(|f| f.key).collect();
		for f in feet.iter().filter(|f| f.tie != GROUND) {
			strips.entry(f.tie).or_default().insert(f.key);
		}
		let mut bins: HashMap<[i32; 2], [f32; 5]> = HashMap::new();
		for f in feet.iter().filter(|f| f.corner) {
			let b = bins.entry([(f.at[0] / BIN).floor() as i32, (f.at[1] / BIN).floor() as i32]).or_insert([0., 0., f32::MIN, 0., f32::MAX]);
			*b = [b[0] + f.at[0], b[1] + f.at[1], b[2].max(f.full), b[3] + 1., b[4].min(f.at[2])];
		}
		let bins: Vec<[f32; 4]> = bins.values().map(|b| [b[0] / b[3], b[1] / b[3], b[2], b[4]]).collect();
		let edge = |j: usize, s: f32| bins.iter().map(|b| b[j] * s).fold(f32::MIN, f32::max) * s;
		let (x0, y0) = (edge(0, -1.) - RIM, edge(1, -1.) - RIM);
		let step = (edge(0, 1.) + RIM - x0).max(edge(1, 1.) + RIM - y0) / (SIDE - 1) as f32;
		let mean = bins.iter().map(|b| b[2]).sum::<f32>() / bins.len() as f32;
		// Among near feet the higher ones decide.
		let weights: Vec<f32> = bins.iter().map(|b| ((b[2] - mean) / 16.).clamp(-3., 3.).exp()).collect();
		let mut rows = Vec::with_capacity(SIDE * SIDE);
		for i in 0..SIDE * SIDE {
			let (x, y) = (x0 + (i % SIDE) as f32 * step, y0 + (i / SIDE) as f32 * step);
			let (mut sum, mut low, mut all) = (0., 0., 0.);
			for (b, k) in bins.iter().zip(&weights) {
				let d = (b[0] - x).powi(2) + (b[1] - y).powi(2) + 400.;
				let w = k / (d * d);
				(sum, low, all) = (sum + w * b[2], low + w * b[3], all + w);
			}
			rows.push([sum / all, low / all]);
		}
		let mut sea = Sheet { side: SIDE, origin: [x0, y0], step, rows, highest: 0. };
		sea.below(&floors);
		let range = sea.rows.iter().fold((f32::MAX, f32::MIN), |a, r| (a.0.min(r[0]), a.1.max(r[0])));
		sea.highest = range.1;
		Some(Field { sea, near, strips, ground, whole: AtomicBool::new(false), range })
	}

	/// Is this texture the fading strip of a free foot of this tie?
	pub(crate) fn strip(&self, tie: usize, key: u32) -> bool {
		self.strips.get(&(tie as u32)).is_some_and(|k| k.contains(&key))
	}

	/// Is this texture a fading strip of the ground?
	pub(crate) fn ground(&self, key: u32) -> bool {
		self.ground.contains(&key)
	}

	/// `drawn`: is the strip of this texture part of the picture of this tie? Most of them must be, then the feet stand down to their end
	/// and the closer sheet serves. Asked once per scene, before its first picture.
	pub(crate) fn judge(&self, drawn: impl Fn(usize, u32) -> bool) -> bool {
		let n = self.strips.iter().filter(|(tie, keys)| keys.iter().any(|&k| drawn(**tie as usize, k))).count();
		let whole = self.near.is_some() && 2 * n > self.strips.len();
		eprintln!("winner: {n} of {} ties with a free faded foot are drawn with their strip: {}", self.strips.len(), if whole { "each foot for itself" } else { "one sea" });
		self.whole.store(whole, Ordering::Relaxed);
		whole
	}

	fn sheet(&self) -> (&Sheet, bool) {
		match &self.near {
			Some(s) if self.whole.load(Ordering::Relaxed) => (s, true),
			_ => (&self.sea, false),
		}
	}
}

impl Sheet {

	/// Lowers the sheet under every ground it would cover. What lies about as deep as the feet themselves is no ground to stand on.
	fn below(&mut self, floors: &[[[f32; 3]; 3]]) {
		let mut cap = vec![f32::MAX; SIDE * SIDE];
		for t in floors {
			let c: [f32; 3] = std::array::from_fn(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.);
			let low = t[0][2].min(t[1][2]).min(t[2][2]);
			let (x, y) = ((c[0] - self.origin[0]) / self.step, (c[1] - self.origin[1]) / self.step);
			for (i, j) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
				let (i, j) = (x.floor() + i as f32, y.floor() + j as f32);
				if i >= 0. && j >= 0. && i < SIDE as f32 && j < SIDE as f32 {
					let k = j as usize * SIDE + i as usize;
					if low > self.rows[k][1] + 0.3 * (self.rows[k][0] - self.rows[k][1]) {
						cap[k] = cap[k].min(low - 1.);
					}
				}
			}
		}
		for (r, c) in self.rows.iter_mut().zip(cap) {
			if c < r[0] {
				*r = [c, r[1].min(c - 3.)];
			}
		}
	}
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniform {
	rows: [[f32; 4]; 7],
}

struct Pipes {
	format: wgpu::TextureFormat,
	pipe: wgpu::RenderPipeline,
	layout: wgpu::BindGroupLayout,
	ubuf: wgpu::Buffer,
	smooth: wgpu::Sampler,
}

/// The sky alone, a third of the size of the scene.
struct Sky {
	size: (u32, u32),
	ms: wgpu::TextureView,
	depth: wgpu::TextureView,
	picture: wgpu::TextureView,
	ubuf: wgpu::Buffer,
}

#[derive(Default)]
pub(crate) struct FeetMist {
	pipes: Option<Pipes>,
	/// The sheet on the card and whose it is.
	sheet: Option<(std::sync::Weak<Field>, bool, wgpu::TextureView)>,
	sky: Option<Sky>,
	/// The sea of clouds they sink into, and the smooth sheet it follows with its owner.
	clouds: Sea,
	low: Option<(std::sync::Weak<Field>, wgpu::TextureView)>,
	none: Option<wgpu::TextureView>,
}

impl FeetMist {
	fn build(device: &wgpu::Device, format: wgpu::TextureFormat) -> Pipes {
		let source = crate::devtune::wgsl("feet mist", include_str!("feetmist.wgsl").into());
		let shader = crate::viewer::registry::shader(&device, wgpu::ShaderModuleDescriptor { label: Some("feet mist"), source: wgpu::ShaderSource::Wgsl(source) });
		let tex = |binding, sample_type, multisampled| wgpu::BindGroupLayoutEntry {
			binding,
			visibility: wgpu::ShaderStages::FRAGMENT,
			ty: wgpu::BindingType::Texture { sample_type, view_dimension: wgpu::TextureViewDimension::D2, multisampled },
			count: None,
		};
		let layout = crate::viewer::registry::group(&device, &wgpu::BindGroupLayoutDescriptor {
			label: Some("feet mist"),
			entries: &[
				wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
				tex(1, wgpu::TextureSampleType::Depth, crate::viewer::scene_msaa::msaa() > 1),
				tex(2, wgpu::TextureSampleType::Float { filterable: false }, false),
				tex(3, wgpu::TextureSampleType::Float { filterable: true }, false),
				wgpu::BindGroupLayoutEntry { binding: 4, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
				tex(5, wgpu::TextureSampleType::Float { filterable: true }, false),
				tex(6, wgpu::TextureSampleType::Float { filterable: true }, false),
			],
		});
		let pl = crate::viewer::registry::layout(&device, &wgpu::PipelineLayoutDescriptor { label: Some("feet mist"), bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
		let pipe = crate::viewer::registry::render(&device, &wgpu::RenderPipelineDescriptor {
			label: Some("feet mist"),
			layout: Some(&pl),
			vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs_full"), compilation_options: Default::default(), buffers: &[] },
			fragment: Some(wgpu::FragmentState { module: &shader, entry_point: Some("fs_mist"), compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format, blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING), write_mask: wgpu::ColorWrites::COLOR })] }),
			primitive: Default::default(),
			depth_stencil: None,
			multisample: Default::default(),
			multiview_mask: None,
			cache: None,
		});
		let ubuf = device.create_buffer(&wgpu::BufferDescriptor { label: Some("feet mist"), size: std::mem::size_of::<Uniform>() as u64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
		let smooth = device.create_sampler(&wgpu::SamplerDescriptor { label: Some("feet mist"), mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() });
		Pipes { format, pipe, layout, ubuf, smooth }
	}

	fn upload(device: &wgpu::Device, queue: &wgpu::Queue, f: &Sheet) -> wgpu::TextureView {
		let size = wgpu::Extent3d { width: f.side as u32, height: f.side as u32, depth_or_array_layers: 1 };
		let t = device.create_texture(&wgpu::TextureDescriptor { label: Some("feet mist levels"), size, mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2, format: wgpu::TextureFormat::Rg32Float, usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST, view_formats: &[] });
		queue.write_texture(t.as_image_copy(), bytemuck::cast_slice(&f.rows), wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(8 * f.side as u32), rows_per_image: None }, size);
		t.create_view(&Default::default())
	}

	fn on(g: &Gpu, scene: &Scene) -> bool {
		scene.mist.is_some() && scene.sky.is_some() && !scene.warp_shown && !g.under.active() && crate::splitview::fx(crate::devtune::f32("feet_mist", 1.) > 0.5)
	}

	/// The sea of clouds of this frame (cloudsea.rs), if the level has one.
	fn sea(&mut self, g: &Gpu, enc: &mut wgpu::CommandEncoder, scene: &Scene, v: &View, size: (u32, u32)) {
		self.clouds.shown = false;
		let (Some(field), Some(look)) = (&scene.mist, cloudsea::look(g.level)) else { return };
		let owner = std::sync::Arc::downgrade(field);
		if self.low.as_ref().is_none_or(|l| !l.0.ptr_eq(&owner)) {
			self.low = Some((owner, Self::upload(&g.device, g.queue.sync(), &field.sea)));
		}
		let Some((_, view)) = &self.low else { return };
		let ground = Ground { view, origin: field.sea.origin, step: field.sea.step };
		self.clouds.draw(g, enc, &look, &ground, v, super::heathaze::clock(g.firefx.shown()), size);
	}

	/// The sky behind the feet, for this frame's camera, before the post chain begins. `size`: that of the scene.
	pub(super) fn sky(&mut self, g: &Gpu, enc: &mut wgpu::CommandEncoder, scene: &Scene, u: &Uniforms, v: &View, (w, h): (u32, u32)) {
		if !Self::on(g, scene) {
			self.sky = None;
			return;
		}
		self.sea(g, enc, scene, v, (w, h));
		let size = (w.div_ceil(3).max(1), h.div_ceil(3).max(1));
		if self.sky.as_ref().is_none_or(|s| s.size != size) {
			let tex = |(width, height), sample_count, format, usage| {
				let size = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
				g.device.create_texture(&wgpu::TextureDescriptor { label: Some("feet sky"), size, mip_level_count: 1, sample_count, dimension: wgpu::TextureDimension::D2, format, usage, view_formats: &[] }).create_view(&Default::default())
			};
			let (ra, n) = (wgpu::TextureUsages::RENDER_ATTACHMENT, super::targets::msaa());
			self.sky = Some(Sky { size, ms: tex(super::scene_msaa::ms_size(size.0, size.1), n, g.config.format, ra), depth: tex(size, n, g.depth_format, ra), picture: tex(size, 1, g.config.format, ra | wgpu::TextureUsages::TEXTURE_BINDING),
				ubuf: g.device.create_buffer(&wgpu::BufferDescriptor { label: Some("feet sky"), size: std::mem::size_of::<Uniforms>() as u64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false }) });
		}
		let Some(s) = &self.sky else { return };
		// A copy's camera (`keep_tail.x`, as the water mirror's): the sky shader then leaves out what it draws of far walls and windows by
		// itself, or the windows of the very tower that fades here would stay hanging in the air.
		let bind = scene.mist.as_ref().filter(|f| f.sheet().1).map(|_| {
			let mut own = *u;
			own.keep_tail[0] = 1.;
			g.queue.write_buffer(&s.ubuf, 0, bytemuck::bytes_of(&own));
			let layout = crate::viewer::registry::input(&g.sky_pipeline, 0);
			g.device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("feet sky"), layout: &layout, entries: &g.sun.entries(&s.ubuf, &g.metalenv) })
		});
		let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
			label: Some("feet sky"),
			color_attachments: &[Some(super::scene_msaa::att_direct(&s.ms, &s.picture, wgpu::Operations { load: wgpu::LoadOp::Clear(scene.clear), store: wgpu::StoreOp::Discard }))],
			depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
				view: &s.depth,
				depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }),
				stencil_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(super::shadowvol::STENCIL_CLEAR), store: wgpu::StoreOp::Discard }),
			}),
			timestamp_writes: super::passtime::rw("feet sky"),
			occlusion_query_set: None,
			multiview_mask: None,
		});
		pass.set_bind_group(0, bind.as_ref().unwrap_or(&g.ubind), &[]);
		g.pass_sky(&mut pass, scene, false, g.volclouds.sky.skip(), true);
		g.volclouds.apply(&mut pass);
	}

	/// Lets the feet give way to it over `scene` (inside post.rs `encode`'s `mid`). `depth`: the level pass's depth; `v` its camera;
	/// `far` its far plane; `t`: seconds of the game's effect clock.
	#[allow(clippy::too_many_arguments)]
	pub(super) fn run(&mut self, device: &wgpu::Device, queue: &super::GatedQueue, enc: &mut wgpu::CommandEncoder, scene: &wgpu::TextureView, depth: &wgpu::TextureView, v: &View, far: f32, t: f32, field: &std::sync::Arc<Field>) {
		if self.sky.is_none() {
			return;
		}
		let format = scene.texture().format();
		if self.pipes.as_ref().is_none_or(|p| p.format != format) {
			self.pipes = Some(Self::build(device, format));
		}
		let owner = std::sync::Arc::downgrade(field);
		let (levels, whole) = field.sheet();
		if self.sheet.as_ref().is_none_or(|s| !s.0.ptr_eq(&owner) || s.1 != whole) {
			self.sheet = Some((owner, whole, Self::upload(device, queue.sync(), levels)));
		}
		let (Some(p), Some((_, _, sheet)), Some(sky)) = (&self.pipes, &self.sheet, &self.sky) else { return };
		let tune = crate::devtune::f32;
		let x = |a: [f32; 3], k: f32, w: f32| [a[0] * k, a[1] * k, a[2] * k, w];
		// The closer sheet: the drift bends the ramp, the haze starts .06 of the strip above the solid height.
		let [wave, gain, rise, top] = if whole { [0.3, 1., 0.06, 6.] } else { [0.35, 1.15, 6., 0.] };
		let (wave, gain, rise) = (tune("feet_mist_wave", wave), tune("feet_mist_gain", gain), tune("feet_mist_rise", rise));
		let u = Uniform {
			rows: [x(v.eye, 1., t), x(v.f, 1., super::projection::RETAIL_NEAR), x(v.r, v.tx, far), x(v.u, v.ty, 0.),
				[levels.origin[0], levels.origin[1], 1. / levels.step, levels.highest + if whole { top } else { wave * 30. + rise }], [wave, gain, rise, f32::from(whole)], [f32::from(self.clouds.shown), 0., 0., 0.]],
		};
		queue.write_buffer(&p.ubuf, 0, bytemuck::bytes_of(&u));
		let none = self.none.get_or_insert_with(|| {
			let size = wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 };
			device.create_texture(&wgpu::TextureDescriptor { label: Some("feet mist: no sea"), size, mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2, format: wgpu::TextureFormat::Rgba8Unorm, usage: wgpu::TextureUsages::TEXTURE_BINDING, view_formats: &[] }).create_view(&Default::default())
		});
		let [sea, way] = self.clouds.pictures().map_or([&*none, &*none], |p| [&p[0], &p[1]]);
		let only = depth.texture().create_view(&wgpu::TextureViewDescriptor { aspect: wgpu::TextureAspect::DepthOnly, ..Default::default() });
		let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
			label: Some("feet mist"),
			layout: &p.layout,
			entries: &[
				wgpu::BindGroupEntry { binding: 0, resource: p.ubuf.as_entire_binding() },
				wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&only) },
				wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(sheet) },
				wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&sky.picture) },
				wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::Sampler(&p.smooth) },
				wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(sea) },
				wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(way) },
			],
		});
		let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
			label: Some("feet mist"),
			color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: scene, resolve_target: None, depth_slice: None, ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store } })],
			depth_stencil_attachment: None,
			timestamp_writes: super::passtime::rw("feet mist"),
			occlusion_query_set: None,
			multiview_mask: None,
		});
		pass.set_pipeline(&p.pipe);
		pass.set_bind_group(0, &group, &[]);
		pass.draw(0..3, 0..1);
	}
}
