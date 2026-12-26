//! [PC] Energy barriers: flat sheets of energy (round or square outline), domes, rings of energy that leave a body, and spinning blades. A game pack hands over where they stand, their colour and
//! how far they are open (`set`), and what moves in the level (`movers`: whatever goes through a field or strikes it sets off a ripple).
//! Drawn first in the particle pass over a copy of the solid scene (energyfield.wgsl): the scene behind is bent and tinted, fine cells
//! and flowing veins move over it, a bright rim stands where the field meets floor and walls (scene depth), the outline is a formula.
//! Pictures: `energy\field_cells.png` (distance to the cell's edge, value of the cell) and `energy\field_flow.png` (clouds, veins,
//! slopes) beside the exe or in `data`. `will_draw` = the last pass could draw them: only then the pack takes the game's own picture out.
//! `RAC_TUNE energy_field=0` = the game's own barriers.

use super::firefx::FireEnv;
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

const WGSL: &str = include_str!("energyfield.wgsl");
/// energyfield.wgsl `SEG_U` x `SEG_V` quads of a dome; a sheet uses the first one.
const VERTS: u32 = 40 * 24 * 6;
/// Fields drawn at most, the nearest first (energyfield.wgsl `FU.f`).
pub const MAX: usize = 16;
const HITS: usize = 4;
/// Seconds a ripple lives (energyfield.wgsl `HIT_S`), and before the same mover starts another in the same field.
const HIT_S: f32 = 1.1;
const AGAIN_S: f32 = 0.5;
const N: usize = 1024;
const MIPS: u32 = 11;

type V = [f32; 3];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
	Square,
	Round,
	Dome,
	/// Rings that leave `centre` along the first axis and grow to the other two; the outline of a half ball.
	Horn,
	/// Rings that run over a ball along the first axis.
	Shell,
	/// A flat spinning blade of energy in the plane of the two long axes (its cutting edge at 0.8 of them, light beyond).
	Blade,
}

impl Shape {
	pub fn rings(self) -> bool {
		matches!(self, Shape::Horn | Shape::Shell)
	}
}

/// One field of the frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Field {
	/// The same from field to field (the pack's record).
	pub id: u32,
	pub shape: Shape,
	pub centre: V,
	/// Half axes in metres; the first is the thin one of a sheet.
	pub axes: [V; 3],
	pub rgb: V,
	/// 0 closed .. 1 fully there, as the game has it.
	pub strength: f32,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Gpu1 {
	c: [f32; 4],
	a: [f32; 4],
	x: [f32; 4],
	y: [f32; 4],
	tint: [f32; 4],
	hit: [[f32; 4]; HITS],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct FU {
	eye: [f32; 4],
	t: [f32; 4],
	k: [f32; 4],
	f: [Gpu1; MAX],
}

struct Hit {
	field: u32,
	mover: u32,
	at: V,
	when: std::time::Instant,
}

#[derive(Default)]
struct Touch {
	field: u64,
	/// Movers of the last two fields.
	old: [Vec<(u32, V)>; 2],
	hits: Vec<Hit>,
}

static FRAME: Mutex<Vec<Field>> = Mutex::new(Vec::new());
static TOUCH: Mutex<Option<Touch>> = Mutex::new(None);
static DRAWN: AtomicBool = AtomicBool::new(false);
static RES: OnceLock<Option<Res>> = OnceLock::new();
static BACK: Mutex<Option<Back>> = Mutex::new(None);
static EPOCH: OnceLock<std::time::Instant> = OnceLock::new();

fn knob(name: &str, v: f32) -> f32 {
	crate::devtune::f32(name, v)
}

fn option() -> bool {
	knob("energy_field", 1.0) > 0.5
}

fn dot(a: V, b: V) -> f32 {
	a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn sub(a: V, b: V) -> V {
	std::array::from_fn(|k| a[k] - b[k])
}

impl Field {
	/// `p` along the half axes, -1..1 inside.
	pub fn local(&self, p: V) -> V {
		let d = sub(p, self.centre);
		std::array::from_fn(|k| dot(d, self.axes[k]) / dot(self.axes[k], self.axes[k]).max(1e-9))
	}

	pub fn half(&self, k: usize) -> f32 {
		dot(self.axes[k], self.axes[k]).sqrt()
	}

	/// Inside the outline of a sheet.
	fn within(&self, l: V) -> bool {
		match self.shape {
			Shape::Square => l[1].abs() < 1.0 && l[2].abs() < 1.0,
			_ => l[1] * l[1] + l[2] * l[2] < 1.0,
		}
	}

	/// Where a mover on the way a -> b meets the field: metres along the two long axes, for a dome the direction from its middle.
	fn crossing(&self, a: V, b: V) -> Option<V> {
		if self.shape.rings() || self.shape == Shape::Blade {
			return None;
		}
		let (la, lb) = (self.local(a), self.local(b));
		if self.shape == Shape::Dome {
			let r = |l: V| dot(l, l).sqrt();
			let (ra, rb) = (r(la), r(lb));
			return ((ra < 1.0) != (rb < 1.0)).then(|| lb.map(|v| v / rb.max(1e-4)));
		}
		if (la[0] < 0.0) == (lb[0] < 0.0) {
			return None;
		}
		let t = la[0] / (la[0] - lb[0]);
		let l: V = std::array::from_fn(|k| la[k] + (lb[k] - la[k]) * t);
		self.within(l).then(|| [l[1] * self.half(1), l[2] * self.half(2), 0.0])
	}
}

/// The pack's fields for the coming frames (replaces the last list; empty = none).
pub fn set(list: &[Field]) {
	let mut f = FRAME.lock().unwrap_or_else(|e| e.into_inner());
	f.clear();
	f.extend_from_slice(list);
}

/// Fields stand in the level and are drawn here (the pack takes the game's own picture of them out).
pub fn will_draw() -> bool {
	option() && DRAWN.load(Ordering::Relaxed) && crate::splitview::fx(true)
}

/// No particle pass this picture (Particles Classic): `prepare` is not called, the game's own barriers must come back.
pub(in crate::viewer) fn idle() {
	DRAWN.store(false, Ordering::Relaxed);
}

/// Whether the pack should gather movers for `movers`.
pub fn wants_movers() -> bool {
	option() && !FRAME.lock().unwrap_or_else(|e| e.into_inner()).is_empty()
}

/// Everything that moves in the level at `field` (id, place). A shot that ended since the last field flew on for one more step.
pub fn movers(field: u64, list: impl Iterator<Item = (u32, V)>) {
	let mut g = TOUCH.lock().unwrap_or_else(|e| e.into_inner());
	let t = g.get_or_insert_with(Touch::default);
	if t.field == field {
		return;
	}
	if field < t.field || field > t.field + 4 {
		*t = Touch::default();
	}
	t.field = field;
	let now: Vec<(u32, V)> = list.collect();
	let at = |l: &[(u32, V)], id: u32| l.iter().find(|m| m.0 == id).map(|m| m.1);
	let mut ways: Vec<(u32, V, V)> = Vec::new();
	for &(id, p) in &t.old[1] {
		match at(&now, id) {
			Some(q) => ways.push((id, p, q)),
			None => {
				if let Some(o) = at(&t.old[0], id) {
					ways.push((id, p, std::array::from_fn(|k| p[k] + 1.5 * (p[k] - o[k]))));
				}
			}
		}
	}
	ways.retain(|w| (0.0004..64.0).contains(&dot(sub(w.2, w.1), sub(w.2, w.1))));
	let when = std::time::Instant::now();
	t.hits.retain(|h| when.duration_since(h.when).as_secs_f32() < HIT_S);
	for f in FRAME.lock().unwrap_or_else(|e| e.into_inner()).iter().filter(|f| f.strength > 0.3) {
		for &(id, a, b) in &ways {
			let Some(at) = f.crossing(a, b) else { continue };
			if !t.hits.iter().any(|h| h.field == f.id && h.mover == id && when.duration_since(h.when).as_secs_f32() < AGAIN_S) {
				t.hits.push(Hit { field: f.id, mover: id, at, when });
			}
		}
	}
	t.old = [std::mem::take(&mut t.old[1]), now];
}

fn pack(f: &Field, hits: &[Hit], cell: f32) -> Gpu1 {
	let v4 = |v: V, w: f32| [v[0], v[1], v[2], w];
	let kind = match f.shape {
		Shape::Square => 0.0,
		Shape::Round => 1.0,
		Shape::Dome => 2.0,
		Shape::Horn => 3.0,
		Shape::Shell => 4.0,
		Shape::Blade => 5.0,
	};
	let mut hit = [[0.0, 0.0, 0.0, -1.0]; HITS];
	for (slot, h) in hit.iter_mut().zip(hits.iter().rev().filter(|h| h.field == f.id)) {
		*slot = v4(h.at, h.when.elapsed().as_secs_f32());
	}
	let small = f.half(1).min(f.half(2));
	let size = (0.19 * small.sqrt()).clamp(0.14, 0.5) * cell;
	Gpu1 { c: v4(f.centre, kind), a: v4(f.axes[0], f.strength.clamp(0.0, 1.0)), x: v4(f.axes[1], f.half(1)), y: v4(f.axes[2], f.half(2)), tint: v4(f.rgb, size), hit }
}

fn picture(name: &str, built_in: &[u8]) -> Vec<u8> {
	let exe = std::env::current_exe().ok().and_then(|p| p.parent().map(|p| p.to_path_buf())).unwrap_or_default();
	let good = |b: &[u8]| crate::texpack::png::load(b).ok().filter(|i| (i.w as usize, i.h as usize) == (N, N)).and_then(|mut i| i.levels.pop());
	[exe.join("energy").join(name), exe.join("data").join("energy").join(name)]
		.iter()
		.filter_map(|p| std::fs::read(p).ok())
		.find_map(|b| good(&b))
		.or_else(|| good(built_in))
		.unwrap_or_else(|| vec![128; N * N * 4])
}

fn halved(cur: &[u8], n: usize) -> Vec<u8> {
	let h = n / 2;
	let mut next = vec![0u8; h * h * 4];
	for (i, v) in next.iter_mut().enumerate() {
		let (c, x, y) = (i % 4, i / 4 % h, i / 4 / h);
		let at = |dx: usize, dy: usize| u32::from(cur[4 * ((2 * y + dy) * n + 2 * x + dx) + c]);
		*v = ((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1) + 2) / 4) as u8;
	}
	next
}

fn art(env: &FireEnv<'_>) -> wgpu::TextureView {
	let tex = env.device.create_texture(&wgpu::TextureDescriptor {
		label: Some("energy field"),
		size: wgpu::Extent3d { width: N as u32, height: N as u32, depth_or_array_layers: 2 },
		mip_level_count: MIPS,
		sample_count: 1,
		dimension: wgpu::TextureDimension::D2,
		format: wgpu::TextureFormat::Rgba8Unorm,
		usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
		view_formats: &[],
	});
	let layers = [picture("field_cells.png", include_bytes!("energyfield/field_cells.png")), picture("field_flow.png", include_bytes!("energyfield/field_flow.png"))];
	for (z, mut cur) in layers.into_iter().enumerate() {
		let mut n = N;
		for mip_level in 0..MIPS {
			let origin = wgpu::Origin3d { x: 0, y: 0, z: z as u32 };
			env.queue.write_texture(
				wgpu::TexelCopyTextureInfo { texture: &tex, mip_level, origin, aspect: wgpu::TextureAspect::All },
				&cur,
				wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(n as u32 * 4), rows_per_image: Some(n as u32) },
				wgpu::Extent3d { width: n as u32, height: n as u32, depth_or_array_layers: 1 },
			);
			if n > 1 {
				cur = halved(&cur, n);
				n /= 2;
			}
		}
	}
	tex.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() })
}

struct Res {
	pipe: wgpu::RenderPipeline,
	ubuf: wgpu::Buffer,
	art: wgpu::TextureView,
	layout: wgpu::BindGroupLayout,
	samplers: [wgpu::Sampler; 2],
}

/// The copy of the solid scene the fields bend, with the group that reads it.
struct Back {
	tex: wgpu::Texture,
	bind: wgpu::BindGroup,
}

fn layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
	let entry = |binding, ty| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::VERTEX_FRAGMENT, ty, count: None };
	let pic = |view_dimension| wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension, multisampled: false };
	let sam = wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering);
	let entries = [
		entry(0, wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }),
		entry(1, pic(wgpu::TextureViewDimension::D2Array)),
		entry(2, sam),
		entry(3, pic(wgpu::TextureViewDimension::D2)),
		entry(4, sam),
	];
	device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("energy field"), entries: &entries })
}

impl Res {
	fn new(env: &FireEnv<'_>) -> Res {
		let device = env.device;
		let module = crate::viewer::registry::shader(&device, wgpu::ShaderModuleDescriptor { label: Some("energyfield"), source: wgpu::ShaderSource::Wgsl(crate::devtune::wgsl("energyfield", WGSL.into())) });
		let ubuf = device.create_buffer(&wgpu::BufferDescriptor { label: Some("energy field"), size: std::mem::size_of::<FU>() as u64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
		let layout = layout(device);
		let l0 = crate::viewer::registry::input(&env.pipeline, 0);
		let pl = crate::viewer::registry::layout(&device, &wgpu::PipelineLayoutDescriptor { label: Some("energy field"), bind_group_layouts: &[Some(&l0), Some(&layout), Some(env.partfx.soft_layout())], immediate_size: 0 });
		let bf = |src_factor, dst_factor| wgpu::BlendComponent { src_factor, dst_factor, operation: wgpu::BlendOperation::Add };
		use wgpu::BlendFactor::{One, OneMinusSrcAlpha};
		let (pre, add) = (bf(One, OneMinusSrcAlpha), bf(One, One));
		let targets = [
			Some(wgpu::ColorTargetState { format: env.format, blend: Some(wgpu::BlendState { color: pre, alpha: pre }), write_mask: wgpu::ColorWrites::ALL }),
			Some(wgpu::ColorTargetState { format: partfx::glow_format(), blend: Some(wgpu::BlendState { color: add, alpha: add }), write_mask: wgpu::ColorWrites::COLOR }),
		];
		let pipe = crate::viewer::registry::render(&device, &wgpu::RenderPipelineDescriptor {
			label: Some("energy field"),
			layout: Some(&pl),
			vertex: wgpu::VertexState { module: &module, entry_point: Some("vs_field"), compilation_options: Default::default(), buffers: &[] },
			fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some("fs_field"), compilation_options: Default::default(), targets: &targets }),
			primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
			depth_stencil: Some(wgpu::DepthStencilState { format: env.depth_format, depth_write_enabled: Some(false), depth_compare: Some(wgpu::CompareFunction::Less), stencil: Default::default(), bias: Default::default() }),
			multisample: wgpu::MultisampleState { count: msaa(), ..Default::default() },
			multiview_mask: None,
			cache: None,
		});
		let sampler = |mode| {
			device.create_sampler(&wgpu::SamplerDescriptor {
				label: Some("energy field"),
				address_mode_u: mode,
				address_mode_v: mode,
				mag_filter: wgpu::FilterMode::Linear,
				min_filter: wgpu::FilterMode::Linear,
				mipmap_filter: wgpu::MipmapFilterMode::Linear,
				anisotropy_clamp: 8,
				..Default::default()
			})
		};
		Res { pipe, ubuf, art: art(env), layout, samplers: [sampler(wgpu::AddressMode::Repeat), sampler(wgpu::AddressMode::ClampToEdge)] }
	}

	fn back(&self, device: &wgpu::Device, scene: &wgpu::Texture) -> Back {
		let tex = device.create_texture(&wgpu::TextureDescriptor {
			label: Some("scene behind the energy fields"),
			size: scene.size(),
			mip_level_count: 1,
			sample_count: 1,
			dimension: wgpu::TextureDimension::D2,
			format: scene.format(),
			usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
			view_formats: &[],
		});
		let view = tex.create_view(&Default::default());
		let e = |binding, resource| wgpu::BindGroupEntry { binding, resource };
		use wgpu::BindingResource as R;
		let entries = [e(0, self.ubuf.as_entire_binding()), e(1, R::TextureView(&self.art)), e(2, R::Sampler(&self.samplers[0])), e(3, R::TextureView(&view)), e(4, R::Sampler(&self.samplers[1]))];
		let bind = device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("energy field"), layout: &self.layout, entries: &entries });
		Back { tex, bind }
	}
}

/// Between the level pass and the particle pass: the scene copy the fields bend. `scene` = the resolved picture of the solid scene.
/// Returns whether `draw` may run in the pass that follows.
pub(in crate::viewer) fn prepare(env: &FireEnv<'_>, enc: &mut wgpu::CommandEncoder, scene: &wgpu::TextureView, can: bool) -> bool {
	if !crate::splitview::fx(true) {
		return false; // the Classic half keeps the game's own barriers
	}
	let can = can && option() && !pipe_guard::off(pipe_guard::Effect::Wfx) && scene.texture().usage().contains(wgpu::TextureUsages::COPY_SRC);
	let some = FRAME.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|f| f.strength > 0.0);
	let res = if can { RES.get_or_init(|| pipe_guard::guard(env.device, pipe_guard::Effect::Wfx, || Res::new(env))).as_ref() } else { None };
	DRAWN.store(res.is_some(), Ordering::Relaxed);
	let (Some(res), true) = (res, some) else { return false };
	let scene = scene.texture();
	let mut back = BACK.lock().unwrap_or_else(|e| e.into_inner());
	if back.as_ref().is_none_or(|b| b.tex.size() != scene.size() || b.tex.format() != scene.format()) {
		*back = Some(res.back(env.device, scene));
	}
	if let Some(b) = back.as_ref() {
		enc.copy_texture_to_texture(scene.as_image_copy(), b.tex.as_image_copy(), scene.size());
	}
	true
}

/// First in the particle pass (group 0 bound by the caller): everything of the pass lies over the fields.
pub(in crate::viewer) fn draw(pass: &mut wgpu::RenderPass<'_>, env: &FireEnv<'_>, cam: &Camera) {
	let back = BACK.lock().unwrap_or_else(|e| e.into_inner());
	let (Some(Some(res)), Some(back), Some(soft)) = (RES.get(), back.as_ref(), env.partfx.soft_bind()) else { return };
	let mut list: Vec<Field> = FRAME.lock().unwrap_or_else(|e| e.into_inner()).iter().filter(|f| f.strength > 0.0).copied().collect();
	let off = |f: &Field| dot(sub(f.centre, cam.pos.into()), sub(f.centre, cam.pos.into()));
	list.sort_by(|a, b| off(a).total_cmp(&off(b)));
	list.truncate(MAX);
	list.reverse(); // the far one first
	let time = EPOCH.get_or_init(std::time::Instant::now).elapsed().as_secs_f64() % 3600.0;
	let zero = Gpu1 { c: [0.0; 4], a: [0.0; 4], x: [0.0; 4], y: [0.0; 4], tint: [0.0; 4], hit: [[0.0; 4]; HITS] };
	let k = [knob("energy_bend", 1.0), knob("energy_light", 1.0), knob("energy_glass", 1.0), knob("energy_glow", 1.0)];
	let mut fu = FU { eye: [cam.pos[0], cam.pos[1], cam.pos[2], 0.0], t: [time as f32, knob("energy_rings", 1.7), 0.0, 0.0], k, f: [zero; MAX] };
	{
		let touch = TOUCH.lock().unwrap_or_else(|e| e.into_inner());
		let hits = touch.as_ref().map_or(&[][..], |t| &t.hits[..]);
		let cell = knob("energy_cell", 1.0);
		for (to, f) in fu.f.iter_mut().zip(&list) {
			*to = pack(f, hits, cell);
		}
	}
	env.queue.write_buffer(&res.ubuf, 0, bytemuck::bytes_of(&fu));
	pass.set_pipeline(&res.pipe);
	pass.set_bind_group(1, &back.bind, &[]);
	pass.set_bind_group(2, soft, &[]);
	pass.draw(0..VERTS, 0..list.len() as u32);
	crate::viewer::passtime::lap(pass, "energyfield");
}

pub(in crate::viewer) fn boot(env: &FireEnv<'_>) {
	if option() {
		let _ = RES.get_or_init(|| pipe_guard::guard(env.device, pipe_guard::Effect::Wfx, || Res::new(env)));
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn sheet() -> Field {
		Field { id: 7, shape: Shape::Round, centre: [10.0, 20.0, 5.0], axes: [[0.0, 1.0, 0.0], [8.0, 0.0, 0.0], [0.0, 0.0, 15.0]], rgb: [0.1, 0.2, 1.0], strength: 1.0 }
	}

	#[test]
	fn the_shader_validates() {
		let m = naga::front::wgsl::parse_str(WGSL).unwrap_or_else(|e| panic!("energyfield: {}", e.emit_to_string(WGSL)));
		naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all()).validate(&m).unwrap_or_else(|e| panic!("energyfield validates: {e:?}"));
		assert_eq!(std::mem::size_of::<FU>(), 48 + 144 * MAX);
	}

	#[test]
	fn a_shot_through_the_sheet_marks_its_place() {
		let f = sheet();
		let at = f.crossing([12.0, 19.0, 8.0], [12.0, 21.0, 8.0]).unwrap();
		assert!((at[0] - 2.0).abs() < 1e-4 && (at[1] - 3.0).abs() < 1e-4);
		assert_eq!(f.crossing([12.0, 18.0, 8.0], [12.0, 19.0, 8.0]), None, "in front of it");
		assert_eq!(f.crossing([17.9, 19.0, 18.0], [17.9, 21.0, 18.0]), None, "outside the round outline");
	}
}
