//! Where metal really meets metal: for the sparks of the big weapon change. Points on the pieces' own skins are followed through the clip;
//! two pieces that touch and stop against each other (a hit) or slide along each other (grinding) give a place, and only such a place
//! gets sparks and their light. No drawing in here.
use super::clip::{Clip, Row};
use super::cut::Tri;
use super::pose::{self, cross, dot, point};
use std::collections::HashMap;

/// A place on the skin of a piece: piece, point, out of the skin (both in the piece's own frame).
#[derive(Clone, Copy)]
pub struct Metal {
	pub piece: u32,
	pub at: [f32; 3],
	pub out: [f32; 3],
}

/// Two pieces that touch, in the room.
#[derive(Clone, Copy)]
pub struct Touch {
	pub at: [f32; 3],
	pub out: [f32; 3],
	/// Metres per second: along each other, and how much of the movement between them ends here.
	pub slide: [f32; 3],
	pub stop: f32,
	pub speed: f32,
	/// The place on its piece, to follow it.
	pub on: Metal,
}

/// Metres: two skins nearer than this touch.
const NEAR: f32 = 0.011;
/// Metres between two points on a skin, about.
const GRAIN: f32 = 0.010;

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
	std::array::from_fn(|k| a[k] - b[k])
}

fn long(a: [f32; 3]) -> f32 {
	dot(a, a).sqrt()
}

fn unit(a: [f32; 3]) -> [f32; 3] {
	let l = long(a).max(1e-9);
	a.map(|x| x / l)
}

/// Points spread evenly over the skin of a piece; `t`: its faces that are metal.
pub fn sample<'a>(piece: u32, t: impl Iterator<Item = &'a Tri>, all: &mut Vec<Metal>) {
	// The rest of an area too small for a point goes on to the next face.
	let mut owed = 0.5f32;
	let mut n = 0u32;
	for t in t {
		let p = t.c.map(|c| c.p);
		let (a, b) = (sub(p[1], p[0]), sub(p[2], p[0]));
		let x = cross(a, b);
		let l = long(x);
		if l < 1e-12 {
			continue;
		}
		owed += (l * 0.5 / (GRAIN * GRAIN)).min(4000.);
		let mean: [f32; 3] = std::array::from_fn(|k| t.c.iter().map(|c| c.n[k]).sum());
		while owed >= 1. {
			owed -= 1.;
			n += 1;
			let (mut u, mut v) = ((n as f32 * 0.754_877_7).fract(), (n as f32 * 0.569_840_3).fract());
			if u + v > 1. {
				(u, v) = (1. - u, 1. - v);
			}
			all.push(Metal { piece, at: std::array::from_fn(|k| p[0][k] + a[k] * u + b[k] * v), out: unit(mean) });
		}
	}
}

/// Calls `f` for every job on some threads; the answers in the jobs' order.
pub fn each<T: Sync, R: Send>(jobs: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
	let n = std::thread::available_parallelism().map_or(2, |n| n.get() / 2).clamp(1, 8);
	let mut all: Vec<(usize, R)> = std::thread::scope(|s| {
		let f = &f;
		let run: Vec<_> = (0..n).map(|k| s.spawn(move || jobs.iter().enumerate().skip(k).step_by(n).map(|(i, j)| (i, f(j))).collect::<Vec<_>>())).collect();
		run.into_iter().flat_map(|r| r.join().unwrap_or_default()).collect()
	});
	all.sort_by_key(|x| x.0);
	all.into_iter().map(|x| x.1).collect()
}

/// Where all points are at one time; not a number = its piece is not there.
struct Now(Vec<[f32; 3]>);

impl Now {
	/// Nothing between a place and the eye.
	fn free(&self, p: [f32; 3], eye: [f32; 3]) -> bool {
		let (d, l) = (unit(sub(eye, p)), long(sub(eye, p)));
		!self.0.iter().any(|q| {
			let s = sub(*q, p);
			let along = dot(s, d);
			along > 0.016 && along < l && dot(s, s) - along * along < 0.008 * 0.008
		})
	}
}

/// What makes a touch a good one.
#[derive(Clone, Copy)]
pub enum Want {
	/// A blow: the movement ends there.
	Hard,
	/// A blow not far from this place.
	Near([f32; 3]),
	/// Something slides, whatever comes of it.
	Moves,
	/// This piece slides, not far from this place.
	Same(u32, [f32; 3]),
}

/// Metres round the place of `Want::Near` and `Want::Same`.
const ROUND: f32 = 0.12;

impl Want {
	fn worth(self, t: &Touch) -> f32 {
		let hard = if t.stop > 0.08 { t.stop.min(2.) } else { 0. };
		match self {
			Self::Hard => hard,
			Self::Near(p) => hard.min(1.) * (1. - long(sub(t.at, p)) / ROUND),
			Self::Moves => t.speed.min(2.),
			Self::Same(piece, p) => if t.on.piece == piece && t.speed > 0.15 { 1. - long(sub(t.at, p)) / ROUND } else { 0. },
		}
	}
	fn around(self) -> Option<[f32; 3]> {
		match self {
			Self::Near(p) | Self::Same(_, p) => Some(p),
			_ => None,
		}
	}
}

fn cell(p: [f32; 3]) -> [i32; 3] {
	p.map(|x| (x / NEAR).floor() as i32)
}

pub struct Finder<'a> {
	clip: &'a Clip,
	metal: &'a [Metal],
}

impl<'a> Finder<'a> {
	pub fn new(clip: &'a Clip, metal: &'a [Metal]) -> Self {
		Self { clip, metal }
	}

	pub fn places(&self, t: f32) -> (Row, Vec<Row>) {
		let p = pose::at(self.clip, t.max(0.));
		(p.root, p.places)
	}

	fn now(&self, p: &[Row]) -> Now {
		const GONE: [f32; 3] = [f32::NAN; 3];
		Now(self.metal.iter().map(|m| p.get(m.piece as usize).filter(|r| **r != pose::NONE).map_or(GONE, |r| point(r, m.at))).collect())
	}

	/// Out of the skin, in the room.
	fn out(&self, p: &[Row], i: usize) -> [f32; 3] {
		let (m, n) = (&p[self.metal[i].piece as usize], self.metal[i].out);
		std::array::from_fn(|k| m[k][0] * n[0] + m[k][1] * n[1] + m[k][2] * n[2])
	}

	/// Up to `n` places at `t` where two pieces touch that moved against each other just before; all seen from the eye, the best first, no
	/// two closer together than `apart`.
	pub fn touches(&self, t: f32, want: Want, n: usize, apart: f32) -> Vec<Touch> {
		const DT: f32 = 1. / 60.;
		let [far, before, places, after, late] = [-4., -1., 0., 1., 4.].map(|k| self.places(t + k * DT).1);
		let (now, eye) = (self.now(&places), pose::view(self.clip, t, 16. / 9.).eye);
		// How fast a point goes between two times; a piece that is not there at one of them has no way.
		let way = |a: &[Row], b: &[Row], i: usize| {
			let m = &self.metal[i];
			let (a, b) = (a.get(m.piece as usize).filter(|r| **r != pose::NONE)?, b.get(m.piece as usize).filter(|r| **r != pose::NONE)?);
			Some(sub(point(b, m.at), point(a, m.at)).map(|x| x / (3. * DT)))
		};
		let mut grid: HashMap<[i32; 3], Vec<u32>> = HashMap::new();
		let inside = |p: [f32; 3]| p[0].is_finite() && want.around().is_none_or(|c| long(sub(p, c)) < ROUND + NEAR);
		for (i, p) in now.0.iter().enumerate().filter(|(_, p)| inside(**p)) {
			grid.entry(cell(*p)).or_default().push(i as u32);
		}
		let mut found: Vec<(f32, Touch)> = Vec::new();
		for (c, own) in &grid {
			let near: Vec<usize> = (0..27).filter_map(|k| grid.get(&[c[0] + k % 3 - 1, c[1] + k / 3 % 3 - 1, c[2] + k / 9 - 1])).flatten().map(|&j| j as usize).collect();
			if near.iter().all(|&j| self.metal[j].piece == self.metal[near[0]].piece) {
				continue;
			}
			for &i in own {
				let (i, p) = (i as usize, now.0[i as usize]);
				let out = self.out(&places, i);
				// Its skin is turned to the eye.
				if dot(out, unit(sub(eye, p))) < 0.05 {
					continue;
				}
				let best = near.iter().filter(|&&j| self.metal[j].piece != self.metal[i].piece).map(|&j| (long(sub(now.0[j], p)), j)).filter(|x| x.0 < NEAR).min_by(|a, b| a.0.total_cmp(&b.0));
				let Some((_, j)) = best else { continue };
				let Some((v, w)) = way(&far, &before, i).zip(way(&far, &before, j)) else { continue };
				let slide = sub(v, w);
				let rest = way(&after, &late, i).zip(way(&after, &late, j)).map_or(slide, |(a, b)| sub(a, b));
				let speed = long(slide);
				let t = Touch { at: p, out, slide, stop: speed - long(rest), speed, on: self.metal[i] };
				let worth = want.worth(&t);
				if speed > 0.05 && worth > 0. {
					found.push((worth, t));
				}
			}
		}
		// The grid has no order of its own: equal ones by their place.
		found.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.at[0].total_cmp(&b.1.at[0])).then_with(|| a.1.at[2].total_cmp(&b.1.at[2])));
		let (mut out, mut tries): (Vec<Touch>, _) = (Vec::new(), 0);
		for (_, t) in found {
			if out.len() >= n || tries > 200 {
				break;
			}
			if out.iter().all(|o| long(sub(o.at, t.at)) > apart) {
				tries += 1;
				if now.free(t.at, eye) {
					out.push(t);
				}
			}
		}
		out
	}

	/// `touches`, some pictures earlier or later when that very one has too few: the clip's own time of a blow is not exact.
	pub fn blow(&self, t: f32, want: Want, n: usize, apart: f32) -> Vec<Touch> {
		let mut all: Vec<Touch> = Vec::new();
		for &k in if want.around().is_some() { &[0., 1., -1.][..] } else { &[0., 1., -1., 2., -2., 3.] } {
			let more = self.touches(t + k / 60., want, n, apart);
			for t in more {
				if all.len() < n && all.iter().all(|o| long(sub(o.at, t.at)) > apart) {
					all.push(t);
				}
			}
			if all.len() * 2 > n {
				break;
			}
		}
		all
	}

	/// The place of the skin nearest to `p` that is seen from the eye, at `t`.
	pub fn skin(&self, t: f32, p: [f32; 3]) -> Option<[f32; 3]> {
		let places = self.places(t).1;
		let (now, eye) = (self.now(&places), pose::view(self.clip, t, 16. / 9.).eye);
		let mut near: Vec<(f32, usize)> = now.0.iter().enumerate().map(|(i, q)| (long(sub(*q, p)), i)).filter(|x| x.0 < 0.4).collect();
		near.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
		near.iter().map(|x| x.1).filter(|&i| dot(self.out(&places, i), unit(sub(eye, now.0[i]))) > 0.05).step_by(6).take(80).map(|i| now.0[i]).find(|&q| now.free(q, eye))
	}
}
