//! Lines, filled outlines and glows of a mod's page as coloured triangles in window pixels, soft at the edges by one pixel.
use crate::ui::prim::Rgba;

#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
	Line { points: Vec<[f32; 2]>, closed: bool, width: f32, colour: Rgba },
	/// Even-odd, `top`..`bottom` over the height of all rings.
	Fill { rings: Vec<Vec<[f32; 2]>>, top: Rgba, bottom: Rgba },
	Glow { at: [f32; 2], radius: [f32; 2], colour: Rgba },
}
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
	pub at: [f32; 2],
	pub colour: [f32; 4],
}
#[derive(Debug, Default)]
pub struct Mesh {
	pub vertices: Vec<Vertex>,
	pub indices: Vec<u32>,
}

fn sub(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
	[a[0] - b[0], a[1] - b[1]]
}
fn unit(v: [f32; 2]) -> Option<[f32; 2]> {
	let l = v[0].hypot(v[1]);
	(l > 1e-4).then(|| [v[0] / l, v[1] / l])
}
fn fade(mut c: [f32; 4], k: f32) -> [f32; 4] {
	c[3] *= k;
	c
}

fn inside(r: &[[f32; 2]], p: [f32; 2]) -> bool {
	(0..r.len())
		.filter(|&k| {
			let (a, b) = (r[k], r[(k + 1) % r.len()]);
			(a[1] <= p[1]) != (b[1] <= p[1]) && p[0] < a[0] + (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1])
		})
		.count() % 2 == 1
}

/// Cuts a line into its dashes.
pub fn dashes(p: &[[f32; 2]], on: f32, off: f32) -> Vec<Vec<[f32; 2]>> {
	let (on, off) = (on.max(0.5), off.max(0.5));
	let (mut out, mut now, mut left, mut lit) = (Vec::new(), vec![p[0]], on, true);
	for w in p.windows(2) {
		let (mut a, b) = (w[0], w[1]);
		loop {
			let d = sub(b, a);
			let len = d[0].hypot(d[1]);
			if len <= left || out.len() > 2000 {
				left -= len;
				if lit {
					now.push(b);
				}
				break;
			}
			a = [a[0] + d[0] * left / len, a[1] + d[1] * left / len];
			if lit {
				now.push(a);
				out.push(std::mem::take(&mut now));
			} else {
				now = vec![a];
			}
			lit = !lit;
			left = if lit { on } else { off };
		}
	}
	if lit && now.len() > 1 {
		out.push(now);
	}
	out
}

impl Mesh {
	/// `s`, `o`: page units to window pixels.
	pub fn build(shapes: &[Shape], s: f32, o: [f32; 2]) -> Mesh {
		let mut m = Mesh::default();
		let at = |p: &[f32; 2]| [p[0] * s + o[0], p[1] * s + o[1]];
		for shape in shapes {
			match shape {
				Shape::Line { points, closed, width, colour } => {
					m.line(points.iter().map(at).collect(), *closed, width * s, colour.to_f32());
				}
				Shape::Fill { rings, top, bottom } => {
					let rings: Vec<Vec<_>> = rings.iter().map(|r| r.iter().map(at).collect()).collect();
					m.fill(&rings, top.to_f32(), bottom.to_f32());
				}
				Shape::Glow { at: p, radius, colour } => m.glow(at(p), [radius[0] * s, radius[1] * s], colour.to_f32()),
			}
		}
		m
	}
	fn vertex(&mut self, at: [f32; 2], colour: [f32; 4]) -> u32 {
		self.vertices.push(Vertex { at, colour });
		self.vertices.len() as u32 - 1
	}
	fn quad(&mut self, a: u32, b: u32, c: u32, d: u32) {
		self.indices.extend([a, b, c, a, c, d]);
	}
	/// Four rows across the line: clear, full, full, clear.
	fn row(&mut self, p: [f32; 2], n: [f32; 2], half: f32, c: [f32; 4]) -> u32 {
		let k = (half * 2.).min(1.);
		let (inner, outer) = ((half - 0.5).max(0.), half + 0.5);
		let first = self.vertex([p[0] - n[0] * outer, p[1] - n[1] * outer], fade(c, 0.));
		self.vertex([p[0] - n[0] * inner, p[1] - n[1] * inner], fade(c, k));
		self.vertex([p[0] + n[0] * inner, p[1] + n[1] * inner], fade(c, k));
		self.vertex([p[0] + n[0] * outer, p[1] + n[1] * outer], fade(c, 0.));
		first
	}
	fn line(&mut self, mut p: Vec<[f32; 2]>, closed: bool, width: f32, c: [f32; 4]) {
		p.dedup_by(|a, b| unit(sub(*a, *b)).is_none());
		if closed && p.len() > 2 && unit(sub(p[0], p[p.len() - 1])).is_none() {
			p.pop();
		}
		let n = p.len();
		if n < 2 || width <= 0. || c[3] <= 0. {
			return;
		}
		let closed = closed && n > 2;
		let half = width / 2.;
		let dir = |k: usize| unit(sub(p[(k + 1) % n], p[k])).unwrap_or([1., 0.]);
		let normal = |d: [f32; 2]| [-d[1], d[0]];
		let mut rows = Vec::with_capacity(n + 1);
		for k in 0..n {
			let before = if k > 0 { Some(dir(k - 1)) } else { closed.then(|| dir(n - 1)) };
			let after = if k + 1 < n || closed { Some(dir(k)) } else { None };
			let (a, b) = (before.or(after).unwrap(), after.or(before).unwrap());
			let (na, nb) = (normal(a), normal(b));
			let cos = a[0] * b[0] + a[1] * b[1];
			if cos < -0.3 {
				// a sharp turn: end the one side, begin the other
				rows.push((self.row(p[k], na, half, c), self.row(p[k], nb, half, c)));
				continue;
			}
			let mid = unit([na[0] + nb[0], na[1] + nb[1]]).unwrap_or(na);
			let long = 1. / (mid[0] * na[0] + mid[1] * na[1]).max(0.4);
			let r = self.row(p[k], [mid[0] * long, mid[1] * long], half, c);
			rows.push((r, r));
		}
		for k in 0..if closed { n } else { n - 1 } {
			let (a, b) = (rows[k].1, rows[(k + 1) % n].0);
			for j in 0..3 {
				self.quad(a + j, a + j + 1, b + j + 1, b + j);
			}
		}
		if !closed && half > 0.8 {
			self.cap(p[0], dir(0), half, c, -1.);
			self.cap(p[n - 1], dir(n - 2), half, c, 1.);
		}
	}
	fn cap(&mut self, p: [f32; 2], d: [f32; 2], half: f32, c: [f32; 4], side: f32) {
		let n = [-d[1], d[0]];
		let mid = self.vertex(p, c);
		let steps = (half * 1.5).clamp(4., 14.) as u32;
		let first = self.vertices.len() as u32;
		for k in 0..=steps {
			let (s, co) = (std::f32::consts::PI * k as f32 / steps as f32).sin_cos();
			let v = [n[0] * co + d[0] * s * side, n[1] * co + d[1] * s * side];
			for (r, a) in [((half - 0.5).max(0.), 1.), (half + 0.5, 0.)] {
				self.vertex([p[0] + v[0] * r, p[1] + v[1] * r], fade(c, a));
			}
		}
		for k in 0..steps {
			let a = first + 2 * k;
			self.indices.extend([mid, a, a + 2]);
			self.quad(a, a + 1, a + 3, a + 2);
		}
	}
	/// Bands between the corners' heights; inside a band every edge is straight. The rim gets a soft line of its own.
	fn fill(&mut self, rings: &[Vec<[f32; 2]>], top: [f32; 4], bottom: [f32; 4]) {
		let mut ys: Vec<f32> = rings.iter().flatten().map(|p| p[1]).collect();
		ys.sort_by(f32::total_cmp);
		ys.dedup_by(|a, b| (*a - *b).abs() < 0.02);
		let (Some(&y0), Some(&y1)) = (ys.first(), ys.last()) else { return };
		let tone = |y: f32| -> [f32; 4] {
			let t = ((y - y0) / (y1 - y0).max(0.01)).clamp(0., 1.);
			std::array::from_fn(|k| top[k] + (bottom[k] - top[k]) * t)
		};
		let edges: Vec<_> = rings.iter().flat_map(|r| (0..r.len()).map(|k| (r[k], r[(k + 1) % r.len()]))).filter(|(a, b)| a[1] != b[1]).collect();
		let x = |e: &([f32; 2], [f32; 2]), y: f32| e.0[0] + (e.1[0] - e.0[0]) * ((y - e.0[1]) / (e.1[1] - e.0[1]));
		for w in ys.windows(2) {
			let mid = (w[0] + w[1]) / 2.;
			let mut cut: Vec<_> = edges.iter().filter(|(a, b)| (a[1] < mid) != (b[1] < mid)).collect();
			cut.sort_by(|a, b| x(a, mid).total_cmp(&x(b, mid)));
			for pair in cut.chunks_exact(2) {
				let (c0, c1) = (tone(w[0]), tone(w[1]));
				let q = [(pair[0], 0, c0), (pair[1], 0, c0), (pair[1], 1, c1), (pair[0], 1, c1)].map(|(e, k, c)| self.vertex([x(e, w[k]), w[k]], c));
				self.quad(q[0], q[1], q[2], q[3]);
			}
		}
		for (k, r) in rings.iter().enumerate() {
			let around = rings.iter().enumerate().filter(|(j, o)| *j != k && inside(o, r[0])).count();
			self.rim(r, around % 2 == 1, &tone);
		}
	}
	/// A soft edge away from the filled side.
	fn rim(&mut self, r: &[[f32; 2]], hole: bool, tone: &impl Fn(f32) -> [f32; 4]) {
		let n = r.len();
		let area: f32 = (0..n).map(|k| r[k][0] * r[(k + 1) % n][1] - r[(k + 1) % n][0] * r[k][1]).sum();
		let side = if (area > 0.) != hole { 1. } else { -1. };
		for k in 0..n {
			let (a, b) = (r[k], r[(k + 1) % n]);
			let Some(d) = unit(sub(b, a)) else { continue };
			let out = [d[1] * side * 0.75, -d[0] * side * 0.75];
			let (ca, cb) = (tone(a[1]), tone(b[1]));
			let q = [
				self.vertex(a, ca),
				self.vertex(b, cb),
				self.vertex([b[0] + out[0], b[1] + out[1]], fade(cb, 0.)),
				self.vertex([a[0] + out[0], a[1] + out[1]], fade(ca, 0.)),
			];
			self.quad(q[0], q[1], q[2], q[3]);
		}
	}
	fn glow(&mut self, p: [f32; 2], r: [f32; 2], c: [f32; 4]) {
		const RINGS: [(f32, f32); 6] = [(0.15, 0.9), (0.3, 0.68), (0.48, 0.38), (0.66, 0.16), (0.84, 0.04), (1., 0.)];
		const N: u32 = 40;
		let mid = self.vertex(p, c);
		let first = self.vertices.len() as u32;
		for (f, a) in RINGS {
			for k in 0..N {
				let (s, co) = (std::f32::consts::TAU * k as f32 / N as f32).sin_cos();
				self.vertex([p[0] + r[0] * f * co, p[1] + r[1] * f * s], fade(c, a));
			}
		}
		for k in 0..N {
			let next = (k + 1) % N;
			self.indices.extend([mid, first + k, first + next]);
			for ring in 0..RINGS.len() as u32 - 1 {
				let (a, b) = (first + ring * N, first + (ring + 1) * N);
				self.quad(a + k, a + next, b + next, b + k);
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	#[test]
	fn a_hole_stays_open_and_every_index_is_there() {
		let sq = |a: f32, b: f32| vec![[a, a], [b, a], [b, b], [a, b]];
		let white = Rgba::rgb(0xffffff);
		let m = Mesh::build(&[Shape::Fill { rings: vec![sq(0., 30.), sq(10., 20.)], top: white, bottom: white }], 1., [0., 0.]);
		let hit = m.indices.chunks_exact(3).any(|t| {
			let p: Vec<_> = t.iter().map(|i| m.vertices[*i as usize].at).collect();
			let side = |a: [f32; 2], b: [f32; 2]| (b[0] - a[0]) * (15. - a[1]) - (b[1] - a[1]) * (15.2 - a[0]);
			let s = [side(p[0], p[1]), side(p[1], p[2]), side(p[2], p[0])];
			s.iter().all(|v| *v > 0.) || s.iter().all(|v| *v < 0.)
		});
		assert!(!hit);
		assert!(m.indices.iter().all(|i| (*i as usize) < m.vertices.len()));
	}
	#[test]
	fn dashes_cover_the_line() {
		let d = dashes(&[[0., 0.], [10., 0.], [10., 10.]], 6., 2.);
		assert_eq!(d.len(), 3);
		assert_eq!(d[1], vec![[8., 0.], [10., 0.], [10., 4.]]);
	}
}
