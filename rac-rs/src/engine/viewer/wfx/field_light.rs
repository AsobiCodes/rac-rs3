//! Light the footprint of an energy field with a single lamp. A projected
//! highlight hugs the actual depth buffer, including steps and deck seams.
use super::{
	current,
	look_power::tune,
	parts::{self, Card, Light, hash},
	rows::{Class, Part, When},
};
type V = [f32; 3];

pub(super) fn pitch(flat: bool) -> f32 {
	tune("wfx_cell_size", 0.30).clamp(0.09, 1.) * if flat { 1.1 } else { 0.80 }
}

pub(super) fn foot(skin: Card, flat: bool, axis: V, time: f32, out: &mut Vec<Card>, lights: &mut Vec<Light>) {
	let r = 0.5 * skin.m[2];
	let h = 0.5 * skin.m[3];
	let [x, y, z, _] = skin.p0;
	let tint = if flat { [skin.c0[0], skin.c0[1], skin.c0[2]] } else { [0.035, 0.71, 1.] };
	let gain = tune("wfx_cell_power", 5.8);
	let lamp = Light {
		pos: [x, y, z - h * if flat { 0.44 } else { 0.29 }],
		seg: if flat { axis.map(|v| v * 0.68 * r) } else { [0.; 3] },
		rgb: tint.map(|v| v * gain),
		reach: tune("wfx_cell_radius", 6.4).clamp(0.2, 24.),
		born: time,
		life: 0.,
		shape: super::lamp::Shape { flick: 0.11, ..Default::default() },
	};
	lights.push(lamp);
	let glow = tune("wfx_cell_ground", 1.);
	if glow <= 0. || gain <= 0. {
		return;
	}
	let mut stamp = skin;
	stamp.p0[2] -= h * 0.86;
	stamp.g[2] = -3.;
	stamp.f[3] = pitch(flat);
	stamp.b[..3].copy_from_slice(&axis);
	stamp.g[0] = if flat { 1. } else { 0. };
	stamp.m[2] = r * if flat { 2.42 } else { 2.94 };
	stamp.m[3] = stamp.m[2];
	stamp.c0 = [tint[0], tint[1], tint[2], glow * (gain / 5.8).min(2.)];
	out.push(stamp);
}

pub(super) fn chips(grid: Part, point: V, outward: V, flat: bool, time: f32, q: u8, seed: u32, out: &mut Vec<Card>) {
	let mut p = grid;
	p.when = When::Birth;
	p.life = 0.45;
	p.class = Class::Spark;
	let count = parts::count_at(if flat { 8 } else { 4 }, q) as u32;
	for j in 0..count {
		let v = parts::in_cone(outward, 1.53, hash(seed, 4 * j), hash(seed, 4 * j + 1));
		let spin = hash(seed, 4 * j + 2);
		let speed = 2.2 + hash(seed, 4 * j + 3) * 5.1;
		let mut chip = parts::base(&p, 9, point, time, [1.; 4], 0.);
		chip.v0 = [v[0] * speed, v[1] * speed, v[2] * speed + 1.6, 0.3 + 0.29 * spin];
		chip.m = [8.8, 2.4, pitch(flat) * (0.36 + spin * 0.58), 0.025];
		chip.g[0] = spin;
		chip.c0 = if flat { [1.48, 0.36, 2.15, 1.] } else { [0.27, 1.7, 2.15, 1.] };
		chip.c1 = [0.35, 0.4, 1., 0.];
		out.push(chip);
	}
}

// Short electrical fringes graze the spherical shell between contacts.
pub(super) fn fringe(p: Part, c: V, r: f32, t: f32, out: &mut Vec<Card>) {
	for j in 0..3 {
		let a = t * 3.1 + j as f32 * 2.0944;
		let z = 0.82 * (a * 1.67).sin();
		let k = (1. - z * z).sqrt();
		let at = |b: f32| [c[0] + 1.02 * r * b.cos() * k, c[1] + 1.02 * r * b.sin() * k, c[2] + r * z];
		let f = (0.5 + 0.5 * (13.7 * t + 2.6 * j as f32).sin()).powi(3);
		if f > 0.08 {
			current::strand(p, at(a), at(a + 0.64), t, 0.18 * r, 1.1 * f, 0.15 + j as f32 * 0.26, out);
		}
	}
}
