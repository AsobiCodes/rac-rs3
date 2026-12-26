//! The inside of a plate: a ribbed frame a few millimetres under its inner skin, with two wires, two brass pins and a small damper. Made
//! from the plate's own cut shape, so every weapon has it and no clip carries it. (The film's our own tool `inner`.)
use super::clip::Piece;
use super::cut::Tri;
use super::pose::{cross, dot};
use std::f32::consts::{PI, TAU};

/// One corner: place and normal in the weapon frame, what it is made of (levelup.wgsl, material 13).
pub type Point = ([f32; 3], [f32; 3], u8);
const SKIN: u8 = 0;
const RIB: u8 = 1;
const BRASS: u8 = 2;
const WIRE: u8 = 3;
/// The mechanism fills everything nearer to the axis.
const CORE: f32 = 0.0855;
const ACROSS: usize = 15;

struct Frame {
	axis_z: f32,
	x: Vec<f32>,
	a: Vec<f32>,
	/// Radius of the frame at every place of the grid.
	r: Vec<f32>,
	/// Room for it there: behind a skin that is far enough from the axis and does not glow.
	free: Vec<bool>,
}

fn turn(a: f32) -> f32 {
	(a + PI).rem_euclid(TAU) - PI
}

fn part(v: &mut [f32], k: f32) -> f32 {
	v.sort_unstable_by(f32::total_cmp);
	v[((v.len() - 1) as f32 * k) as usize]
}

/// Middle and half of the angle a plate covers, from the points of its outer part.
fn spread(tris: &[Tri], axis_z: f32) -> Option<(f32, f32)> {
	if tris.is_empty() {
		return None;
	}
	let p: Vec<[f32; 2]> = tris.iter().flat_map(|t| t.c.iter().map(|c| [c.p[1], c.p[2] - axis_z])).collect();
	let mut r: Vec<f32> = p.iter().map(|p| p[0].hypot(p[1])).collect();
	let low = part(&mut r, 0.30);
	let p: Vec<_> = p.into_iter().filter(|p| p[0].hypot(p[1]) > low).collect();
	if p.is_empty() {
		return None;
	}
	let middle = |k: usize| part(&mut p.iter().map(|p| p[k]).collect::<Vec<_>>(), 0.5);
	let a = middle(1).atan2(middle(0));
	let mut d: Vec<f32> = p.iter().map(|p| turn(p[1].atan2(p[0]) - a)).collect();
	let (lo, hi) = (part(&mut d, 0.03), part(&mut d, 0.97));
	Some((a + (lo + hi) * 0.5, ((hi - lo) * 0.5).min(1.4)))
}

impl Frame {
	fn at(&self, i: usize, j: usize) -> f32 {
		self.r[i * ACROSS + j]
	}

	fn place(&self, x: f32, a: f32, r: f32) -> [f32; 3] {
		[x, r * a.cos(), r * a.sin() + self.axis_z]
	}

	fn cell(&self, x: f32, a: f32) -> (usize, usize) {
		let k = |v: &[f32], q: f32| (((q - v[0]) / (v[v.len() - 1] - v[0]).max(1e-6) * (v.len() - 1) as f32) as usize).min(v.len() - 1);
		(k(&self.x, x), k(&self.a, a))
	}

	fn near(&self, x: f32, a: f32) -> f32 {
		let (i, j) = self.cell(x, a);
		self.at(i, j)
	}

	/// Room along the whole way.
	fn room(&self, way: &[[f32; 3]]) -> bool {
		way.windows(2).all(|w| (0..=6).all(|k| {
			let k = k as f32 / 6.;
			let (i, j) = self.cell(w[0][0] + (w[1][0] - w[0][0]) * k, w[0][1] + (w[1][1] - w[0][1]) * k);
			self.free[i * ACROSS + j]
		}))
	}
}

/// How far out the plate's inner skin is along every ray of the grid; NaN = nothing there, below 0 = it glows.
fn skin(tris: &[Tri], glows: &[bool], x: &[f32], a: &[f32], axis_z: f32) -> Vec<f32> {
	let mut h = vec![f32::NAN; x.len() * a.len()];
	for (t, &glow) in tris.iter().zip(glows) {
		let p = t.c.map(|c| c.p);
		let (lo, hi) = (p.iter().map(|p| p[0]).fold(f32::MAX, f32::min), p.iter().map(|p| p[0]).fold(f32::MIN, f32::max));
		let e = [std::array::from_fn(|k| p[1][k] - p[0][k]), std::array::from_fn(|k| p[2][k] - p[0][k])];
		for i in x.partition_point(|&q| q < lo)..x.partition_point(|&q| q <= hi) {
			for (j, a) in a.iter().enumerate() {
				let d = [0., a.cos(), a.sin()];
				let q = cross(d, e[1]);
				let det = dot(e[0], q);
				if det.abs() < 1e-12 {
					continue;
				}
				let s = [x[i] - p[0][0], CORE * d[1] - p[0][1], CORE * d[2] + axis_z - p[0][2]];
				let u = dot(s, q) / det;
				let w = cross(s, e[0]);
				let (v, far) = (dot(d, w) / det, dot(e[1], w) / det);
				if u < 0. || v < 0. || u + v > 1. || !(0. ..0.4).contains(&far) {
					continue;
				}
				let at = &mut h[i * ACROSS + j];
				*at = at.min(if glow { -1. } else { CORE + far });
			}
		}
	}
	h
}

fn tube(out: &mut Vec<Point>, f: &Frame, way: &[[f32; 3]], r: f32, sides: usize, what: u8, hidden: &dyn Fn([f32; 3]) -> bool) {
	if !f.room(way) || way.iter().any(|&[x, a, q]| !hidden(f.place(x, a, q + r))) {
		return;
	}
	let p: Vec<[f32; 3]> = way.iter().map(|&[x, a, q]| f.place(x, a, q)).collect();
	let mut rings: Vec<Vec<([f32; 3], [f32; 3])>> = Vec::with_capacity(p.len());
	for i in 0..p.len() {
		let (a, b) = (p[i.saturating_sub(1)], p[(i + 1).min(p.len() - 1)]);
		let unit = |v: [f32; 3]| v.map(|k| k / dot(v, v).sqrt().max(1e-9));
		let d = unit(std::array::from_fn(|k| b[k] - a[k]));
		let s = unit(cross(d, if d[2].abs() < 0.9 { [0., 0., 1.] } else { [0., 1., 0.] }));
		let t = cross(d, s);
		rings.push((0..sides).map(|c| {
			let (sn, cs) = (c as f32 / sides as f32 * TAU).sin_cos();
			let n: [f32; 3] = std::array::from_fn(|k| cs * s[k] + sn * t[k]);
			(std::array::from_fn(|k| p[i][k] + n[k] * r), n)
		}).collect());
	}
	for w in rings.windows(2) {
		for c in 0..sides {
			let e = (c + 1) % sides;
			for (p, n) in [w[0][c], w[0][e], w[1][e], w[0][c], w[1][e], w[1][c]] {
				out.push((p, n, what));
			}
		}
	}
}

/// Three corners at a time. Nothing for whole parts and for what does not lie round the axis like a plate, and never anything that
/// stands out of the skin: `hidden` says whether the closed weapon and the plate hide a place. `glows`: per triangle, is it a lit window.
pub fn frame(piece: &Piece, tris: &[Tri], glows: &[bool], axis_z: f32, works: (f32, f32), seed: usize, hidden: &dyn Fn([f32; 3]) -> bool) -> Vec<Point> {
	let mut out = Vec::new();
	let (Some((middle, half)), false) = (spread(tris, axis_z), piece.planes.is_empty()) else { return out };
	let ends = tris.iter().flat_map(|t| t.c.iter().map(|c| c.p[0])).fold((f32::MAX, f32::MIN), |e, x| (e.0.min(x), e.1.max(x)));
	let long = ends.1 - ends.0;
	// Past the ends of the mechanism there is nothing to work with.
	let middle_x = (ends.0 + ends.1) * 0.5;
	if long < 0.02 || half < 0.05 || middle_x < works.0 - 0.15 || middle_x > works.1 + 0.06 {
		return out;
	}
	let n = ((long / 0.007) as usize).clamp(9, 26);
	let row = |a: f32, b: f32, n: usize| (0..n).map(|i| a + (b - a) * i as f32 / (n - 1) as f32).collect::<Vec<_>>();
	let (x, a) = (row(ends.0 + 0.003, ends.1 - 0.003, n), row(middle - half * 0.96, middle + half * 0.96, ACROSS));
	let h = skin(tris, glows, &x, &a, axis_z);
	let mut there: Vec<f32> = h.iter().copied().filter(|h| *h > 0.).collect();
	if there.len() * 4 < h.len() {
		return out;
	}
	let usual = part(&mut there, 0.5);
	let ribs = ((long / 0.045) as usize).max(2) as f32;
	let mut rib = vec![false; h.len()];
	let mut r = vec![0.; h.len()];
	let mut free = vec![false; h.len()];
	for i in 0..n {
		for j in 0..ACROSS {
			let (u, w) = (i as f32 / (n - 1) as f32, j as f32 / (ACROSS - 1) as f32);
			let mut low = f32::MAX;
			for k in 0..9 {
				let (p, q) = ((i + k / 3).saturating_sub(1).min(n - 1), (j + k % 3).saturating_sub(1).min(ACROSS - 1));
				let v = h[p * ACROSS + q];
				low = low.min(if v.is_nan() { -1. } else { v });
			}
			let across = ((u * ribs + 0.5).rem_euclid(1.) - 0.5).abs() / ribs * long < 0.0048;
			rib[i * ACROSS + j] = across || !(0.13..=0.87).contains(&w) || (w - 0.5).abs() < 0.04 || ((u * ribs).fract() - w).abs() < 0.09;
			let deep = if rib[i * ACROSS + j] { 0.010 } else { 0.0045 };
			free[i * ACROSS + j] = low > usual - 0.03 && low - deep > CORE - 0.002;
			r[i * ACROSS + j] = low - deep;
		}
	}
	let f = Frame { axis_z, x, a, r, free };
	let ok = |i: usize, j: usize| f.free[i * ACROSS + j];
	for i in 0..n - 1 {
		for j in 0..ACROSS - 1 {
			if !(ok(i, j) && ok(i + 1, j + 1) && ok(i + 1, j) && ok(i, j + 1)) {
				continue;
			}
			let raised = [(i, j), (i + 1, j), (i, j + 1), (i + 1, j + 1)].iter().any(|&(i, j)| rib[i * ACROSS + j]);
			let p = |i: usize, j: usize| f.place(f.x[i], f.a[j], f.at(i, j));
			for mut t in [[p(i, j), p(i + 1, j), p(i + 1, j + 1)], [p(i, j), p(i + 1, j + 1), p(i, j + 1)]] {
				if !t.iter().all(|&p| hidden(p)) {
					continue;
				}
				let normal = |t: &[[f32; 3]; 3]| {
					let n = cross(std::array::from_fn(|k| t[1][k] - t[0][k]), std::array::from_fn(|k| t[2][k] - t[0][k]));
					n.map(|k| k / dot(n, n).sqrt().max(1e-12))
				};
				let mut n = normal(&t);
				if dot(n, [0., t[0][1], t[0][2] - axis_z]) > 0. {
					t.swap(1, 2);
					n = normal(&t);
				}
				out.extend(t.map(|p| (p, n, if raised { RIB } else { SKIN })));
			}
		}
	}
	let deep = |x: f32, a: f32, by: f32| (f.near(x, a) - by).max(CORE - 0.004);
	for c in 0..2usize {
		let dice = ((seed * 2 + c) as f32 * 0.618_034).fract() * 1.1 - 0.55;
		let way: Vec<[f32; 3]> = (0..12).map(|k| {
			let k = k as f32;
			let (x, a) = (ends.0 + 0.01 + (long - 0.02) * k / 11., middle + half * dice + half * 0.16 * (k * 1.14 + (seed + c) as f32).sin());
			[x, a, deep(x, a, 0.004)]
		}).collect();
		tube(&mut out, &f, &way, 0.0021, 5, WIRE + ((seed + c) % 3) as u8, hidden);
	}
	for k in [0.18, 0.82] {
		let x = ends.0 + long * k;
		let q = deep(x, middle, 0.003);
		tube(&mut out, &f, &[[x, middle - half * 0.42, q], [x, middle, q], [x, middle + half * 0.42, q]], 0.0048, 8, BRASS, hidden);
	}
	let (x, a) = (ends.0 + long * 0.5, middle + half * 0.45);
	let q = deep(x, middle + half * 0.5, 0.004);
	tube(&mut out, &f, &[[x - long * 0.30, a, q], [x - 0.002, a, q]], 0.0042, 8, RIB, hidden);
	tube(&mut out, &f, &[[x - 0.002, a, q], [x + long * 0.28, a, q]], 0.0022, 6, BRASS, hidden);
	out
}
