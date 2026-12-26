//! Intersect a small ground decal with its coverage channel, once at bind.
//! The skin cache and ray representation then see the same open areas.
use super::{Texture, Vertex};
use std::collections::HashMap;

const GRID: usize = 32;
// Alpha doubles on upload. Match the static foliage clip, without making
// exact integer alpha samples ambiguous at the threshold.
const CUT: f32 = 45.5;

fn sample(t: &Texture, v: Vertex) -> f32 {
	let (w, h) = (t.w as usize, t.h as usize);
	let at = |u: f32, size: usize| (u * size as f32 - 0.5).clamp(0., (size - 1) as f32);
	let (x, y) = (at(v[8], w), at(v[9], h));
	let (i, j) = (x as usize, y as usize);
	let pair = |j: usize| {
		let p = |i: usize| t.rgba[j * w + i][3] as f32;
		p(i) + (p((i + 1).min(w - 1)) - p(i)) * x.fract()
	};
	pair(j) + (pair((j + 1).min(h - 1)) - pair(j)) * y.fract() - CUT
}

fn interpolate(mut a: Vertex, b: Vertex, t: f32) -> Vertex {
	for k in [0, 1, 2, 4, 5, 6, 8, 9] {
		a[k] += (b[k] - a[k]) * t;
	}
	a
}

struct Patch<'a> {
	nodes: Vec<(Vertex, f32)>,
	table: HashMap<(usize, usize), u32>,
	output: &'a mut Vec<Vertex>,
	faces: &'a mut Vec<u32>,
}
impl Patch<'_> {
	fn on_edge(&mut self, i: usize, j: usize) -> u32 {
		let key = (i.min(j), i.max(j));
		*self.table.entry(key).or_insert_with(|| {
			let (a, t) = self.nodes[i];
			let (b, s) = self.nodes[j];
			let index = self.output.len() as u32;
			self.output
				.push(if i == j { a } else { interpolate(a, b, t / (t - s)) });
			index
		})
	}

	fn emit(&mut self, tri: [usize; 3]) {
		let mut polygon = [0; 4];
		let mut n = 0;
		for k in 0..3 {
			let (i, j) = (tri[k], tri[(k + 1) % 3]);
			let (a, b) = (self.nodes[i].1 > 0., self.nodes[j].1 > 0.);
			if a {
				polygon[n] = self.on_edge(i, i);
				n += 1;
			}
			if a != b {
				polygon[n] = self.on_edge(i, j);
				n += 1;
			}
		}
		for i in 2..n {
			self.faces.extend_from_slice(&[polygon[0], polygon[i - 1], polygon[i]]);
		}
	}
}

pub(super) fn clip([a, b, c]: [Vertex; 3], t: &Texture, output: &mut Vec<Vertex>, faces: &mut Vec<u32>) {
	let mut patch = Patch {
		nodes: Vec::with_capacity((GRID + 1) * (GRID + 2) / 2),
		table: HashMap::new(),
		output,
		faces,
	};
	for i in 0..=GRID {
		let left = interpolate(a, b, i as f32 / GRID as f32);
		let right = interpolate(c, b, i as f32 / GRID as f32);
		let n = GRID - i;
		for j in 0..=n {
			let v = interpolate(left, right, j as f32 / n.max(1) as f32);
			patch.nodes.push((v, sample(t, v)));
		}
	}
	let mut k = 0;
	for n in (1..=GRID).rev() {
		for j in k..k + n {
			patch.emit([j, j + n + 1, j + 1]);
			if j + 1 < k + n {
				patch.emit([j + 1, j + n + 1, j + n + 2]);
			}
		}
		k += n + 1;
	}
}
