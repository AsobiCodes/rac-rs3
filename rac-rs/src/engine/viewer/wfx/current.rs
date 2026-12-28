//! Bundles of discharge filaments. World spans supply parallax and depth.
//! The fragment shader splits each span into turbulent strands and a veil.
//! Keep the phase stable per source, including interpolated redraws.
use super::{
	atlas, lamp,
	look_power::tune,
	parts::{self, At, Card, Light, hash},
	rows::{Cell, Class, Kind, Look, Part, When},
};
type V = [f32; 3];
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
	Chain,
	Charge,
	Knot,
	Painted(super::look_ry3no::Paint), // g44
	Surface,
	Rift, // g41
	Shock, ShockStar, ShockSpray, Nitro, NitroWake, // g43
	Storm,
	Tip,
	Flash,
	Impact,
}

fn part(mode: Mode, scale: f32, reach: f32, gain: f32) -> Part {
	let (when, life) = match mode {
		Mode::Flash => (When::Birth, 0.12),
		Mode::Impact => (When::Birth, 0.36),
		_ => (When::Live, 0.),
	};
	Part {
		kind: Kind::Filaments { mode, reach, gain },
		class: Class::Sprite,
		when,
		cell: Cell { layer: 0, first: atlas::C_STREAK, frames: 1, grid: 4 },
		size: [scale; 2],
		colour: [[1.; 4]; 2],
		life,
		additive: true,
		glow: 1.,
		tinted: false,
	}
}

pub fn flight(name: &'static str, storm: bool) -> &'static Look {
	let size = if storm { tune("wfx_storm_scale", 1.33).clamp(0.6, 2.4) } else { 1. };
	let p = part(
		if storm { Mode::Storm } else { Mode::Charge },
		tune("wfx_coil_size", 1.36) * size,
		(tune("wfx_coil_radius", 10.5) * size).clamp(0.2, 24.),
		tune("wfx_coil_power", 15.) * size,
	);
	Box::leak(Box::new(Look { name, parts: Box::leak(vec![p].into_boxed_slice()) }))
}

pub fn chain() -> &'static Look {
	let p = part(Mode::Chain, 0.12, tune("wfx_chain_m", 3.3), tune("wfx_chain_power", 3.6));
	Box::leak(Box::new(Look { name: "Selected arc", parts: Box::leak(vec![p].into_boxed_slice()) }))
}

pub fn tip(base: &'static Look) -> &'static Look {
	let mut v = Vec::new();
	for p in base.parts {
		match p.kind {
			Kind::Light { reach, gain } | Kind::LineLight { reach, gain, .. } => v.push(part(Mode::Tip, 0.39, reach, gain)),
			Kind::Sprite { .. } | Kind::Ion { .. } | Kind::Flash => {}
			_ => v.push(*p),
		}
	}
	Box::leak(Box::new(Look { name: base.name, parts: Box::leak(v.into_boxed_slice()) }))
}

pub(super) fn burst(hit: bool, scale: f32) -> Part {
	part(if hit { Mode::Impact } else { Mode::Flash }, scale, 0., 0.)
}

fn shift(p: V, v: V, f: f32) -> V {
	std::array::from_fn(|k| p[k] + v[k] * f)
}
fn towards(a: V, b: V, f: f32) -> V {
	std::array::from_fn(|k| a[k] + (b[k] - a[k]) * f)
}
fn axis(seed: u32, j: u32) -> V {
	parts::in_cone([0., 0., 1.], std::f32::consts::PI, hash(seed, j + 5), hash(seed, j + 955))
}
fn noise(x: f32, key: u32) -> f32 {
	let a = x.floor() as u32;
	let u = x.fract();
	let f = u * u * (3. - 2. * u);
	hash(key, a) * (1. - f) + hash(key, a.wrapping_add(1)) * f
}
fn pulse(t: f32, seed: u32, storm: bool) -> f32 {
	let x = noise(t * 21.3, seed) * 0.63 + noise(t * 9.7, seed ^ 0x88fa) * 0.37;
	let depth = tune("wfx_current_flicker", 0.86).min(1.25) * if storm { 1.25 } else { 1. };
	(1. + depth * (x - 0.44)).clamp(0.58, 1.8)
}

// g.x on a segment is normally zero. Positive values are an independent
// noise coordinate for its strands. Endpoints are always at real depth.
pub(super) fn strand(mut p: Part, a: V, b: V, time: f32, width: f32, power: f32, phase: f32, out: &mut Vec<Card>) {
	p.size = [width, width * 0.68];
	if matches!(p.kind, Kind::Filaments { mode: Mode::Tip, .. }) && p.colour[0][0] > p.colour[0][2] {
		p.colour[0][3] = power;
		p.colour[1][3] = 0.;
	} else {
		p.colour = [[0.155, 0.36, 1., power], [0.06, 0.19, 1., 0.]];
	}
	p.tinted = false;
	let mut c = parts::segment(&p, a, b, time, [1.; 4], 0., 1.);
	c.g[0] = 1. + phase * 47.;
	out.push(c);
}

pub(super) fn emit(p: Part, at: &At<'_>, time: f32, q: u8, seed: u32, out: &mut Vec<Card>, lights: &mut Vec<Light>) {
	let Kind::Filaments { mode, reach, gain } = p.kind else { return };
	if mode == Mode::Rift { return super::look_rift::emit(p, at, time, seed, out, lights); } // g41
	if matches!(mode, Mode::Shock | Mode::ShockStar | Mode::ShockSpray | Mode::Nitro | Mode::NitroWake) { return super::look_shock_nitro::emit(p, at, time, seed, out, lights); } // g43
	if matches!(mode, Mode::Painted(_)) { return super::look_ry3no::emit(p, at, time, out, lights); } // g44
	if matches!(mode, Mode::Knot | Mode::Surface) {
		return super::look_coil::emit(p, at, time, seed, out, lights);
	}
	let storm = mode == Mode::Storm;
	let tip = mode == Mode::Tip;
	let hit = mode == Mode::Impact;
	let t = time * tune("wfx_current_speed", 1.).clamp(0.1, 3.) * if storm { 1.32 } else { 1. };
	let flash = pulse(t, seed, storm);
	let radius = at.normal.map_or(if storm { 0.6 } else { 0.45 }, |x| x[0]).clamp(0.01, 0.6);
	let scale = if tip || mode == Mode::Flash {
		p.size[0]
	} else if hit {
		radius
	} else {
		radius * (p.size[0] / if storm { 1.81 } else { 1.36 }).clamp(0.2, 1.08)
	};
	let r = scale * tune("wfx_current_reach", 1.).clamp(0.1, 1.08);
	let intensity = tune("wfx_current_threads", 1.) * flash * if tip { tune("wfx_lash_tip", 0.46) } else { 1. };
	if p.when == When::Live {
		let light = Part {
			kind: Kind::LineLight { reach, gain: gain * flash, flick: 0., back: 0, tail: 0. },
			colour: if tip && p.colour[0][0] > p.colour[0][2] { p.colour } else { [[0.125, 0.345, 1., 1.]; 2] },
			..p
		};
		lights.extend(lamp::make(&light, at, time, seed));
	}
	if mode == Mode::Chain {
		if let Some(b) = at.to {
			for j in 0..=u32::from(q) {
				strand(p, at.pos, b, time, 0.14 + 0.07 * j as f32, intensity * 0.52, hash(seed, j + 63), out);
			}
		}
		return;
	}
	// A faster surge stretches the knot towards a secondary concentration.
	// The drift is anisotropic to avoid a rotating round cage.
	let bend = axis(seed, 77);
	let drift = axis(seed, 336);
	let head = shift(at.pos, drift, 0.085 * r * (t * 19.).sin());
	let lobe = shift(head, bend, r * (0.06 + 0.16 * noise(t * 6.4, seed ^ 51)));
	let count = if tip { 4 } else { 7 + 3 * u32::from(q) + if storm { 4 } else { 0 } };
	for j in 0..count {
		let z = hash(seed, j) * 6.283185;
		let home = towards(head, lobe, hash(seed, 74 + j).powi(2));
		let arm = axis(seed, j + 90);
		let side = axis(seed, j + 110);
		let reach = r * (0.27 + 0.36 * noise(t * 8.1 + z, j + seed.wrapping_shr(2)));
		let a = shift(home, arm, -reach * 0.26);
		let b = shift(shift(home, arm, reach * (0.64 + 0.29 * (z + t * 23.).sin())), side, reach * 0.53 * (z + t * 11.).cos());
		let c = shift(home, side, reach * (0.5 + 0.38 * (z - t * 16.).cos()));
		let w = r * (0.29 + 0.12 * hash(seed, j + 16));
		strand(p, a, b, time, w, intensity * 0.85, hash(seed, j + 102), out);
		strand(p, b, c, time, w, intensity * 0.56, hash(seed, j + 114), out);
		strand(p, c, head, time, w, intensity * 0.72, hash(seed, j + 152), out);
	}
	let limbs: u32 = if tip {
		3
	} else if hit {
		14
	} else if storm {
		13
	} else {
		8
	};
	for j in 0..limbs {
		let k = seed ^ j.wrapping_mul(7963u32);
		let u = noise(t * 12.7, k);
		let direction = axis(k, 27);
		let curl = axis(k, 54);
		let mut d = shift(direction, curl, 0.42 * (t * 14. + j as f32).sin());
		if hit {
			d[2] = if j % 3 == 0 { d[2].abs() } else { d[2] * 0.1 };
		}
		let length = r * (0.37 + u * u * 0.42);
		let base = head;
		let elbow = shift(shift(base, d, 0.47 * length), curl, 0.20 * length);
		let end = shift(base, d, length);
		let w = r * (0.19 + u * 0.26);
		strand(p, base, elbow, time, w, intensity * 0.38, hash(k, 40), out);
		strand(p, elbow, end, time, w * 0.78, intensity * 0.14, hash(k, 70), out);
		if q > 1 && u > 0.38 {
			strand(p, elbow, shift(end, curl, 0.37 * length), time, w * 0.51, intensity * 0.085, hash(k, 13), out);
		}
	}
	if hit {
		// The mark pass reconstructs the receiver at scene depth, including walls.
		let mut mark = parts::base(&p, parts::K_SPRITE, at.pos, time, [1.; 4], 0.);
		mark.g[2] = -2.;
		mark.m[2] = 1.65 * r;
		mark.m[3] = 2.1 * r;
		mark.v0[3] = tune("wfx_coil_impact_s", 0.55).clamp(0.05, 1.5);
		mark.g[0] = hash(seed, 2);
		mark.c0 = [0.1, 0.28, 1., tune("wfx_current_surface", 1.)];
		out.push(mark);
	}
}

pub(super) fn wake(mut p: Part, at: &At<'_>, time: f32, seed: u32, q: u8, out: &mut Vec<Card>, lights: &mut Vec<Light>) {
	let Some(end) = at.to else { return };
	let Kind::Filaments { mode, .. } = p.kind else { return };
	if mode == Mode::Rift { return; } // g41
	if matches!(mode, Mode::Shock | Mode::ShockStar | Mode::ShockSpray | Mode::Nitro | Mode::NitroWake) { return; } // g43
	if matches!(mode, Mode::Painted(_)) { return; } // g44
	if matches!(mode, Mode::Chain | Mode::Knot | Mode::Surface) {
		return;
	}
	let span: V = std::array::from_fn(|k| at.pos[k] - end[k]);
	let dist = span.iter().map(|x| x * x).sum::<f32>();
	if !(0.0025..36.).contains(&dist) {
		return;
	}
	let tip = mode == Mode::Tip;
	p.when = When::Birth;
	p.class = Class::Trail;
	p.life = if tip { tune("wfx_wake_s", 0.15) } else { tune("wfx_coil_trail_s", 0.32) };
	if p.life <= 0. {
		return;
	}
	let w = if tip { p.size[0] } else { at.normal.map_or(0.45, |x| x[0]).clamp(0.01, 0.60) };
	for j in 0..=u32::from(q) {
		let drift = axis(seed, j);
		let a = shift(at.pos, drift, w * 0.06);
		let b = shift(end, drift, w * (0.09 + 0.29 * hash(seed, j + 41)));
		strand(p, a, b, time, w * 0.33, if tip { 0.28 } else { 0.33 }, hash(seed, j + 77), out);
	}
	if !tip {
		p.kind = Kind::LineLight {
			reach: tune("wfx_coil_trail_m", 5.8),
			gain: tune("wfx_coil_trail_power", 2.65),
			flick: 0.12,
			back: 0,
			tail: 0.35,
		};
		p.colour = [[0.09, 0.26, 1., 1.]; 2];
		lights.extend(lamp::make(&p, at, time, seed));
	}
	p.kind = Kind::Burst { count: 4, speed: [0.5, 2.5], cone: 2.2, gravity: 2.8, drag: 2., stretch: 0.047, floor: -1. };
	p.cell.first = atlas::C_DOT;
	p.size = [0.045, 0.008];
	p.colour = [[0.5, 0.9, 2.9, 0.9], [0.06, 0.16, 1., 0.]];
	parts::burst(&p, at, span.map(|v| -v), seed, q, time, out);
}
