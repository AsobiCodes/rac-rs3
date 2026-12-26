//! [PC] Thrown water, for every game with water: the sheet and the drops of a dive, spray of strokes, wading, shots and blasts in the
//! water, fine mist. The places come from the water itself (`waterfx::touch`: what came down into it) and from the pack (`Gpu::water_spray`:
//! the game's own water particles give place, time, way and strength; their pictures are not drawn then). Drops fly on their own path at
//! the picture's rate, and one that falls back into the water leaves a small ring there. Nothing alive = no pass, no cost.
//! Off: `RAC_TUNE=water_spray=0`.
use super::heathaze::View;
use super::waterfx::surfaces::{self, Spot, Waters};
use bytemuck::{Pod, Zeroable};
#[path = "waterspray/bubbles.rs"]
pub mod bubbles;

/// Drops and mist lumps at most, sheets at most, rings asked for in one picture at most.
const PARTS: usize = 2000;
const CROWNS: usize = 8;
const RINGS_A_PICTURE: usize = 4;
const GRAVITY: f32 = 9.8;

/// One throw of water.
#[derive(Clone, Copy, Debug)]
pub struct Throw {
	pub at: [f32; 3],
	/// The way of what threw it (m/s).
	pub vel: [f32; 3],
	/// 1 = the hero jumps in.
	pub size: f32,
	pub kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
	/// Something came down into the water: sheet, drops, mist.
	Dive,
	/// One drop of the game: a few of ours on its way.
	Drop,
	/// A stroke, a step or a bullet: a small upward spray without a sheet.
	Flick,
	/// A blast in the water: high column of spray and much mist.
	Blast,
	/// One bubble under the water (`size` = half its width in m, `vel` = how it was pushed in).
	Air,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Row {
	p: [f32; 4],
	v: [f32; 4],
	look: [f32; 4],
	/// Where it was thrown, and how much of that water's own colour it has.
	from: [f32; 4],
}

#[derive(Clone, Copy)]
struct Part {
	p: [f32; 3],
	v: [f32; 3],
	half: f32,
	age: f32,
	life: f32,
	mist: bool,
	/// A bubble (bubbles.rs): goes up and bursts at `plane`.
	air: bool,
	seed: f32,
	strength: f32,
	plane: f32,
	/// Falls back into the water with a ring.
	ring: bool,
	from: [f32; 4],
	/// The slope of the water it left (dz/dx, dz/dy); level water: none.
	tilt: Option<[f32; 2]>,
}

/// The hero in the water: what his strokes and steps throw up.
#[derive(Default)]
struct Feet {
	field: u32,
	last: Option<[f32; 3]>,
	/// How far under the surface his feet were (None = no water under him).
	deep: Option<f32>,
	way: f32,
	left: bool,
}

#[derive(Clone, Copy)]
struct Crown {
	p: [f32; 3],
	v: [f32; 2],
	size: f32,
	age: f32,
	seed: f32,
	murk: f32,
}

struct Pipes {
	format: wgpu::TextureFormat,
	part: wgpu::RenderPipeline,
	crown: wgpu::RenderPipeline,
	layout: wgpu::BindGroupLayout,
	ubuf: wgpu::Buffer,
	rows: wgpu::Buffer,
	sampler: wgpu::Sampler,
}

#[derive(Default)]
pub(crate) struct WaterSpray {
	parts: Vec<Part>,
	crowns: Vec<Crown>,
	/// The waters of the last picture that had some.
	waters: Waters,
	level: usize,
	feet: Feet,
	/// The game's shots of the last field: (tag, id, place), and its blasts already seen.
	flying: Vec<(u8, u32, [f32; 3])>,
	blasts: Vec<u32>,
	rng: u32,
	last: Option<f32>,
	pipes: Option<Pipes>,
	copy: Option<wgpu::Texture>,
	/// Where drops fell back, for the ring field.
	pub(in crate::viewer) fell: Vec<[f32; 3]>,
	/// Dives the pack told of (place, size): big rings and foam, as the wakes make them for their own.
	pub(in crate::viewer) dived: Vec<([f32; 3], f32)>,
}

/// The waters of the last picture, for the pack: only there the engine's own pictures replace the game's.
static WATERS: std::sync::Mutex<Option<Waters>> = std::sync::Mutex::new(None);

/// Whether water of ours lies within 6 m under or over `p`: there the engine throws the water, elsewhere (lava, slime) the game's own
/// pictures stay.
pub fn over(p: [f32; 3]) -> bool {
	on() && WATERS.lock().is_ok_and(|w| w.as_ref().is_some_and(|w| w.at(p).is_some()))
}

/// The game shows its splash or ring at `p`: where the level's own ground is the water, that tells its height. Whether `p` is ours then.
pub fn tell(p: [f32; 3]) -> bool {
	let asks = on() && WATERS.lock().is_ok_and(|w| w.as_ref().is_some_and(|w| w.asks(p)));
	if asks {
		surfaces::tell(Some(p));
	}
	asks || over(p)
}

/// Find-out: how many waters, and the height of the one at `p`.
pub fn found(p: [f32; 3]) -> (usize, Option<f32>) {
	WATERS.lock().ok().and_then(|w| w.as_ref().map(|w| (w.count(), w.at(p).map(|s| s.z)))).unwrap_or((0, None))
}

/// The flat waters of the last picture that touch this box: (x0, y0, z, x1, y1).
pub(in crate::viewer) fn planes(b: [f32; 4]) -> Vec<[f32; 5]> {
	WATERS.lock().ok().and_then(|w| w.as_ref().map(|w| w.under(b))).unwrap_or_default()
}

/// How long a sheet of this size is in the air (s): up and down again under gravity.
fn flight(size: f32) -> f32 {
	0.74 * size.max(0.3).sqrt()
}

/// Whether the engine throws its own water.
pub fn on() -> bool {
	crate::devtune::f32("water_spray", 1.0) > 0.5
}

impl WaterSpray {
	fn r(&mut self) -> f32 {
		self.rng = self.rng.wrapping_mul(1664525).wrapping_add(1013904223);
		(self.rng >> 8) as f32 / 16777216.0
	}

	fn between(&mut self, a: f32, b: f32) -> f32 {
		a + (b - a) * self.r()
	}

	/// A new picture: what the water saw (`waterfx/thrown.rs`), then everything moves on to `now` (s; stands still while the game's
	/// water does).
	pub(in crate::viewer) fn begin(&mut self, level: usize, now: f32, seen: super::waterfx::thrown::Thrown) {
		if self.level != level {
			self.level = level;
			self.forget();
		}
		if !seen.waters.is_empty() {
			self.waters = seen.waters;
			if let Ok(mut w) = WATERS.lock() {
				*w = Some(self.waters.clone());
			}
		}
		for (at, size) in seen.splashes {
			self.throw(Throw { at, vel: [0.0; 3], size, kind: Kind::Dive });
		}
		self.step(now);
	}

	pub(in crate::viewer) fn live(&self) -> bool {
		!self.parts.is_empty() || !self.crowns.is_empty() || self.unbuilt()
	}

	/// Water is there and the pipelines are not: they are made then, not at the first dive (a stop of half a second in it).
	fn unbuilt(&self) -> bool {
		self.pipes.is_none() && on() && !self.waters.is_empty()
	}

	fn surface(&self, p: [f32; 3]) -> Option<f32> {
		self.waters.at(p).map(|s| s.z)
	}

	/// The hero's feet, once a field: strokes, steps in shallow water, a slow slip into the water and the pull out of it. (A fall into
	/// it is `Kind::Dive`, by the wakes.)
	pub(in crate::viewer) fn hero(&mut self, field: u32, at: Option<[f32; 3]>) {
		let step = field.wrapping_sub(self.feet.field);
		if step == 0 {
			return;
		}
		self.feet.field = field;
		let last = std::mem::replace(&mut self.feet.last, at);
		let deep = at.and_then(|p| self.surface(p).map(|z| z - p[2]));
		let before = std::mem::replace(&mut self.feet.deep, deep);
		let (Some(p), Some(q), Some(d), 1..=5) = (at, last, deep, step) else { return };
		let dt = step as f32 / crate::field::field_rate();
		let v: [f32; 3] = std::array::from_fn(|k| (p[k] - q[k]) / dt);
		let speed = (v[0] * v[0] + v[1] * v[1]).sqrt();
		if speed > 60.0 || v[2].abs() > 60.0 {
			return;
		}
		let z = p[2] + d;
		let slip = before.is_some_and(|b| b <= 0.0) && d > 0.0 && (-4.0..-1.0).contains(&v[2]);
		let out = before.is_some_and(|b| b > 0.0) && d <= 0.0 && v[2] > 1.0;
		if slip || out {
			self.throw(Throw { at: [p[0], p[1], z], vel: [v[0], v[1], 0.0], size: if slip { 0.8 } else { 0.6 }, kind: Kind::Flick });
		}
		if !(0.05..1.8).contains(&d) || speed < 1.0 {
			self.feet.way = 0.0;
			return;
		}
		// A stroke each 1.2 m, a step each 0.7 m.
		let swims = d > 0.7;
		self.feet.way += speed * dt;
		if self.feet.way > if swims { 1.2 } else { 0.7 } {
			self.feet.way = 0.0;
			self.feet.left ^= true;
			let (dir, side) = ([v[0] / speed, v[1] / speed], if self.feet.left { 1.0 } else { -1.0 });
			let (ahead, wide) = if swims { (0.45, 0.4) } else { (0.1, 0.16) };
			let at = [p[0] + dir[0] * ahead - dir[1] * wide * side, p[1] + dir[1] * ahead + dir[0] * wide * side, z];
			self.throw(Throw { at, vel: [v[0], v[1], 0.0], size: (speed / 7.0).clamp(0.2, 0.7) * if swims { 0.7 } else { 0.9 }, kind: Kind::Flick });
		}
	}

	/// The game's shots and blasts of this picture: a shot that goes through the surface throws a small fountain, a blast in or just
	/// over the water a column.
	pub(in crate::viewer) fn shots(&mut self, shots: &[crate::shot_rows::ShotPoint], blasts: &[crate::fxpool::BlastPoint]) {
		if self.waters.is_empty() || !on() {
			return;
		}
		let now: Vec<_> = shots.iter().filter(|s| s.id != 0).map(|s| (s.tag, s.id, s.pos)).collect();
		for old in std::mem::take(&mut self.flying) {
			let Some(new) = now.iter().find(|n| n.0 == old.0 && n.1 == old.1) else { continue };
			let Some(z) = self.surface(new.2) else { continue };
			if old.2[2] > z && new.2[2] <= z {
				let k = (old.2[2] - z) / (old.2[2] - new.2[2]).max(1e-4);
				let at = [old.2[0] + (new.2[0] - old.2[0]) * k, old.2[1] + (new.2[1] - old.2[1]) * k, z];
				self.throw(Throw { at, vel: [0.0; 3], size: 0.8, kind: Kind::Flick });
				if self.waters.at(at).is_some_and(|s| s.thick()) {
					self.dived.push((at, 0.3)); // few drops of slime fall back: the hole of the shot makes the ring
				}
			}
		}
		self.flying = now;
		for b in blasts.iter().filter(|b| b.id != 0 && !self.blasts.contains(&b.id)).collect::<Vec<_>>() {
			if let Some(z) = self.surface(b.pos).filter(|z| (-2.0..1.5).contains(&(b.pos[2] - z))) {
				self.throw(Throw { at: [b.pos[0], b.pos[1], z], vel: [0.0; 3], size: (b.size / 3.0).clamp(0.5, 1.6), kind: Kind::Blast });
			}
		}
		self.blasts = blasts.iter().map(|b| b.id).collect();
	}

	fn push(&mut self, p: Part) {
		if self.parts.len() < PARTS {
			self.parts.push(p);
		}
	}

	pub(in crate::viewer) fn throw(&mut self, t: Throw) {
		if !on() || !t.at.iter().chain(&t.vel).all(|v| v.is_finite()) {
			return;
		}
		if t.kind == Kind::Air {
			return self.air(t);
		}
		let s = t.size.clamp(0.1, 2.5);
		// The wakes and the pack may both see one dive.
		if t.kind == Kind::Dive && self.crowns.iter().any(|c| c.age < 0.35 && (c.p[0] - t.at[0]).powi(2) + (c.p[1] - t.at[1]).powi(2) < 1.0) {
			return;
		}
		let (drops, up, out, mist, sheet) = match t.kind {
			Kind::Dive => ((460.0 * s) as usize, 5.0, 2.1, (16.0 * s) as usize, true),
			Kind::Flick => ((130.0 * s) as usize, 3.1, 1.5, (6.0 * s) as usize, false),
			Kind::Drop => (3, 0.0, 0.0, 0, false),
			Kind::Air => (0, 0.0, 0.0, 0, false),
			Kind::Blast => ((340.0 * s) as usize, 7.5, 2.8, (26.0 * s) as usize, true),
		};
		let plane = t.at[2];
		let spot = self.waters.at(t.at).unwrap_or(Spot { z: plane, tilt: [0.0; 2], murk: 0.0 });
		let (thick, Spot { tilt, murk, .. }) = (spot.thick(), spot);
		// Slime: few heavy lumps, thrown low, no mist, a low sheet. (It has no flat plane: its drops land by its shape.)
		let (drops, up, out, mist) = if thick { (drops.div_ceil(4), up * 0.6, out * 0.7, 0) } else { (drops, up, out, mist) };
		let (sheet_size, lump) = if thick { (0.55, 2.6) } else { (1.0, 1.0) };
		let (origin, tilt) = ([t.at[0], t.at[1], plane, murk], (thick || tilt != [0.0; 2]).then_some(tilt));
		if sheet {
			if self.crowns.len() >= CROWNS {
				self.crowns.remove(0);
			}
			let seed = self.r();
			self.crowns.push(Crown { p: t.at, v: [t.vel[0], t.vel[1]], size: sheet_size * s.min(1.8) * if t.kind == Kind::Blast { 2.1 } else { 1.5 }, age: 0.0, seed, murk });
		}
		if t.kind != Kind::Flick && t.kind != Kind::Drop && !thick {
			self.plunge(t.at, t.vel, s);
		}
		let root = s.sqrt();
		for _ in 0..drops {
			let a = self.r() * std::f32::consts::TAU;
			let (sin, cos) = a.sin_cos();
			let mut part = if t.kind == Kind::Drop {
				let j = [self.between(-0.05, 0.05), self.between(-0.05, 0.05), self.between(-0.03, 0.05)];
				let k = self.between(0.8, 1.15);
				Part {
					p: std::array::from_fn(|i| t.at[i] + j[i]),
					v: [t.vel[0] * k + j[0] * 6.0, t.vel[1] * k + j[1] * 6.0, t.vel[2] * k + j[2] * 5.0],
					half: self.size(0.6 * lump),
					age: 0.0, life: 1.4, mist: false, air: false, seed: self.r(), strength: 1.0, plane: f32::MIN, ring: true, from: origin, tilt,
				}
			} else {
				// Most leave with the sheet's lip, some straight up from the middle.
				let mid = self.r() < 0.22;
				let from = if mid { 0.08 } else { self.between(0.25, 0.6) } * s;
				let q = self.r();
				let away = if mid { self.between(0.0, 0.35) } else { self.between(0.35, 1.0) } * out * root;
				let rise = (0.25 + 0.85 * q) * up * root * if mid { 1.15 } else { 1.0 };
				Part {
					p: [t.at[0] + cos * from, t.at[1] + sin * from, plane + 0.03],
					v: [cos * away + t.vel[0] * 0.18, sin * away + t.vel[1] * 0.18, rise],
					half: self.size(lump),
					age: -self.r() * 0.07, life: 2.4, mist: false, air: false, seed: self.r(), strength: 1.0, plane, ring: true, from: origin, tilt,
				}
			};
			part.ring &= !thick || part.half > 0.02;
			self.push(part);
		}
		for _ in 0..mist {
			let a = self.r() * std::f32::consts::TAU;
			let (sin, cos) = a.sin_cos();
			let (from, away) = (self.between(0.05, 0.5) * s, self.between(0.2, 1.1) * root);
			let part = Part {
				p: [t.at[0] + cos * from, t.at[1] + sin * from, plane + self.between(0.08, 0.35) * s],
				v: [cos * away + t.vel[0] * 0.15, sin * away + t.vel[1] * 0.15, self.between(0.5, 1.7) * root],
				half: self.between(0.22, 0.45) * root,
				age: -self.r() * 0.06, life: self.between(0.7, 1.35), mist: true, air: false, seed: self.r(),
				strength: if t.kind == Kind::Flick { 0.16 } else { 0.42 }, plane, ring: false, from: origin, tilt,
			};
			self.push(part);
		}
	}

	/// Half size (m): many fine ones, a few heavy.
	fn size(&mut self, k: f32) -> f32 {
		let q = self.r();
		(0.004 + 0.014 * q * q * q * q) * k.max(0.7)
	}

	pub(in crate::viewer) fn forget(&mut self) {
		self.parts.clear();
		self.crowns.clear();
		self.fell.clear();
		self.dived.clear();
		self.waters = Waters::default();
		if let Ok(mut w) = WATERS.lock() {
			*w = None;
		}
		surfaces::tell(None);
		self.flying.clear();
		self.feet = Default::default();
	}

	/// Moves everything on to time `now` (s; stands still while the game's water does).
	fn step(&mut self, now: f32) {
		let dt = (now - self.last.replace(now).unwrap_or(now)).clamp(0.0, 0.05);
		let planes = if self.parts.is_empty() { Vec::new() } else {
			let b = self.parts.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| [b[0].min(p.p[0]), b[1].min(p.p[1]), b[2].max(p.p[0]), b[3].max(p.p[1])]);
			self.waters.under([b[0] - 1.0, b[1] - 1.0, b[2] + 1.0, b[3] + 1.0])
		};
		self.fell.clear();
		let fell = &mut self.fell;
		self.parts.retain_mut(|p| {
			p.age += dt;
			if p.age <= 0.0 {
				return true;
			}
			if p.air {
				return bubbles::rise(p, dt, fell);
			}
			let drag = if p.mist { 2.6 } else { 0.25 };
			let k = (-drag * dt).exp();
			p.v = [p.v[0] * k, p.v[1] * k, (p.v[2] - if p.mist { 0.9 } else { GRAVITY } * dt) * k];
			let before = p.p[2];
			p.p = std::array::from_fn(|i| p.p[i] + p.v[i] * dt);
			if p.mist {
				p.half += dt * 0.42;
			} else if p.v[2] < 0.0 {
				let hit = planes.iter().find(|b| p.p[2] <= b[2] && before > b[2] - 0.05 && p.p[0] > b[0] && p.p[0] < b[3] && p.p[1] > b[1] && p.p[1] < b[4]);
				let slope = p.tilt.map(|g| p.from[2] + g[0] * (p.p[0] - p.from[0]) + g[1] * (p.p[1] - p.from[1])).filter(|z| p.p[2] <= *z);
				if let Some(z) = hit.map(|b| b[2]).or(slope) {
					if p.ring && p.half > 0.0095 && fell.len() < RINGS_A_PICTURE {
						fell.push([p.p[0], p.p[1], z]);
					}
					return false;
				}
			}
			p.age < p.life && (p.p[2] > p.plane - 3.0)
		});
		self.crowns.retain_mut(|c| {
			c.age += dt;
			c.age < flight(c.size)
		});
	}

	/// With the other pipelines before the first picture: made at the first water in view they stopped the game (0.26 s, map 8).
	pub(super) fn boot(&mut self, device: &wgpu::Device, format: wgpu::TextureFormat) {
		if self.pipes.is_none() && on() {
			self.pipes = Some(Self::build(device, format));
		}
	}

	fn build(device: &wgpu::Device, format: wgpu::TextureFormat) -> Pipes {
		use wgpu::{BindingType as B, ShaderStages as S};
		let source = crate::devtune::wgsl("water spray", include_str!("waterspray.wgsl").into());
		let shader = crate::viewer::registry::shader(device, wgpu::ShaderModuleDescriptor { label: Some("water spray"), source: wgpu::ShaderSource::Wgsl(source) });
		let row = |binding, visibility, ty| wgpu::BindGroupLayoutEntry { binding, visibility, ty, count: None };
		let tex = |sample_type, multisampled| B::Texture { sample_type, view_dimension: wgpu::TextureViewDimension::D2, multisampled };
		let layout = crate::viewer::registry::group(device, &wgpu::BindGroupLayoutDescriptor {
			label: Some("water spray"),
			entries: &[
				row(0, S::VERTEX_FRAGMENT, B::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }),
				row(1, S::FRAGMENT, tex(wgpu::TextureSampleType::Depth, crate::viewer::scene_msaa::msaa() > 1)),
				row(2, S::FRAGMENT, tex(wgpu::TextureSampleType::Float { filterable: true }, false)),
				row(3, S::FRAGMENT, B::Sampler(wgpu::SamplerBindingType::Filtering)),
				row(4, S::VERTEX_FRAGMENT, B::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: true }, has_dynamic_offset: false, min_binding_size: None }),
			],
		});
		let pl = crate::viewer::registry::layout(device, &wgpu::PipelineLayoutDescriptor { label: Some("water spray"), bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
		let pipe = |vs, fs, topology| crate::viewer::registry::render(device, &wgpu::RenderPipelineDescriptor {
			label: Some("water spray"),
			layout: Some(&pl),
			vertex: wgpu::VertexState { module: &shader, entry_point: Some(vs), compilation_options: Default::default(), buffers: &[] },
			fragment: Some(wgpu::FragmentState { module: &shader, entry_point: Some(fs), compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format, blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING), write_mask: wgpu::ColorWrites::COLOR })] }),
			primitive: wgpu::PrimitiveState { topology, ..Default::default() },
			depth_stencil: None,
			multisample: Default::default(),
			multiview_mask: None,
			cache: None,
		});
		let buf = |label, size: usize, usage| device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: size as u64, usage: usage | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
		Pipes {
			format,
			part: pipe("vs_part", "fs_part", wgpu::PrimitiveTopology::TriangleStrip),
			crown: pipe("vs_crown", "fs_crown", wgpu::PrimitiveTopology::TriangleList),
			ubuf: buf("water spray", 96, wgpu::BufferUsages::UNIFORM),
			rows: buf("water spray rows", (PARTS + CROWNS) * std::mem::size_of::<Row>(), wgpu::BufferUsages::STORAGE),
			sampler: device.create_sampler(&wgpu::SamplerDescriptor { mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() }),
			layout,
		}
	}

	/// The rows of this picture, sheets first, then the far parts before the near ones; how many sheets.
	/// `below`: the eye is under the water, only bubbles are there.
	fn rows(&self, eye: [f32; 3], below: bool) -> (Vec<Row>, u32) {
		let mut rows: Vec<Row> = self.crowns.iter().filter(|_| !below).map(|c| Row { p: [c.p[0], c.p[1], c.p[2], c.size], v: [c.v[0], c.v[1], 0.0, c.age / flight(c.size)], look: [2.0, c.seed, 1.0, c.p[2]], from: [c.p[0], c.p[1], c.p[2], c.murk] }).collect();
		let n = rows.len() as u32;
		let far = |p: &Part| (0..3).map(|k| (p.p[k] - eye[k]).powi(2)).sum::<f32>();
		let mut live: Vec<&Part> = self.parts.iter().filter(|p| p.age > 0.0 && (p.air || !below)).collect();
		live.sort_by(|a, b| far(b).total_cmp(&far(a)));
		rows.extend(live.iter().map(|p| Row { p: [p.p[0], p.p[1], p.p[2], p.half], v: [p.v[0], p.v[1], p.v[2], p.age / p.life], look: [if p.air { 3.0 } else { p.mist as u8 as f32 }, p.seed, p.strength, p.plane], from: p.from }));
		(rows, n)
	}

	/// Moves and draws (inside post.rs `encode`'s `mid`, after the water). `far`: the far plane of `depth`; `sun`: the way to it.
	#[allow(clippy::too_many_arguments)]
	pub(super) fn run(&mut self, device: &wgpu::Device, queue: &super::GatedQueue, enc: &mut wgpu::CommandEncoder, scene: &wgpu::TextureView, depth: &wgpu::TextureView, v: &View, far: f32, sun: Option<[f32; 3]>, now: f32, below: bool) {
		if self.unbuilt() {
			self.pipes = Some(Self::build(device, scene.texture().format()));
		}
		if self.parts.is_empty() && self.crowns.is_empty() || !crate::splitview::fx(on()) {
			return;
		}
		let (rows, crowns) = self.rows(v.eye, below);
		if rows.is_empty() {
			return;
		}
		let tex = scene.texture();
		let format = tex.format();
		if self.pipes.as_ref().is_none_or(|p| p.format != format) {
			self.pipes = Some(Self::build(device, format));
		}
		if self.copy.as_ref().is_none_or(|c| c.size() != tex.size() || c.format() != format) {
			self.copy = Some(device.create_texture(&wgpu::TextureDescriptor { label: Some("water spray back"), size: tex.size(), mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2, format, usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST, view_formats: &[] }));
		}
		let (Some(p), Some(copy)) = (&self.pipes, &self.copy) else { return };
		enc.copy_texture_to_texture(tex.as_image_copy(), copy.as_image_copy(), tex.size());
		let x = |a: [f32; 3], w: f32| [a[0], a[1], a[2], w];
		let (w, h) = (tex.width() as f32, tex.height() as f32);
		let u: [[f32; 4]; 6] = [x(v.eye, now % 3600.0), x(v.f, super::projection::RETAIL_NEAR), x(v.r, v.tx), x(v.u, v.ty), x(sun.unwrap_or([0.3, 0.3, 0.9]), far), [w, h, 1.0 / w, 1.0 / h]];
		queue.write_buffer(&p.ubuf, 0, bytemuck::cast_slice(&u));
		queue.write_buffer(&p.rows, 0, bytemuck::cast_slice(&rows));
		let only = depth.texture().create_view(&wgpu::TextureViewDescriptor { aspect: wgpu::TextureAspect::DepthOnly, ..Default::default() });
		let back = copy.create_view(&Default::default());
		let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
			label: Some("water spray"),
			layout: &p.layout,
			entries: &[
				wgpu::BindGroupEntry { binding: 0, resource: p.ubuf.as_entire_binding() },
				wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&only) },
				wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&back) },
				wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&p.sampler) },
				wgpu::BindGroupEntry { binding: 4, resource: p.rows.as_entire_binding() },
			],
		});
		let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
			label: Some("water spray"),
			color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: scene, resolve_target: None, depth_slice: None, ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store } })],
			depth_stencil_attachment: None,
			timestamp_writes: super::passtime::rw("water spray"),
			occlusion_query_set: None,
			multiview_mask: None,
		});
		pass.set_bind_group(0, &group, &[]);
		if crowns > 0 {
			pass.set_pipeline(&p.crown);
			pass.draw(0..128 * 12 * 6, 0..crowns);
		}
		pass.set_pipeline(&p.part);
		pass.draw(0..4, crowns..rows.len() as u32);
	}
}

impl super::Gpu {
	/// Thrown water of the pack: the game's own water effects by place, time, way and strength.
	pub fn water_spray(&mut self, throws: &[Throw]) {
		for &t in throws {
			let Some(z) = self.waterspray.surface(t.at) else { continue };
			let t = if t.kind == Kind::Air { t } else { Throw { at: [t.at[0], t.at[1], z], ..t } };
			let before = self.waterspray.crowns.len();
			self.waterspray.throw(t);
			if t.kind == Kind::Dive && self.waterspray.crowns.len() > before {
				self.waterspray.dived.push((t.at, t.size));
			}
		}
	}
}
