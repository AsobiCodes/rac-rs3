//! [PC] The trail of a swung tool: a wide soft band behind its head, like the motion blur of a camera. The pack feeds the head's place once
//! a field (`Swing::push`), the picture asks for the band at any time between two fields (`Swing::tris`). The band runs through the places on a
//! smooth curve, turns its flat side to the eye (so it never becomes a hair line when the swing is seen from its edge), is brightest right
//! behind the head and fades to the tail in streaks of unequal length. A burning tool leaves a band of flame colours that rises a little.
//! It adds light and is tested against the world's depth. Knobs (`RAC_TUNE`): swing_len swing_gain swing_wide swing_tail.
use crate::viewer::gpu::layer_fx::WorldTri;
use rac_formats::level::Texture;
use std::collections::VecDeque;
use std::sync::{Arc, OnceLock};

type V = [f32; 3];

/// Points along the band and streaks across it.
const STEPS: usize = 30;
const LANES: usize = 12;
/// Fields a place is kept.
const KEEP: u64 = 24;

/// The head in one field: its middle, the way from the middle to its outer end, how thick it is around, how hard it swings (0..1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Head {
	pub at: V,
	pub reach: V,
	pub thick: f32,
	pub power: f32,
}

#[derive(Default)]
pub struct Swing {
	heads: VecDeque<(u64, Head)>,
}

fn add(a: V, b: V, k: f32) -> V {
	std::array::from_fn(|i| a[i] + b[i] * k)
}

fn dot(a: V, b: V) -> f32 {
	a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: V, b: V) -> V {
	[a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn unit(a: V) -> Option<V> {
	let l = dot(a, a).sqrt();
	(l > 1e-5 && l.is_finite()).then(|| a.map(|x| x / l))
}

fn smooth(x: f32) -> f32 {
	let x = x.clamp(0.0, 1.0);
	x * x * (3.0 - 2.0 * x)
}

/// A curve through four places, between the second and the third.
fn curve(p: [V; 4], t: f32) -> V {
	std::array::from_fn(|k| {
		let [a, b, c, d] = p.map(|v| v[k]);
		b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)))
	})
}

fn dice(i: usize, k: f32) -> f32 {
	((i as f32 * 12.9898 + k * 78.233).sin() * 43758.547).fract().abs()
}

fn blank() -> Arc<Texture> {
	static T: OnceLock<Arc<Texture>> = OnceLock::new();
	T.get_or_init(|| Arc::new(Texture { w: 1, h: 1, rgba: vec![[255; 4]] })).clone()
}

/// One cut through the band: its middle, half its width as a vector, the strength, the age 0 (head) to 1 (tail).
struct Cut {
	at: V,
	half: V,
	power: f32,
	age: f32,
}

impl Swing {
	pub fn clear(&mut self) {
		self.heads.clear();
	}

	pub fn is_empty(&self) -> bool {
		self.heads.is_empty()
	}

	/// The newest field fed.
	pub fn last(&self) -> Option<(u64, Head)> {
		self.heads.back().copied()
	}

	/// The head in `field`. A gap or a jump of the head starts a new band.
	pub fn push(&mut self, field: u64, head: Head) {
		if let Some((f, h)) = self.last() {
			let d = add(head.at, h.at, -1.0);
			if field <= f || field - f > 2 || dot(d, d) > 9.0 {
				self.clear();
			}
		}
		self.heads.push_back((field, head));
		while self.heads.front().is_some_and(|(f, _)| field - f > KEEP) {
			self.heads.pop_front();
		}
	}

	/// The head at a time between the fields.
	fn head(&self, time: f64) -> Option<Head> {
		let n = self.heads.len();
		let i = self.heads.iter().rposition(|(f, _)| *f as f64 <= time)?;
		let (f, a) = self.heads[i];
		if i + 1 == n {
			return Some(a);
		}
		let (g, b) = self.heads[i + 1];
		let t = ((time - f as f64) / (g - f) as f64) as f32;
		let four = |get: fn(&Head) -> V| curve([get(&self.heads[i.saturating_sub(1)].1), get(&a), get(&b), get(&self.heads[(i + 2).min(n - 1)].1)], t);
		Some(Head { at: four(|h| h.at), reach: four(|h| h.reach), thick: a.thick + (b.thick - a.thick) * t, power: a.power + (b.power - a.power) * t })
	}

	fn cuts(&self, now: f64, eye: V) -> Vec<Cut> {
		let len = crate::devtune::f32("swing_len", 7.0).max(1.0) as f64;
		let wide = crate::devtune::f32("swing_wide", 1.0);
		let mut out: Vec<Cut> = Vec::with_capacity(STEPS + 1);
		let mut side: Option<V> = None;
		for i in 0..=STEPS {
			let age = i as f32 / STEPS as f32;
			let time = now - len * age as f64;
			let (Some(h), Some(before)) = (self.head(time), self.head((time - 0.25).max(self.heads[0].0 as f64))) else { break };
			let ahead = self.head(time + 0.25).unwrap_or(h);
			let across = unit(add(ahead.at, before.at, -1.0)).and_then(|way| unit(add(h.at, eye, -1.0)).map(|v| cross(way, v)));
			// Seen along its own way the band has no side: it keeps the one it had.
			let n = match (across, side) {
				(Some(c), Some(s)) => {
					let c = if dot(c, s) < 0.0 { c.map(|x| -x) } else { c };
					unit(add(c, s, 0.25)).unwrap_or(s)
				}
				(Some(c), None) => match unit(c) {
					Some(c) => c,
					None => continue,
				},
				(None, Some(s)) => s,
				_ => continue,
			};
			side = Some(n);
			let r = dot(h.reach, n);
			let half = (r * r + h.thick * h.thick).sqrt() * wide * (1.0 - 0.45 * age);
			out.push(Cut { at: h.at, half: n.map(|x| x * half), power: h.power, age });
		}
		out
	}

	/// The band at the time `now` (in fields), added to `out`. `colour`: the tool's light; `fire`: it burns.
	pub fn tris(&self, now: f64, eye: V, colour: V, fire: bool, out: &mut Vec<WorldTri>) {
		if self.heads.len() < 2 || self.heads.iter().all(|(_, h)| h.power <= 0.0) {
			return;
		}
		let cuts = self.cuts(now, eye);
		if cuts.iter().all(|c| c.power < 0.01) {
			return;
		}
		let gain = crate::devtune::f32("swing_gain", 1.0) * if fire { 1.5 } else { 1.0 };
		let tex = blank();
		let point = |c: &Cut, j: usize| {
			let w = j as f32 / LANES as f32;
			let up = if fire { 0.35 * c.age * c.age * (0.4 + dice(j, 3.0)) } else { 0.0 };
			let p = add(c.at, c.half, 2.0 * w - 1.0);
			([p[0], p[1], p[2] + up], glow(c, j, w, colour, fire, gain))
		};
		for pair in cuts.windows(2) {
			for j in 0..LANES {
				let q = [point(&pair[0], j), point(&pair[0], j + 1), point(&pair[1], j), point(&pair[1], j + 1)];
				if q.iter().all(|p| p.1[..3].iter().all(|c| *c < 0.002)) {
					continue;
				}
				for t in [[0, 1, 2], [1, 3, 2]] {
					out.push(WorldTri {
						pos: t.map(|i| q[i].0),
						uv: [[0.5; 2]; 3],
						col: t.map(|i| q[i].1),
						id: 0,
						tex: tex.clone(),
						additive: true,
						depth: true,
						effect: false,
						fog: [255.0; 3],
						replace: false,
						zwrite: false,
						alpha: Default::default(),
					});
				}
			}
		}
	}
}

/// The light of the band at streak `j` (`w` = 0..1 across) of a cut.
fn glow(c: &Cut, j: usize, w: f32, colour: V, fire: bool, gain: f32) -> [f32; 4] {
	let soft = smooth(1.0 - (2.0 * w - 1.0).abs());
	let long = 1.0 - if fire { 0.55 } else { 0.3 } * dice(j, 1.0);
	let left = (1.0 - c.age / long).max(0.0);
	let tail = left.powf(crate::devtune::f32("swing_tail", 1.7));
	let streak = 0.7 + 0.3 * dice(j, 2.0);
	let k = gain * soft * tail * streak * c.power;
	let hue: V = if fire {
		// Yellow white behind the head, orange, deep red at the end.
		[1.0, 0.2 + 0.55 * left * left, 0.03 + 0.3 * left.powi(4)]
	} else {
		let white = 0.3 * left * left;
		colour.map(|x| x + (1.0 - x) * white)
	};
	[hue[0] * k, hue[1] * k, hue[2] * k, 1.0]
}

#[cfg(test)]
mod tests {
	use super::*;

	fn swing() -> Swing {
		let mut s = Swing::default();
		for f in 0..10u64 {
			let a = f as f32 * 0.35;
			let r = [a.cos(), a.sin(), 0.0];
			s.push(100 + f, Head { at: r.map(|x| x * 1.5), reach: r.map(|x| x * 0.4), thick: 0.15, power: 1.0 });
		}
		s
	}

	#[test]
	fn the_band_follows_the_arc_without_corners_and_ends_at_the_head() {
		let s = swing();
		for k in 0..60 {
			let h = s.head(101.0 + k as f64 * 0.1).unwrap();
			assert!((dot(h.at, h.at).sqrt() - 1.5).abs() < 0.01);
		}
		let mut out = Vec::new();
		s.tris(109.0, [0.0, -6.0, 3.0], [1.0, 0.6, 0.3], false, &mut out);
		assert!(out.len() > 200 && out.iter().all(|t| t.pos.iter().flatten().chain(t.col.iter().flatten()).all(|x| x.is_finite())));
		assert_eq!(s.head(109.0).unwrap(), s.last().unwrap().1);
	}

	#[test]
	fn a_still_tool_and_a_jump_have_no_band() {
		let mut s = Swing::default();
		let h = Head { at: [0.0; 3], reach: [0.4, 0.0, 0.0], thick: 0.1, power: 0.0 };
		(0..5).for_each(|f| s.push(f, h));
		let mut out = Vec::new();
		s.tris(4.0, [0.0, -5.0, 0.0], [1.0; 3], false, &mut out);
		assert!(out.is_empty());
		s.push(5, Head { at: [50.0, 0.0, 0.0], ..h });
		assert_eq!(s.heads.len(), 1);
	}
}
