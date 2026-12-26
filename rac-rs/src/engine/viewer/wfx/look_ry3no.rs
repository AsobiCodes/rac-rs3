//! Painted live actors. No synthetic birth/death, ballistic integration or frame cache.
//! The pack supplies a scaled visual radius and, for solids, two model axes.
use super::{
	current::Mode, feed::WfxPoint, look_power::tune,
	parts::{self, At, Card, Light},
	rows::{Cell, Class, Kind, Look, Part, When},
};
use std::sync::OnceLock;

pub(super) type V = [f32; 3];
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Paint { Motor, Disc, Agent }

static REG: [OnceLock<(u8, &'static [u8], &'static str)>; 3] = [const { OnceLock::new() }; 3];

pub fn register(style: Paint, name: &'static str, tags: &[u8], guard: &'static str, bounds: [f32;2]) -> &'static Look {
	let _ = REG[style as usize].get_or_init(|| (tags[1], Box::leak(tags.to_vec().into_boxed_slice()), guard));
	let (reach, gain) = match style {
		Paint::Agent => (tune("wfx_unit_radius", 3.9), tune("wfx_unit_power", 2.4)),
		_ => (tune("wfx_flight_radius", 1.62), tune("wfx_flight_power", 5.4)),
	};
	let live = Part {
		kind: Kind::Filaments { mode: Mode::Painted(style), reach, gain },
		when: When::Live, life: 0., class: Class::Sprite, colour: [[1.; 4]; 2],
		size: bounds, additive: true, tinted: true, glow: 1.,
		cell: Cell { layer: 0, first: 0, frames: 1, grid: 1 },
	};
	Box::leak(Box::new(Look { name, parts: Box::leak(Box::new([live])) }))
}

pub fn active(tag: u8) -> bool {
	REG.iter().any(|entry| entry.get().is_some_and(|e| e.0 == tag))
}

// Keep unowned candidates out of the white limiter. A persistent Agent must
// not disable metering at a different gun when the hand changes.
pub(super) fn guard(held: u8, points: &[WfxPoint]) -> impl Fn(V, bool) -> bool + '_ {
	let tags = REG.each_ref().map(|entry| entry.get().and_then(|&(_, tags, guard)| {
		(tune(guard, 0.) < 0.5 && (held == tags[0] || points.iter().any(|p| tags.contains(&p.tag)))).then_some(tags)
	}));
	move |centre, hand| tags.iter().flatten().any(|tags| {
		hand && held == tags[0] || points.iter().any(|p| {
			if !tags.contains(&p.tag) { return false; }
			let (mid, half) = super::lamp::span(p.pos, p.to.unwrap_or(p.pos));
			super::lamp::dist(mid, half, centre) < 1.25
		})
	})
}

// Binding 12, layers 9–18 after Coil and Shock/Nitro. All samples use colour even where
// the preview's material coverage was zero. Keep the 2D surface last.
pub(super) const PAINT: [&[u8]; 10] = [
	include_bytes!("ry3no/motor.png"), include_bytes!("ry3no/jet.png"),
	include_bytes!("ry3no/smoke.png"), include_bytes!("ry3no/sparks.png"),
	include_bytes!("disc/face.png"), include_bytes!("disc/slash.png"),
	include_bytes!("agents/back.png"), include_bytes!("agents/legs.png"),
	include_bytes!("agents/motor.png"), include_bytes!("agents/ember.png"),
];

pub(super) fn shader(src: std::borrow::Cow<'static, str>) -> std::borrow::Cow<'static, str> {
	let mut s = src.into_owned();
	let hooks = [
		("let c = cards[ii];", "let c = cards[ii]; if c.b.w % 32. == 16. || (c.b.w % 32. == K_SEG && c.g.x == -44.) { return painted_vertex(c,vi); }"),
		("var tex = vec4<f32>(0.0);", "if i.k.z == 16. { return painted_air(i,gx,gy); } var tex = vec4<f32>(0.0);"),
		("return fs_mark(i, sp, sx, sy);", "if i.fb.z == 44. { return agent_shell(i,sp,sx,sy); } return fs_mark(i, sp, sx, sy);"),
	];
	for (from, to) in hooks {
		s = s.replacen(from, to, 1);
	}
	s.push_str(concat!("\n", include_str!("ry3no.wgsl"), "\n", include_str!("disc.wgsl"), "\n", include_str!("agents.wgsl")));
	s.into()
}

// Exact integers in f32. 8 bits per signed direction cosine. Do not blend
// these values as scalars. Unpack before interpolating the rigid frame.
pub fn axes(radius: f32, a: V, b: V) -> Option<V> {
	fn pack(v: V) -> Option<f32> {
		let len = length(v);
		if !len.is_finite() || len < 0.0001 { return None; }
		let [x,y,z] = v.map(|c| (c / len * 127.).round() + 127.);
		Some(x + y * 256. + z * 65536.)
	}
	Some([radius, pack(a)?, pack(b)?])
}

pub(super) fn axis(p: f32) -> V {
	let v = [0,8,16].map(|s| (((p as u32 >> s) & 255) as f32 - 127.) / 127.);
	unit(v)
}

pub(super) fn pose(old: &WfxPoint, current: &WfxPoint, shown: &mut WfxPoint, t: f32) {
	let Some((i, _)) = REG.iter().enumerate().find(|(_, r)| r.get().is_some_and(|v| v.0 == shown.tag)) else { return };
	let (Some(a), Some(b)) = (old.normal, shown.normal) else { return };
	let radius = a[0] + (b[0] - a[0]) * t;
	if i == Paint::Motor as usize {
		shown.normal = Some([radius, 0., 0.]);
		return;
	}
	let frame = |v: V| {
		let x = axis(v[1]);
		let y = axis(v[2]);
		let z = unit([x[1]*y[2]-x[2]*y[1], x[2]*y[0]-x[0]*y[2], x[0]*y[1]-x[1]*y[0]]);
		[x[0],x[1],x[2],0., y[0],y[1],y[2],0., z[0],z[1],z[2],0., 0.,0.,0.,1.]
	};
	let (x, y) = (frame(a), frame(b));
	if length(delta(old.pos, current.pos)) > 4. || (0..3).any(|j| (0..3).map(|k| x[4*j+k]*y[4*j+k]).sum::<f32>() < 0.7) {
		// Match the PAL model's large-turn snap in record_plan.
		*shown = *current;
		return;
	}
	let m = crate::viewer::smooth::blend_place(&x, &y, t);
	shown.normal = axes(radius, [m[0],m[1],m[2]], [m[4],m[5],m[6]]);
}

fn length(v: V) -> f32 { v[0].hypot(v[1]).hypot(v[2]) }
fn unit(v: V) -> V {
	let n = length(v).max(0.00001);
	v.map(|x| x / n)
}
fn delta(a: V, b: V) -> V { std::array::from_fn(|k| a[k] - b[k]) }

pub(super) struct Brush<'a> {
	pub p: Part,
	pub time: f32,
	pub out: &'a mut Vec<Card>,
}

impl Brush<'_> {
	pub fn card(&self, at: &At<'_>, layer: u8, diameter: f32, power: f32) -> Card {
		let mut c = parts::base(&self.p, 16, at.pos, self.time, at.rgb, 0.);
		c.f[0] = layer as f32;
		c.f[3] = 1.;
		c.m[2..].fill(diameter);
		c.c0[3] *= power;
		c
	}

	// Newest first. Each join shares one tangent, one position and one
	// distance coordinate. Never tile the bright end once per field.
	pub fn sheet(&mut self, at: &At<'_>, path: &[V], layer: u8, width: f32, power: f32) {
		let mut pts = [[0.; 3]; super::track::HIST + 1];
		let mut u = [0.; super::track::HIST + 1];
		let mut n = 0;
		for &point in path.iter().take(pts.len()) {
			if n > 0 {
				let d = length(delta(point, pts[n-1]));
				if d <= 0.0001 { continue; }
				u[n] = u[n-1] + d;
			}
			pts[n] = point;
			n += 1;
		}
		if n < 2 { return; }
		let tangent = |j: usize| {
			let a = unit(delta(pts[j.saturating_sub(1)], pts[j]));
			let b = unit(delta(pts[j], pts[(j+1).min(n-1)]));
			let sum = std::array::from_fn(|k| a[k] + b[k]);
			if length(sum) < 0.01 { b } else { unit(sum) }
		};
		for i in 1..n {
			let mut c = parts::segment(&self.p, pts[i], pts[i-1], self.time, at.rgb, 0., power);
			c.g[0] = -44.;
			c.m[2..].fill(width);
			c.f[0] = layer as f32;
			c.c1[..3].copy_from_slice(&tangent(i));
			c.f[1..].copy_from_slice(&tangent(i-1));
			c.c1[3] = 1. - u[i] / u[n-1];
			c.g[2] = 1. - u[i-1] / u[n-1];
			self.out.push(c);
		}
	}
}

pub(super) fn emit(p: Part, at: &At<'_>, time: f32, out: &mut Vec<Card>, lights: &mut Vec<Light>) {
	let Kind::Filaments { mode: Mode::Painted(style), reach, gain } = p.kind else { return };
	let Some([r, a, b]) = at.normal else { return };
	if !r.is_finite() || r <= 0. { return; }
	let mut brush = Brush { p, time, out };
	let mut path = [at.pos; super::track::HIST + 1];
	let tail = at.hist.get(1..).unwrap_or_default();
	path[1..1+tail.len()].copy_from_slice(tail);
	let path = &path[..=tail.len()];
	let power = match style {
		Paint::Motor => motor(&mut brush, at, path, r, a),
		Paint::Disc => super::look_disc::face(&mut brush, at, path, r, axis(a), axis(b)),
		Paint::Agent => super::look_agents::shell(&mut brush, at, r, axis(a), axis(b)),
	};
	if power > 0. {
		lights.push(Light {
			pos: at.pos, seg: [0.; 3], rgb: std::array::from_fn(|k| at.rgb[k] * gain * power),
			reach: reach.min(8. * r), born: time, life: 0., shape: Default::default(),
		});
	}
}

fn motor(brush: &mut Brush<'_>, at: &At<'_>, path: &[V], r: f32, gap: f32) -> f32 {
	let [compact, clear] = brush.p.size;
	let span = path.windows(2).map(|p| length(delta(p[0],p[1]))).sum::<f32>();
	// G33's open jets and crowded motors differ continuously with the live
	// clearance and travel. No slot number, camera angle or baked trajectory.
	let open = (span / (clear * 4.)).min(1.) * ((gap / clear - 2.) / 2.5).clamp(0.,1.);
	let cap = compact + (clear - compact) * open;
	let d = (2. * r).min(cap) * (tune("wfx_ryno_head", 0.57) / 0.57).min(1.);
	if d <= 0.0001 { return 0.; }
	// Coincident nozzles at birth share one bright footprint.
	let share = (gap / d).clamp(0.125,1.);
	let head = brush.card(at, 3, d, (1.1 - 0.05 * open)*share);
	brush.out.push(head);
	if open > 0. {
		let mut sparks = brush.card(at, 6, d * (44. / 17.), open);
		sparks.f[3] = 17. / 44.;
		brush.out.push(sparks);
		brush.sheet(at, path, 5, d * (39. / 17.), open);
	}
	brush.sheet(at, &path[..path.len().min(7)], 4, d * (0.48 + 0.155 * open), (0.67 + 0.33 * open)*share);
	share
}
