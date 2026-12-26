//! Everything the scene needs on the graphics card, made on a thread beside the game (`Res::new`), and the drawing of one picture.
use super::clip::{self, Clip, Part};
use super::cut::{self, Source, Tri};
use super::card::{Card, Mark, Text, MARKS};
use super::inner;
use super::fx::{self, Fx, Puff, Streak, PUFFS, STREAKS};
use super::pose;
use super::thin::{self, Shell, Thin};
use super::whole::{self, Closed};
use rac_formats::level::Texture;
use rac_formats::mesh::Mesh;
use std::collections::HashMap;
use std::ops::Range;

/// One weapon as the player has it: shape and textures (a page with its companion below it, or plain ones).
pub struct Weapon {
	pub mesh: Mesh,
	pub textures: HashMap<u32, Texture>,
	/// The model's number (`levelup.rs make` sets it).
	pub class: u32,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Vertex {
	p: [f32; 3],
	/// Low half: the place's number; high half: the material (levelup.wgsl `material`).
	code: u32,
	n: [i16; 4],
	uv: [f32; 2],
	seam: [i16; 4],
	/// Centimetres to the bent edges of the face (cut.rs `Corner::bend`).
	bend: [i16; 4],
}

const PAGE: u32 = 0;
const PICTURE: u32 = 1;
const FINISH: u32 = 2;
const CAP: u32 = 3;
const MECHANISM: u32 = 4;
const INSIDE: u32 = 13;
/// A window with a liquid behind it (viewer/liquid.rs): `bend` is the place in the liquid, the normal's fourth number its look.
const LIQUID: u32 = 14;
const FLOOR: u32 = 15;
/// Key of what needs no texture.
const BARE: u32 = u32::MAX;
/// Key of the fixed finishes: their colours lie in one small picture, a texel per finish.
const FINISHES: u32 = u32::MAX - 1;
const PALETTE: usize = 64;
const SHADOW: u32 = 2048;
const HDR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const AO: wgpu::TextureFormat = wgpu::TextureFormat::R8Unorm;
const WAY: wgpu::TextureFormat = wgpu::TextureFormat::Rg16Float;
/// The glow is made at this size.
const GLOW: (u32, u32) = (480, 270);
const SAMPLES: u32 = 4;
/// The equipment label on x (detail.rs `install`).
const LABEL: f32 = 1024.;

fn vertex(p: [f32; 3], n: [f32; 3], uv: [f32; 2], seam: [f32; 4], code: u32) -> Vertex {
	bent(p, n, uv, seam, [cut::FLAT; 3], code)
}

fn bent(p: [f32; 3], n: [f32; 3], uv: [f32; 2], seam: [f32; 4], bend: [f32; 3], code: u32) -> Vertex {
	let l = pose::dot(n, n).sqrt().max(1e-6);
	let s = |v: f32| (v.clamp(-1., 1.) * 32767.) as i16;
	Vertex { p, code, n: [s(n[0] / l), s(n[1] / l), s(n[2] / l), 0], uv, seam: [s(seam[0] / 40.), s(seam[1] / 40.), s(seam[2] / 40.), s(seam[3] / 40.)], bend: [s(bend[0] / 10.), s(bend[1] / 10.), s(bend[2] / 10.), 0] }
}

/// Material and place on its picture of a corner.
fn place(uv: [f32; 2]) -> (u32, [f32; 2]) {
	use crate::viewer::studio::body_page as page;
	let x = uv[0] - LABEL;
	if page::on_page(uv) {
		(PAGE, [x - page::AT, uv[1]])
	} else {
		(PICTURE, [if uv[0] > 900. { x } else { uv[0] }, uv[1]])
	}
}

struct Run {
	key: u32,
	corners: Range<u32>,
}

/// What was cut, for the log.
#[derive(Default, Debug)]
pub struct Count {
	pub triangles: usize,
	pub caps: usize,
	pub finishes: usize,
	/// Different colours among them.
	pub colours: usize,
	pub inside: usize,
	/// Pieces without a face.
	pub empty: usize,
}

/// The colours of the fixed finishes, in the order they were met; the fourth byte is the material (stage3 `finish::colour`).
#[derive(Default)]
struct Palette(Vec<[u8; 4]>);

impl Palette {
	/// Middle of the texel with the finish of this face, if it has one. A finish covers a whole face: its middle decides.
	fn place(&mut self, t: &Tri) -> Option<[f32; 2]> {
		let uv = std::array::from_fn(|k| t.c.iter().map(|c| c.uv[k]).sum::<f32>() / 3.);
		let coded = uv[1] < -9. && !crate::viewer::studio::body_page::on_page(uv);
		let found = crate::ui::stage3::finish::colour(uv);
		let ([r, g, b], m) = found.or(coded.then_some(([137; 3], 4)))?;
		let c = [r & 0xfc, g & 0xfc, b & 0xfc, m * 32];
		let i = self.0.iter().position(|x| *x == c).unwrap_or_else(|| {
			self.0.push(c);
			self.0.len() - 1
		}).min(PALETTE * PALETTE - 1);
		Some([((i % PALETTE) as f32 + 0.5) / PALETTE as f32, ((i / PALETTE) as f32 + 0.5) / PALETTE as f32])
	}
	fn texture(mut self) -> Texture {
		self.0.resize(PALETTE * PALETTE, [128; 4]);
		Texture { w: PALETTE, h: PALETTE, rgba: self.0 }
	}
}

/// Is this face a lit window (the page's companion says how much it glows)?
fn glows(w: &Weapon, t: &Tri) -> bool {
	let uv = std::array::from_fn(|k| t.c.iter().map(|c| c.uv[k]).sum::<f32>() / 3.);
	let (PAGE, [u, v]) = place(uv) else { return false };
	let Some(p) = t.key.and_then(|k| w.textures.get(&(k & rac_formats::mobies::KEY_MASK))) else { return false };
	let at = |v: f32, n: usize| ((v.rem_euclid(1.) * n as f32) as usize).min(n.max(1) - 1);
	p.rgba.get(at(v + 0.5, p.h) * p.w + at(u, p.w)).is_some_and(|c| c[2] > 50)
}

/// Corners sorted by texture, and what is met on the way.
#[derive(Default)]
struct Sorted {
	groups: std::collections::BTreeMap<u32, Vec<Vertex>>,
	palette: Palette,
	count: Count,
	/// The liquid windows of the two weapons.
	wet: [Option<super::wet::Wet>; 2],
}

impl Sorted {
	/// A face of the weapon's side; `skin` = false: the face of a cut. `at`: its place in the buffer.
	fn face(&mut self, t: &Tri, skin: bool, side: usize, at: u32, seams: [[f32; 4]; 3]) {
		// Two weapons can use the same texture key: the second one's keys are moved.
		let key = |k: u32| (k & rac_formats::mobies::KEY_MASK) | (side as u32) << 30;
		let k = t.key.filter(|_| skin);
		let finish = k.and_then(|_| self.palette.place(t));
		let wet = self.wet[side].as_ref().zip(k);
		let glass = finish.is_none() && wet.is_some_and(|(w, k)| w.takes(t, k));
		for (c, s) in t.c.iter().zip(seams) {
			let (kind, uv) = if let Some(at) = finish { (FINISH, at) } else if glass { (LIQUID, place(c.uv).1) } else if k.is_some() { place(c.uv) } else { (CAP, if t.key.is_none() { c.uv } else { [0.; 2] }) };
			let group = if kind == PAGE || kind == PICTURE || kind == LIQUID { key(k.unwrap_or(0)) } else if kind == FINISH { FINISHES } else { BARE };
			self.count.caps += usize::from(kind == CAP);
			self.count.finishes += usize::from(kind == FINISH);
			let mut v = bent(c.p, c.n, uv, s, if glass { [0.; 3] } else { c.bend }, at | (kind | (side as u32) << 4) << 16);
			if let Some((w, _)) = wet {
				w.mark(&mut v.n[3], &mut v.bend, c.p, glass);
			}
			self.groups.entry(group).or_default().push(v);
		}
	}

	/// The sorted corners go behind `all`.
	fn runs(&mut self, all: &mut Vec<Vertex>) -> Result<Vec<Run>, String> {
		std::mem::take(&mut self.groups).into_iter().map(|(key, v)| {
			if v.len() % 3 != 0 {
				return Err("a face with two materials".into());
			}
			let from = all.len() as u32;
			all.extend(v);
			Ok(Run { key, corners: from..all.len() as u32 })
		}).collect()
	}
}

/// Everything of the two weapons.
struct Made {
	corners: Vec<Vertex>,
	/// The pieces; the uncut body before; the one after.
	runs: [Vec<Run>; 3],
	finishes: Texture,
	/// Per frame: how far the weapon rises.
	rise: Vec<f32>,
	fit: super::fit::Fit,
	show: Vec<[u16; 2]>,
	metal: Vec<super::hits::Metal>,
	count: Count,
}

type Cut = (Vec<Tri>, Vec<inner::Point>, Vec<[f32; 3]>);

/// All corners of the pieces and of the two uncut bodies. `body`: the place of the first of those; `known`: what thin.rs found before.
fn pieces(clip: &Clip, weapons: [&Weapon; 2], body: u32, parts: &[Part], known: Option<Thin>) -> Result<Made, String> {
	let mut src = Vec::new();
	for (w, t) in weapons.iter().zip(&clip.tables) {
		let m = &w.mesh;
		src.push(Source::new(&m.positions, &m.normals, &m.uvs, &m.faces, t).ok_or("the installed weapon has another shape than the clip knows")?);
	}
	let works = clip.instances.iter().map(|i| i.place[0][3]).fold((f32::MAX, f32::MIN), |e, x| (e.0.min(x), e.1.max(x)));
	let whole = || src.iter().map(|s| s.all().map(|t| t.c.map(|c| c.p)).collect::<Vec<_>>());
	let shells: Vec<Shell> = whole().map(|b| Shell::new(&b)).collect();
	let mut cut: Vec<Cut> = std::thread::scope(|s| {
		let n = std::thread::available_parallelism().map_or(2, |n| n.get() / 4).clamp(1, 4);
		let (src, shells) = (&src, &shells);
		let jobs: Vec<_> = (0..n).map(|j| s.spawn(move || clip.pieces.iter().enumerate().skip(j).step_by(n).map(|(i, p)| {
				let t = cut::piece(&src[p.side], p, clip.axis_z);
				let lit: Vec<bool> = t.iter().map(|t| glows(weapons[p.side], t)).collect();
				let hull = whole::hull(&t);
				let inside = inner::frame(p, &t, &lit, clip.axis_z, works, i, &|q| shells[p.side].hides(q) && thin::within(&hull, q));
				(i, (t, inside, hull))
			}).collect::<Vec<_>>())).collect();
		let mut all: Vec<Cut> = vec![Default::default(); clip.pieces.len()];
		for j in jobs {
			for (i, t) in j.join().unwrap_or_default() {
				all[i] = t;
			}
		}
		all
	});
	let thin = known.filter(|k| k.show.len() == pose::count(clip)).unwrap_or_else(|| {
		let t0 = std::time::Instant::now();
		let shapes: Vec<_> = cut.iter().map(|c| (c.0.as_slice(), c.1.as_slice())).collect();
		let bodies: Vec<_> = whole().collect();
		let t = thin::check(clip, &shapes, [&bodies[0], &bodies[1]], parts, &Closed::of(clip));
		eprintln!("levelup: no .thin file beside the clip, looked for parts out of thin air in {:.2} s; the clip's own: {:?}", t0.elapsed().as_secs_f32(), t.fault);
		t
	});
	for &(i, tag) in &thin.out {
		let Some(c) = cut.get_mut(i as usize) else { continue };
		if tag == thin::INSIDE { c.1.clear() } else { c.0.retain(|t| t.cut != tag) }
	}
	let wet = weapons.map(super::wet::Wet::of);
	let (mut s, mut hulls) = (Sorted { wet, ..Default::default() }, Vec::with_capacity(cut.len()));
	let mut metal = Vec::new();
	for (i, (p, (tris, inside, hull))) in clip.pieces.iter().zip(cut).enumerate() {
		hulls.push(hull);
		super::hits::sample(i as u32, tris.iter().filter(|t| t.key.is_some() && !glows(weapons[p.side], t)), &mut metal);
		// A small piece can have no face in one of the two installed qualities; many of them = the clip is for another shape.
		if tris.is_empty() {
			s.count.empty += 1;
			if s.count.empty * 20 > clip.pieces.len() {
				return Err(format!("piece {i} is empty, and {} before it", s.count.empty - 1));
			}
			continue;
		}
		s.count.triangles += tris.len();
		s.count.inside += inside.len() / 3;
		s.groups.entry(BARE).or_default().extend(inside.into_iter().map(|(at, n, what)| vertex(at, n, [f32::from(what), 0.], [cut::FLAT; 4], i as u32 | INSIDE << 16)));
		for t in tris {
			// A face of the weapon that lies in a cut is a cut face too.
			let flat = cut::lies_in(&t, &p.planes);
			let t = if flat { cut::even(t) } else { t };
			s.face(&t, !flat, p.side, i as u32, t.c.map(|c| cut::seam(c.p, &p.planes)));
		}
	}
	let mut corners = Vec::new();
	let first = s.runs(&mut corners)?;
	let count = std::mem::take(&mut s.count);
	let mut bodies = [Vec::new(), Vec::new()];
	for (side, runs) in bodies.iter_mut().enumerate() {
		for t in src[side].all() {
			s.face(&t, true, side, body + side as u32, [[cut::FLAT; 4]; 3]);
		}
		*runs = s.runs(&mut corners)?;
	}
	let [a, b] = bodies;
	let count = Count { caps: count.caps / 3, finishes: count.finishes / 3, colours: s.palette.0.len(), ..count };
	let rise = whole::rise(clip, &hulls, FLOOR_Z + FLOOR_ROOM);
	Ok(Made { corners, runs: [first, a, b], finishes: s.palette.texture(), fit: super::fit::Fit::of(clip, &hulls, &rise), rise, show: thin.show, metal, count })
}

/// The same part at many places: corners, places in the buffer.
struct Many {
	corners: Range<u32>,
	places: Range<u32>,
}

/// Parts of the mechanism and the floor. The places of one part lie together: `order` gives, per place behind the pieces, its number in
/// `pose::Pose`.
fn mechanism(clip: &Clip, parts: &[Part], v: &mut Vec<Vertex>) -> (Vec<Many>, Vec<usize>) {
	let first = clip.pieces.len();
	let mut of: Vec<(usize, usize)> = clip.instances.iter().enumerate().map(|(i, x)| (x.part, first + i)).collect();
	let bars = first + clip.instances.len();
	of.extend((0..clip.rods.len() * pose::BARS).map(|i| (pose::bar_part(clip, parts.len(), i), bars + i)));
	let arms = bars + clip.rods.len() * pose::BARS;
	of.extend(clip.arms.iter().enumerate().map(|(i, a)| (a.part, arms + i)));
	of.sort_unstable();
	let mut many = Vec::new();
	for (k, part) in parts.iter().enumerate() {
		let (a, b) = (of.partition_point(|x| x.0 < k), of.partition_point(|x| x.0 <= k));
		if a == b {
			continue;
		}
		let from = v.len() as u32;
		for f in &part.faces {
			for &c in f {
				v.push(vertex(part.points[c as usize], part.normals[c as usize], [0.; 2], [9.; 4], (MECHANISM + u32::from(part.material)) << 16));
			}
		}
		many.push(Many { corners: from..v.len() as u32, places: (first + a) as u32..(first + b) as u32 });
	}
	(many, of.into_iter().map(|x| x.1).collect())
}

/// Where the floor lies, and how far above it everything stays.
const FLOOR_Z: f32 = -0.38;
const FLOOR_ROOM: f32 = 0.03;

/// The round floor: a flat top and its rim, in the room's own frame.
fn floor(v: &mut Vec<Vertex>, place: u32, z0: f32) {
	const N: usize = 160;
	let at = |i: usize, r: f32| {
		let (s, c) = (i as f32 / N as f32 * std::f32::consts::TAU).sin_cos();
		([0.42 + r * c, r * s], [c, s])
	};
	let code = place | FLOOR << 16;
	for i in 0..N {
		let ((a, na), (b, nb)) = (at(i, 0.92), at(i + 1, 0.92));
		let top = |p: [f32; 2]| vertex([p[0], p[1], z0], [0., 0., 1.], [0.; 2], [9.; 4], code);
		v.extend([top([0.42, 0.]), top(a), top(b)]);
		let side = |p: [f32; 2], n: [f32; 2], z: f32| vertex([p[0], p[1], z], [n[0], n[1], 0.], [0.; 2], [9.; 4], code);
		let low = z0 - 0.05;
		v.extend([side(a, na, z0), side(a, na, low), side(b, nb, low), side(a, na, z0), side(b, nb, low), side(b, nb, z0)]);
	}
}

/// A texture that waits for its first picture: the bytes of every step down lie in `from`.
struct Upload {
	from: wgpu::Buffer,
	to: wgpu::Texture,
	steps: Vec<(u64, u32, u32, u32)>,
}

fn upload(d: &wgpu::Device, t: &Texture) -> Option<(Upload, wgpu::TextureView)> {
	let (mut w, mut h) = (t.w, t.h);
	if w == 0 || h == 0 || w > 8192 || h > 8192 || t.rgba.len() != w * h {
		return None;
	}
	let size = wgpu::Extent3d { width: w as u32, height: h as u32, depth_or_array_layers: 1 };
	let (mut bytes, mut steps, mut now) = (Vec::<u8>::new(), Vec::new(), t.rgba.clone());
	loop {
		let row = (w * 4).next_multiple_of(256);
		steps.push((bytes.len() as u64, row as u32, w as u32, h as u32));
		for y in 0..h {
			bytes.extend_from_slice(bytemuck::cast_slice(&now[y * w..][..w]));
			bytes.resize(bytes.len() + row - w * 4, 0);
		}
		// Halves only while both halves of a page stay apart.
		if w < 8 || h < 8 || w % 2 != 0 || h % 4 != 0 {
			break;
		}
		let next: Vec<[u8; 4]> = (0..w * h / 4).map(|i| {
			let (x, y) = (i % (w / 2) * 2, i / (w / 2) * 2);
			std::array::from_fn(|k| ([0, 1, w, w + 1].iter().map(|o| u32::from(now[y * w + x + o][k])).sum::<u32>().div_ceil(4).min(255)) as u8)
		}).collect();
		(now, w, h) = (next, w / 2, h / 2);
	}
	let to = d.create_texture(&wgpu::TextureDescriptor { label: Some("levelup page"), size, mip_level_count: steps.len() as u32, sample_count: 1, dimension: wgpu::TextureDimension::D2, format: wgpu::TextureFormat::Rgba8Unorm, usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST, view_formats: &[] });
	let from = filled(d, "levelup page bytes", &bytes, wgpu::BufferUsages::COPY_SRC);
	let view = to.create_view(&Default::default());
	Some((Upload { from, to, steps }, view))
}

fn filled(d: &wgpu::Device, label: &str, bytes: &[u8], usage: wgpu::BufferUsages) -> wgpu::Buffer {
	use wgpu::util::DeviceExt;
	d.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: Some(label), contents: bytes, usage })
}

struct Pipes {
	shadow: [wgpu::RenderPipeline; LIGHTS],
	depth: wgpu::RenderPipeline,
	main: wgpu::RenderPipeline,
	ao: wgpu::RenderPipeline,
	blur: wgpu::RenderPipeline,
	shutter: wgpu::RenderPipeline,
	bright: wgpu::RenderPipeline,
	/// Three widths, each along and across.
	glow: [[wgpu::RenderPipeline; 2]; 3],
	line: wgpu::RenderPipeline,
	post: wgpu::RenderPipeline,
	puff: wgpu::RenderPipeline,
	streak: wgpu::RenderPipeline,
	mark: wgpu::RenderPipeline,
	frame: wgpu::BindGroupLayout,
	page: wgpu::BindGroupLayout,
	light: wgpu::BindGroupLayout,
	full: wgpu::BindGroupLayout,
}

fn entry(binding: u32, visibility: wgpu::ShaderStages, ty: wgpu::BindingType) -> wgpu::BindGroupLayoutEntry {
	wgpu::BindGroupLayoutEntry { binding, visibility, ty, count: None }
}

impl Pipes {
	fn new(d: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
		use wgpu::{BindingType as B, ShaderStages as S, TextureSampleType as T};
		let picture = |t| B::Texture { sample_type: t, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false };
		let buffer = |ty| B::Buffer { ty, has_dynamic_offset: false, min_binding_size: None };
		let layout = |label, entries: &[wgpu::BindGroupLayoutEntry]| d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some(label), entries });
		let real = T::Float { filterable: true };
		let frame = layout("levelup frame", &[entry(0, S::VERTEX_FRAGMENT, buffer(wgpu::BufferBindingType::Uniform)), entry(1, S::VERTEX, buffer(wgpu::BufferBindingType::Storage { read_only: true }))]);
		let page = layout("levelup page", &[entry(0, S::FRAGMENT, picture(real)), entry(1, S::FRAGMENT, B::Sampler(wgpu::SamplerBindingType::Filtering))]);
		let light = layout("levelup light", &[entry(0, S::FRAGMENT, picture(T::Depth)), entry(1, S::FRAGMENT, picture(T::Depth)), entry(2, S::FRAGMENT, B::Sampler(wgpu::SamplerBindingType::Comparison)), entry(3, S::FRAGMENT, picture(real)), entry(4, S::FRAGMENT, picture(T::Depth)), entry(5, S::FRAGMENT, picture(T::Depth))]);
		let full = layout("levelup full", &[entry(0, S::FRAGMENT, picture(T::Depth)), entry(1, S::FRAGMENT, picture(real)), entry(2, S::FRAGMENT, picture(real)), entry(3, S::FRAGMENT, B::Sampler(wgpu::SamplerBindingType::Filtering)), entry(4, S::FRAGMENT, picture(real))]);
		let module = |label, src: &str| crate::viewer::registry::shader(d, wgpu::ShaderModuleDescriptor { label: Some(label), source: wgpu::ShaderSource::Wgsl(crate::devtune::wgsl(label, src.into())) });
		let scene = module("levelup", &[concat!(include_str!("common.wgsl"), include_str!("levelup.wgsl")), &crate::viewer::liquid::source()].concat());
		let post = module("levelup_post", concat!(include_str!("common.wgsl"), include_str!("post.wgsl")));
		let effects = module("levelup_fx", concat!(include_str!("common.wgsl"), include_str!("fx.wgsl")));
		let chain = |groups: &[&wgpu::BindGroupLayout]| {
			let groups: Vec<_> = groups.iter().map(|g| Some(*g)).collect();
			d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("levelup"), bind_group_layouts: &groups, immediate_size: 0 })
		};
		let (bare, lit, whole) = (chain(&[&frame]), chain(&[&frame, &page, &light]), chain(&[&frame, &full]));
		let attributes = wgpu::vertex_attr_array![0 => Float32x3, 1 => Uint32, 2 => Snorm16x4, 3 => Float32x2, 4 => Snorm16x4, 5 => Snorm16x4];
		let solid = |vs: &str, fs: Option<&str>, layout: &wgpu::PipelineLayout, samples: u32, bias: i32| {
			let targets = [Some(wgpu::ColorTargetState { format: if samples == 1 { WAY } else { HDR }, blend: None, write_mask: wgpu::ColorWrites::ALL })];
			crate::viewer::registry::render(d, &wgpu::RenderPipelineDescriptor {
				label: Some("levelup"),
				layout: Some(layout),
				vertex: wgpu::VertexState { module: &scene, entry_point: Some(vs), compilation_options: Default::default(), buffers: &[Some(wgpu::VertexBufferLayout { array_stride: size_of::<Vertex>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &attributes })] },
				fragment: fs.map(|f| wgpu::FragmentState { module: &scene, entry_point: Some(f), compilation_options: Default::default(), targets: &targets }),
				primitive: Default::default(),
				depth_stencil: Some(wgpu::DepthStencilState { format: DEPTH, depth_write_enabled: Some(true), depth_compare: Some(wgpu::CompareFunction::LessEqual), stencil: Default::default(), bias: wgpu::DepthBiasState { constant: bias, slope_scale: if bias == 0 { 0. } else { 1.5 }, clamp: 0. } }),
				multisample: wgpu::MultisampleState { count: samples, ..Default::default() },
				multiview_mask: None,
				cache: None,
			})
		};
		let sum = |src, dst| wgpu::BlendComponent { src_factor: src, dst_factor: dst, operation: wgpu::BlendOperation::Add };
		use wgpu::BlendFactor as F;
		let more = wgpu::BlendState { color: sum(F::One, F::One), alpha: sum(F::One, F::One) };
		// Two sparks over each other are not twice as bright.
		let most = |operation| wgpu::BlendComponent { src_factor: F::One, dst_factor: F::One, operation };
		let hot = wgpu::BlendState { color: most(wgpu::BlendOperation::Max), alpha: most(wgpu::BlendOperation::Max) };
		let over = wgpu::BlendState { color: sum(F::One, F::OneMinusSrcAlpha), alpha: sum(F::One, F::OneMinusSrcAlpha) };
		let flat = |vs: (&wgpu::ShaderModule, &str), fs: &str, format, blend, buffers: &[Option<wgpu::VertexBufferLayout<'_>>]| crate::viewer::registry::render(d, &wgpu::RenderPipelineDescriptor {
			label: Some("levelup full"),
			layout: Some(&whole),
			vertex: wgpu::VertexState { module: vs.0, entry_point: Some(vs.1), compilation_options: Default::default(), buffers },
			fragment: Some(wgpu::FragmentState { module: vs.0, entry_point: Some(fs), compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })] }),
			primitive: Default::default(),
			depth_stencil: None,
			multisample: Default::default(),
			multiview_mask: None,
			cache: None,
		});
		let screen = |fs: &str, format| flat((&post, "vs_full"), fs, format, None, &[]);
		let onto = |fs: &str| flat((&post, "vs_full"), fs, HDR, Some(more), &[]);
		let streak = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32, 2 => Float32x3, 3 => Float32];
		let puff = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x3, 3 => Float32x3, 4 => Float32x3, 5 => Float32x3];
		let mark = wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4, 3 => Float32x4];
		let of = |size: usize, step_mode, attributes| [Some(wgpu::VertexBufferLayout { array_stride: size as u64, step_mode, attributes })];
		Self {
			shadow: ["vs_shadow0", "vs_shadow1", "vs_shadow2", "vs_shadow3"].map(|vs| solid(vs, None, &bare, 1, 2)),
			depth: solid("vs_depth", Some("fs_depth"), &bare, 1, 0),
			main: solid("vs_main", Some("fs_main"), &lit, SAMPLES, 0),
			ao: screen("fs_ao", AO),
			blur: screen("fs_blur", AO),
			shutter: screen("fs_shutter", HDR),
			bright: screen("fs_bright", HDR),
			glow: [[screen("fs_h1", HDR), onto("fs_v1")], [screen("fs_h2", HDR), onto("fs_v2")], [screen("fs_h3", HDR), onto("fs_v3")]],
			line: onto("fs_line"),
			post: screen("fs_post", format),
			puff: flat((&effects, "vs_puff"), "fs_puff", HDR, Some(over), &of(size_of::<Puff>(), wgpu::VertexStepMode::Instance, &puff)),
			streak: flat((&effects, "vs_streak"), "fs_streak", HDR, Some(hot), &of(size_of::<Streak>(), wgpu::VertexStepMode::Vertex, &streak)),
			mark: flat((&post, "vs_mark"), "fs_mark", format, Some(wgpu::BlendState::ALPHA_BLENDING), &of(size_of::<Mark>(), wgpu::VertexStepMode::Vertex, &mark)),
			frame,
			page,
			light,
			full,
		}
	}
}

/// What depends on the size of the picture.
struct Targets {
	size: (u32, u32),
	depth: wgpu::TextureView,
	depth_many: wgpu::TextureView,
	hdr_many: wgpu::TextureView,
	/// The light picture, and the same after the shutter.
	hdr: [wgpu::TextureView; 2],
	way: wgpu::TextureView,
	ao: [wgpu::TextureView; 2],
	/// Bright places, a step between, the finished glow.
	glow: [wgpu::TextureView; 3],
	ao_in: wgpu::BindGroup,
	blur_in: wgpu::BindGroup,
	shutter_in: wgpu::BindGroup,
	bright_in: wgpu::BindGroup,
	glow_in: [wgpu::BindGroup; 2],
	post_in: wgpu::BindGroup,
	light: wgpu::BindGroup,
}

fn target(d: &wgpu::Device, (w, h): (u32, u32), format: wgpu::TextureFormat, samples: u32) -> wgpu::TextureView {
	let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | if samples == 1 { wgpu::TextureUsages::TEXTURE_BINDING } else { wgpu::TextureUsages::empty() };
	d.create_texture(&wgpu::TextureDescriptor { label: Some("levelup target"), size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 }, mip_level_count: 1, sample_count: samples, dimension: wgpu::TextureDimension::D2, format, usage, view_formats: &[] }).create_view(&Default::default())
}

pub struct Res {
	pipes: Pipes,
	corners: wgpu::Buffer,
	/// The pieces; the uncut body before; the one after.
	runs: [Vec<(wgpu::BindGroup, Range<u32>)>; 3],
	closed: Closed,
	/// Per frame, for `clip.root` (levelup.rs `make`).
	pub rise: Vec<f32>,
	/// For `clip.fit`, the same way.
	pub fit: Option<super::fit::Fit>,
	/// For `clip.show`.
	pub show: Vec<[u16; 2]>,
	many: Vec<Many>,
	floor: Range<u32>,
	order: Vec<usize>,
	uniform: wgpu::Buffer,
	places: wgpu::Buffer,
	frame: wgpu::BindGroup,
	shadow: [wgpu::TextureView; LIGHTS],
	compare: wgpu::Sampler,
	uploads: Vec<Upload>,
	targets: Option<Targets>,
	/// Sparks and steam (`sparks`), and until then what they are made from: the finished weapon's points, the pieces' skins.
	fx: Option<Fx>,
	raw: (Vec<[f32; 3]>, Vec<super::hits::Metal>),
	/// Streaks, puffs, marks.
	moving: [wgpu::Buffer; 3],
	smooth: wgpu::Sampler,
	card: Option<Card>,
	letters: wgpu::TextureView,
	format: wgpu::TextureFormat,
	pub count: Count,
}

/// Lamps with a shadow: the key, the cold rim, the warm rim, the strip above.
const LIGHTS: usize = 4;
const UNIFORM: usize = 16 * (2 + LIGHTS) + 4 * 6 + 4 * 4 + 4 * 8 + 16 * 6;

/// Place, colour, watts, width, height.
type Lamp = ([f32; 3], [f32; 3], f32, f32, f32);

/// The film's lamps at one time (seconds of the film). The first is a round spot that moves, the others are flat; all look at the middle.
fn lamps(film: f32, breath: f32) -> [Lamp; 5] {
	let k = (film / 4.).clamp(0., 1.);
	let d = 1. - 0.30 * breath;
	[
		([-0.7 + 0.5 * k * k * (3. - 2. * k), -1.9, 1.65], [1., 0.90, 0.78], 150. * d, 0.2, 0.2),
		([-0.5, 1.7, 1.25], [0.42, 0.72, 1.], 120. * d, 1.5, 0.30),
		([1.9, 1.25, 0.55], [1., 0.50, 0.20], 55. * d, 0.25, 1.3),
		([0.35, 0.25, 1.8], [0.75, 0.86, 1.], 26. * d, 1.7, 0.10),
		([0.3, -0.9, -0.36], [0.20, 0.45, 1.], 16., 1.6, 0.25),
	]
}
const LOOK_AT: [f32; 3] = [0.42, 0., 0.2];

/// Right, up and back (away from the point) of something at `p` that looks at the middle.
fn aim(p: [f32; 3]) -> [[f32; 3]; 3] {
	let one = |v: [f32; 3]| v.map(|x| x / pose::dot(v, v).sqrt().max(1e-6));
	let back = one(std::array::from_fn(|k| p[k] - LOOK_AT[k]));
	let right = one(pose::cross([0., 0., 1.], back));
	[right, pose::cross(back, right), back]
}

fn shadow_matrix(p: [f32; 3]) -> [f32; 16] {
	const TAN: f32 = 0.40;
	let ([x, y, z], (near, far)) = (aim(p), (0.8, 5.0));
	let k = far / (far - near);
	let row = |a: [f32; 3], s: f32| [a[0] * s, a[1] * s, a[2] * s, -pose::dot(a, p) * s];
	let (rx, ry, rz) = (row(x, 1. / TAN), row(y, 1. / TAN), row(z, -1.));
	let rows = [rx, ry, [k * rz[0], k * rz[1], k * rz[2], k * rz[3] - k * near], rz];
	std::array::from_fn(|i| rows[i % 4][i / 4])
}

impl Res {
	/// On a thread beside the game: cuts, buffers, pages, pipelines, targets for `size`.
	pub fn new(d: &wgpu::Device, format: wgpu::TextureFormat, size: (u32, u32), clip: &Clip, parts: &[Part], weapons: [&Weapon; 2], known: Option<Thin>) -> Result<Self, String> {
		if !clip::fits(clip, parts) {
			return Err("the mechanism has not every part".into());
		}
		let last = pose::count(clip);
		if last + 3 >= 0xffff {
			return Err("too many places".into());
		}
		let parts: Vec<Part> = parts.iter().cloned().chain(clip::cables()).collect();
		let Made { corners: mut v, runs, finishes, rise, fit, show, metal, count } = pieces(clip, weapons, last as u32 + 1, &parts, known)?;
		let closed = Closed::of(clip);
		eprintln!("levelup: closed until {:.2} s and from {:.2} s (lock {:.2}), rises by {:.3}", closed.before, closed.after, clip.lock, rise.iter().fold(0., |a: f32, &b| a.max(b)));
		let (many, order) = mechanism(clip, &parts, &mut v);
		let from = v.len() as u32;
		if clip.pieces.len() + order.len() != last {
			return Err("the places do not add up".into());
		}
		floor(&mut v, last as u32, FLOOR_Z);
		let floor = from..v.len() as u32;
		let pipes = Pipes::new(d, format);
		let sampler = d.create_sampler(&wgpu::SamplerDescriptor { label: Some("levelup"), address_mode_u: wgpu::AddressMode::Repeat, address_mode_v: wgpu::AddressMode::Repeat, mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, mipmap_filter: wgpu::MipmapFilterMode::Linear, anisotropy_clamp: 8, ..Default::default() });
		let mut uploads = Vec::new();
		let mut pages: HashMap<u32, wgpu::BindGroup> = HashMap::new();
		let mut bound = [Vec::new(), Vec::new(), Vec::new()];
		let bare = Texture { w: 4, h: 4, rgba: vec![[128; 4]; 16] };
		for (set, r) in runs.into_iter().enumerate().flat_map(|(i, r)| r.into_iter().map(move |r| (i, r))) {
			if let Some(page) = pages.get(&r.key) {
				bound[set].push((page.clone(), r.corners));
				continue;
			}
			let t = match r.key {
				BARE => &bare,
				FINISHES => &finishes,
				k => weapons[(k >> 30 & 1) as usize].textures.get(&(k & rac_formats::mobies::KEY_MASK)).unwrap_or(&bare),
			};
			let (up, view) = upload(d, t).ok_or("a texture of no size")?;
			uploads.push(up);
			let page = d.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("levelup page"), layout: &pipes.page, entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) }] });
			bound[set].push((page.clone(), r.corners));
			pages.insert(r.key, page);
		}
		let empty = |label, size: usize, usage| d.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: size as u64, usage: usage | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
		let uniform = empty("levelup uniform", UNIFORM * 4, wgpu::BufferUsages::UNIFORM);
		let places = empty("levelup places", (last + 3) * 96, wgpu::BufferUsages::STORAGE);
		let frame = d.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("levelup frame"), layout: &pipes.frame, entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() }, wgpu::BindGroupEntry { binding: 1, resource: places.as_entire_binding() }] });
		let compare = d.create_sampler(&wgpu::SamplerDescriptor { label: Some("levelup shadow"), mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, compare: Some(wgpu::CompareFunction::LessEqual), ..Default::default() });
		let shadow = std::array::from_fn(|_| target(d, (SHADOW, SHADOW), DEPTH, 1));
		let corners = filled(d, "levelup corners", bytemuck::cast_slice(&v), wgpu::BufferUsages::VERTEX);
		let raw = (weapons[1].mesh.positions.iter().map(|&p| cut::frame(p)).collect(), metal);
		let moving = [empty("levelup streaks", STREAKS * size_of::<Streak>(), wgpu::BufferUsages::VERTEX), empty("levelup puffs", PUFFS * size_of::<Puff>(), wgpu::BufferUsages::VERTEX), empty("levelup marks", MARKS * size_of::<Mark>(), wgpu::BufferUsages::VERTEX)];
		let smooth = d.create_sampler(&wgpu::SamplerDescriptor { label: Some("levelup smooth"), mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() });
		let letters = target(d, (4, 4), AO, 1);
		let mut r = Self { closed, rise, fit: Some(fit), show, fx: None, raw, moving, smooth, card: None, letters, pipes, corners, runs: bound, many, floor, order, uniform, places, frame, shadow, compare, uploads, targets: None, format, count };
		r.fit(d, size);
		Ok(r)
	}

	/// Sparks and steam, once the clip has its last places (levelup.rs `make`).
	pub fn sparks(&mut self, clip: &Clip) {
		let (points, metal) = std::mem::take(&mut self.raw);
		self.fx = Some(Fx::new(clip, FLOOR_Z, points.into_iter(), metal));
	}

	fn fit(&mut self, d: &wgpu::Device, size: (u32, u32)) {
		if self.targets.as_ref().is_some_and(|t| t.size == size) {
			return;
		}
		let hdr = [target(d, size, HDR, 1), target(d, size, HDR, 1)];
		let (depth, way) = (target(d, size, DEPTH, 1), target(d, size, WAY, 1));
		let ao = [target(d, size, AO, 1), target(d, size, AO, 1)];
		let glow = [target(d, GLOW, HDR, 1), target(d, GLOW, HDR, 1), target(d, GLOW, HDR, 1)];
		// Slots a step does not read take the letters: nobody writes those.
		let full = |a: &wgpu::TextureView, b: &wgpu::TextureView| {
			let view = |binding, v| wgpu::BindGroupEntry { binding, resource: wgpu::BindingResource::TextureView(v) };
			d.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("levelup full"), layout: &self.pipes.full, entries: &[view(0, &depth), view(1, a), view(2, b), wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&self.smooth) }, view(4, &self.letters)] })
		};
		let light = d.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("levelup light"), layout: &self.pipes.light, entries: &[
			wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&self.shadow[0]) },
			wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&self.shadow[1]) },
			wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.compare) },
			wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&ao[1]) },
			wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&self.shadow[2]) },
			wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(&self.shadow[3]) },
		] });
		let none = &self.letters;
		let (ao_in, blur_in, shutter_in) = (full(none, none), full(&ao[0], none), full(&hdr[0], &way));
		let (bright_in, glow_in, post_in) = (full(&hdr[1], none), [full(&glow[0], none), full(&glow[1], none)], full(&hdr[1], &glow[2]));
		self.targets = Some(Targets { size, depth_many: target(d, size, DEPTH, SAMPLES), hdr_many: target(d, size, HDR, SAMPLES), depth, hdr, way, ao, glow, ao_in, blur_in, shutter_in, bright_in, glow_in, post_in, light });
	}

	/// The card's words; its letters are drawn for `size` and go to the card at once.
	pub(in crate::viewer) fn card(&mut self, d: &wgpu::Device, q: &wgpu::Queue, text: Text, size: (u32, u32)) {
		let card = Card::new(text, size);
		let to = d.create_texture(&wgpu::TextureDescriptor { label: Some("levelup letters"), size: wgpu::Extent3d { width: card.side, height: card.side, depth_or_array_layers: 1 }, mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2, format: AO, usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST, view_formats: &[] });
		q.write_texture(to.as_image_copy(), &card.letters, wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(card.side), rows_per_image: None }, wgpu::Extent3d { width: card.side, height: card.side, depth_or_array_layers: 1 });
		self.letters = to.create_view(&Default::default());
		self.card = Some(card);
		self.targets = None;
	}

	/// The numbers of one moment: (uniform, places now and a 60th of a second ago).
	fn numbers(&self, clip: &Clip, t: f32, size: (u32, u32), m: &Moment) -> (Vec<f32>, Vec<f32>) {
		let (w, h) = (size.0 as f32, size.1 as f32);
		let (p, was) = (&m.now, pose::at(clip, (t - 1. / 60.).max(0.)));
		let view = &m.view;
		let core = m.core;
		let lamps = lamps(m.film, m.breath);
		let mut u: Vec<f32> = view.m.iter().flatten().copied().collect();
		u.extend(pose::view(clip, (t - 1. / 60.).max(0.), w / h).m.iter().flatten());
		for l in &lamps[..LIGHTS] {
			u.extend(shadow_matrix(l.0));
		}
		u.extend(view.lens);
		u.extend(view.eye);
		u.push(view.lens[0]);
		u.extend([w, h, t, core]);
		u.extend([m.heat, crate::devtune::f32("lu_gain", 1.), FLOOR_Z, f32::from(u8::from(self.format.is_srgb()))]);
		u.extend([p.places.len() as f32 + 3., t - clip.lock, m.old_lamps, m.new_lamps]);
		u.extend([if self.card.is_some() { ease(t, 0.05, 0.45) } else { 0. }, crate::devtune::f32("lu_ex", 1.35), crate::devtune::f32("lu_dbg", 0.), super::TRIAL.load(std::sync::atomic::Ordering::Relaxed) as f32]);
		let (cores, lights) = self.fx.as_ref().map_or_else(Default::default, |f| (f.cores, f.lights(t)));
		for (i, c) in cores.into_iter().enumerate() {
			u.extend(pose::point(&p.root, c));
			u.push(if i < 3 { 0.75 } else { 0.5 } * core * (1. + 0.18 * (t * 47. + c[0] * 9.).sin()));
		}
		for (at, power) in lights {
			u.extend(at);
			u.push(4.2 * power);
		}
		let near = |x, y, z| pose::point(&p.root, [x, y, clip.axis_z + z]);
		u.extend(near(0.45, -0.30, 0.02));
		u.push(0.10 * m.heat * if t > clip.lock + 0.2 { 0.5 } else { 0.25 });
		u.extend(near(0.55, -0.25, 0.40));
		u.push(if t >= clip.lock { 50. * (-(t - clip.lock) * 9.).exp() } else { 0. });
		for (i, (at, colour, watts, x, y)) in lamps.into_iter().enumerate() {
			let [right, up, _] = aim(at);
			let spot = i == 0;
			// The film's renderer gives a flat lamp a quarter of its watts per area.
			let power = if spot { watts / (4. * std::f32::consts::PI) } else { watts / (x * y) / 4. };
			u.extend([at[0], at[1], at[2], f32::from(u8::from(spot))]);
			u.extend(right.map(|v| v * x * 0.5));
			u.push(0.);
			u.extend(up.map(|v| v * y * 0.5));
			u.push(0.);
			u.extend(colour.map(|c| c * power));
			u.push(0.);
		}
		u.resize(UNIFORM, 0.);
		let mut places = Vec::with_capacity(p.places.len() * 24 + 24);
		for p in [p, &was] {
			let n = clip.pieces.len();
			places.extend(p.places[..n].iter().flatten().flatten().copied());
			places.extend(self.order.iter().flat_map(|&i| p.places[i].into_iter().flatten()));
			places.extend([pose::ONE, whole::body(clip, p, 0), whole::body(clip, p, 1)].iter().flatten().flatten());
		}
		(u, places)
	}

	/// The pages' bytes to the card, once.
	pub fn send(&mut self, enc: &mut wgpu::CommandEncoder) {
		for u in self.uploads.drain(..) {
			for (i, (offset, row, w, h)) in u.steps.into_iter().enumerate() {
				enc.copy_buffer_to_texture(
					wgpu::TexelCopyBufferInfo { buffer: &u.from, layout: wgpu::TexelCopyBufferLayout { offset, bytes_per_row: Some(row), rows_per_image: Some(h) } },
					wgpu::TexelCopyTextureInfo { texture: &u.to, mip_level: i as u32, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
					wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
				);
			}
		}
	}

	/// `alone`: the uncut body that is all there is (the closed weapon).
	fn solids(&self, pass: &mut wgpu::RenderPass<'_>, floor: bool, pages: bool, alone: Option<usize>) {
		let runs = &self.runs[alone.map_or(0, |side| side + 1)];
		pass.set_bind_group(0, &self.frame, &[]);
		pass.set_vertex_buffer(0, self.corners.slice(..));
		if pages {
			for (page, r) in runs {
				pass.set_bind_group(1, page, &[]);
				pass.draw(r.clone(), 0..1);
			}
		} else if let (Some(a), Some(b)) = (runs.first(), runs.last()) {
			pass.draw(a.1.start..b.1.end, 0..1);
		}
		for m in self.many.iter().filter(|_| alone.is_none()) {
			pass.draw(m.corners.clone(), m.places.clone());
		}
		if floor {
			pass.draw(self.floor.clone(), 0..1);
		}
	}

	pub(in crate::viewer) fn draw(&mut self, d: &wgpu::Device, q: &crate::viewer::presenter::GatedQueue, enc: &mut wgpu::CommandEncoder, out: &wgpu::TextureView, size: (u32, u32), clip: &Clip, t: f32) {
		self.fit(d, size);
		self.send(enc);
		let m = Moment::new(clip, t, size);
		let (u, places) = self.numbers(clip, t, size, &m);
		let (root, alone) = (&m.now.root, self.closed.side(t));
		let (streaks, puffs) = self.fx.as_ref().map(|f| (f.streaks(t, m.breath, &m.now.places, &m.eye), f.puffs(t, m.heat, m.core, root, &m.eye))).unwrap_or_default();
		let marks = self.card.as_ref().map(|c| c.marks(t, clip.lock)).unwrap_or_default();
		q.write_buffer(&self.uniform, 0, bytemuck::cast_slice(&u));
		q.write_buffer(&self.places, 0, bytemuck::cast_slice(&places));
		for (b, bytes) in self.moving.iter().zip([bytemuck::cast_slice::<_, u8>(&streaks), bytemuck::cast_slice(&puffs), bytemuck::cast_slice(&marks)]) {
			if !bytes.is_empty() {
				q.write_buffer(b, 0, bytes);
			}
		}
		let Some(to) = &self.targets else { return };
		let depth = |view| Some(wgpu::RenderPassDepthStencilAttachment { view, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.), store: wgpu::StoreOp::Store }), stencil_ops: None });
		let span = crate::viewer::passtime::open(enc, "levelup shadow");
		for (k, view) in self.shadow.iter().enumerate() {
			let mut p = enc.begin_render_pass(&wgpu::RenderPassDescriptor { label: Some("levelup shadow"), depth_stencil_attachment: depth(view), ..Default::default() });
			p.set_pipeline(&self.pipes.shadow[k]);
			self.solids(&mut p, false, false, alone);
		}
		crate::viewer::passtime::close(enc, span);
		{
			let mut p = enc.begin_render_pass(&wgpu::RenderPassDescriptor { label: Some("levelup depth"), color_attachments: &[Some(colour(&to.way, None, true))], depth_stencil_attachment: depth(&to.depth), ..Default::default() });
			p.set_pipeline(&self.pipes.depth);
			self.solids(&mut p, true, false, alone);
		}
		let step = |enc: &mut wgpu::CommandEncoder, pipe: &wgpu::RenderPipeline, input: &wgpu::BindGroup, view: &wgpu::TextureView, clear: bool| {
			let mut p = enc.begin_render_pass(&wgpu::RenderPassDescriptor { label: Some("levelup full"), color_attachments: &[Some(colour(view, None, clear))], ..Default::default() });
			p.set_pipeline(pipe);
			p.set_bind_group(0, &self.frame, &[]);
			p.set_bind_group(1, input, &[]);
			p.draw(0..3, 0..1);
		};
		step(enc, &self.pipes.ao, &to.ao_in, &to.ao[0], true);
		step(enc, &self.pipes.blur, &to.blur_in, &to.ao[1], true);
		let span = crate::viewer::passtime::open(enc, "levelup main");
		{
			let mut p = enc.begin_render_pass(&wgpu::RenderPassDescriptor { label: Some("levelup main"), color_attachments: &[Some(colour(&to.hdr_many, Some(&to.hdr[0]), true))], depth_stencil_attachment: depth(&to.depth_many), ..Default::default() });
			p.set_pipeline(&self.pipes.main);
			p.set_bind_group(2, &to.light, &[]);
			self.solids(&mut p, true, true, alone);
		}
		crate::viewer::passtime::close(enc, span);
		let span = crate::viewer::passtime::open(enc, "levelup finish");
		step(enc, &self.pipes.shutter, &to.shutter_in, &to.hdr[1], true);
		let list = |enc: &mut wgpu::CommandEncoder, view: &wgpu::TextureView, input: &wgpu::BindGroup, lists: &[(&wgpu::RenderPipeline, usize, Range<u32>, Range<u32>)]| {
			let mut p = enc.begin_render_pass(&wgpu::RenderPassDescriptor { label: Some("levelup lists"), color_attachments: &[Some(colour(view, None, false))], ..Default::default() });
			p.set_bind_group(0, &self.frame, &[]);
			p.set_bind_group(1, input, &[]);
			for (pipe, b, corners, times) in lists.iter().filter(|l| !l.2.is_empty() && !l.3.is_empty()) {
				p.set_pipeline(pipe);
				p.set_vertex_buffer(0, self.moving[*b].slice(..));
				p.draw(corners.clone(), times.clone());
			}
		};
		list(enc, &to.hdr[1], &to.ao_in, &[(&self.pipes.puff, 1, 0..6, 0..puffs.len() as u32), (&self.pipes.streak, 0, 0..streaks.len() as u32, 0..1)]);
		step(enc, &self.pipes.post, &to.post_in, out, true);
		list(enc, out, &to.ao_in, &[(&self.pipes.mark, 2, 0..marks.len() as u32, 0..1)]);
		crate::viewer::passtime::close(enc, span);
	}
}

/// What the drawing asks of the clip at one time.
struct Moment {
	now: pose::Pose,
	view: pose::View,
	eye: fx::Eye,
	/// Seconds of the film the light comes from (it locks at 3.98).
	film: f32,
	heat: f32,
	core: f32,
	/// All plates float a finger wide just before they slam home.
	breath: f32,
	old_lamps: f32,
	new_lamps: f32,
}

fn ease(t: f32, a: f32, b: f32) -> f32 {
	let x = ((t - a) / (b - a)).clamp(0., 1.);
	x * x * (3. - 2. * x)
}

impl Moment {
	fn new(clip: &Clip, t: f32, size: (u32, u32)) -> Self {
		let (view, lock) = (pose::view(clip, t, size.0 as f32 / size.1 as f32), clip.lock);
		let film = t * 3.98 / lock.max(0.5);
		let breath = ease(t, lock - 0.60, lock - 0.28) * (1. - ease(t, lock - 0.13, lock));
		let c = clip.camera.at(t * clip.fps);
		let eye = fx::Eye { at: view.eye, right: [c[0][0], c[1][0], c[2][0]], up: [c[0][1], c[1][1], c[2][1]], points: size.0 as f32 * 0.5 / view.lens[0] };
		// The old windows lose their power and flicker; the new ones come on with the lock.
		let old_lamps = 1. - ease(film, 0.9, 1.5) * (0.75 + 0.2 * (t * 61.).sin() * (t * 37.).sin());
		let after = t - lock;
		let mut new_lamps = 0.10 + 0.08 * breath + 0.9 * ease(after, -0.01, 0.03);
		if after < 0. {
			new_lamps += 0.10 * ease(film, 2.9, 3.1) * ((t * 53.).sin() * (t * 31.).sin()).max(0.);
		} else {
			new_lamps += 1.6 * (-after * 5.).exp();
		}
		let f = t * clip.fps;
		Self { now: pose::at(clip, t), view, eye, film, heat: clip.heat.at(f), core: clip.core.at(f), breath, old_lamps, new_lamps }
	}
}

fn colour<'a>(view: &'a wgpu::TextureView, resolve_target: Option<&'a wgpu::TextureView>, clear: bool) -> wgpu::RenderPassColorAttachment<'a> {
	let store = if resolve_target.is_some() { wgpu::StoreOp::Discard } else { wgpu::StoreOp::Store };
	let load = if clear { wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT) } else { wgpu::LoadOp::Load };
	wgpu::RenderPassColorAttachment { view, resolve_target, depth_slice: None, ops: wgpu::Operations { load, store } }
}
