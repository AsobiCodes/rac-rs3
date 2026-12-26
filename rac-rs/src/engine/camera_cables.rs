//! Camera-only visibility for slender suspension wires. A wire consists of
//! closed cross sections joined by long edges. A narrow triangle alone is
//! insufficient since a solid wall can contain slivers or cracks as well.
use rac_formats::physics::{Hit, V3, World, add, cross, dot, normalize, scale, sub};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

type Point = [u32; 3];
type Face = [Point; 3];
type Edge = [Point; 2];

struct Panel {
	edges: [Edge; 2],
	copies: Vec<usize>,
}

fn segment(p: [V3; 3]) -> Option<[Edge; 2]> {
	let d = [0, 1, 2].map(|i| sub(p[(i + 1) % 3], p[i]));
	let s = d.map(|v| dot(v, v));
	let k = if s[0] <= s[1] && s[0] <= s[2] {
		0
	} else if s[1] <= s[2] {
		1
	} else {
		2
	};
	if !(0.025 * 0.025..=0.306 * 0.306).contains(&s[k]) {
		return None;
	}
	let wide = s[(k + 1) % 3].min(s[(k + 2) % 3]);
	let axis = d[(k + 2) % 3];
	if wide <= (3.8 * 3.8_f32).max(256. * s[k]) || axis[2] * axis[2] > 0.79 * 0.79 * wide {
		return None;
	}
	let keys = p.map(|x| x.map(f32::to_bits));
	Some([0, 1].map(|i| {
		let mut e = [keys[(i + k) % 3], keys[(k + 2) % 3]];
		e.sort_unstable();
		e
	}))
}

fn ring(points: &[V3], axis: V3) -> bool {
	if points.len() < 3 {
		return false;
	}
	let centre = scale(points.iter().copied().fold([0.; 3], add), 1. / points.len() as f32);
	let mut r2 = 0.;
	let mut side = [0.; 3];
	for &p in points {
		let v = sub(p, centre);
		let q = dot(v, v);
		if !(0.035 * 0.035..=0.24 * 0.24).contains(&q) {
			return false;
		}
		if q > r2 {
			r2 = q;
			side = v;
		}
	}
	// A strip folded back on itself also has pairs of long edges. Require
	// appreciable width across the second direction in the section plane.
	let across = cross(axis, side);
	points.iter().any(|&p| dot(across, sub(p, centre)).abs() > 0.34 * r2)
}

fn tube(edges: &HashSet<Edge>, count: usize) -> bool {
	if !(6..=24).contains(&count) || edges.len() != count || count % 2 != 0 {
		return false;
	}
	let Some([from, to]) = edges.iter().min().copied() else {
		return false;
	};
	let a = from.map(f32::from_bits);
	let d = sub(to.map(f32::from_bits), a);
	let half = dot(d, d) * 0.5;
	let mut ends = [HashSet::new(), HashSet::new()];
	for e in edges {
		let side = e.map(|key| usize::from(dot(sub(key.map(f32::from_bits), a), d) > half));
		if side[0] == side[1] {
			return false;
		}
		for (k, &id) in e.iter().enumerate() {
			ends[side[k]].insert(id);
		}
	}
	ends.iter().all(|cap| {
		if cap.len() * 2 != count {
			return false;
		}
		let mut pts: Vec<_> = cap.iter().copied().collect();
		pts.sort_unstable();
		let xyz: Vec<_> = pts.into_iter().map(|p| p.map(f32::from_bits)).collect();
		ring(&xyz, normalize(d))
	})
}

pub struct CameraTerrain {
	pub world: Arc<World>,
	skip: Vec<u64>,
}

impl CameraTerrain {
	pub fn new(world: Arc<World>) -> Self {
		let mut panels: Vec<Panel> = Vec::new();
		let mut distinct: HashMap<Face, usize> = HashMap::new();
		let mut links: HashMap<Edge, Vec<usize>> = HashMap::new();
		// Adjacent collision cells can store the same triangle with a
		// different first vertex. Classify once, then mark every copy.
		for (i, t) in world.tris.iter().enumerate() {
			let Some(edges) = segment(t.v) else {
				continue;
			};
			let mut key = t.v.map(|x| x.map(f32::to_bits));
			key.sort_unstable();
			if let Some(&j) = distinct.get(&key) {
				panels[j].copies.push(i);
				continue;
			}
			let j = panels.len();
			distinct.insert(key, j);
			for e in edges {
				links.entry(e).or_default().push(j);
			}
			panels.push(Panel { edges, copies: vec![i] });
		}
		let mut seen = vec![false; panels.len()];
		let mut skip = vec![0_u64; world.tris.len().div_ceil(64)];
		for i in 0..panels.len() {
			if seen[i] {
				continue;
			}
			let mut todo = vec![i];
			let mut here = Vec::new();
			let mut edges = HashSet::new();
			let mut closed = true;
			while let Some(j) = todo.pop() {
				if seen[j] {
					continue;
				}
				seen[j] = true;
				here.push(j);
				for e in panels[j].edges {
					if !edges.insert(e) {
						continue;
					}
					let neighbours = &links[&e];
					closed &= neighbours.len() == 2;
					todo.extend(neighbours.iter().copied());
				}
			}
			if !closed || !tube(&edges, here.len()) {
				continue;
			}
			for j in here {
				for &idx in &panels[j].copies {
					skip[idx / 64] |= 1_u64 << (idx % 64);
				}
			}
		}
		Self { world, skip }
	}
	pub fn line(&self, a: V3, b: V3, mask: u32) -> Option<Hit> {
		self.world
			.line_filtered(a, b, mask, |idx| self.skip[idx / 64] & (1_u64 << (idx % 64)) == 0)
	}
}
