//! [PC] The level seen from above for the rain (rainfx.rs): per cell the highest ground or piece over it. A drop below that is under a
//! roof, a bridge or in the ground and is not drawn. Made once a level, on a thread of its own, from the scene's packed triangles
//! (`lavafx::cover::Solid`), when it first rains there.
//!
//! A small face raises every cell of its box to its highest corner; a bigger one each cell whose centre lies on it (half a cell of
//! margin) to its plane's height there plus half a cell of slope; a wall the cells along its longest edge.
//! What lies over the height the game's drops fall from (`ceil`) is no roof: a bridge high over the street, under which the game rains.
type V3 = [f32; 3];

/// Cell side (m) of a level up to `MAX_DIM` cells wide; a wider one gets coarser cells.
const CELL: f32 = 1.0;
const MAX_DIM: u32 = 1024;
/// "Nothing over this cell".
pub const NONE: f32 = -1.0e9;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Roof {
	/// World x / y of the low corner of cell (0, 0).
	pub origin: [f32; 2],
	pub cell: f32,
	pub w: u32,
	pub h: u32,
	/// The height the drops fall from.
	pub ceil: f32,
	/// Rows of `w` along y: the top z or `NONE`.
	pub top: Vec<f32>,
}

impl Roof {
	/// The top over world (x, y); None outside the map or over an empty cell.
	pub fn at(&self, x: f32, y: f32) -> Option<f32> {
		let (cx, cy) = (((x - self.origin[0]) / self.cell).floor(), ((y - self.origin[1]) / self.cell).floor());
		if cx < 0.0 || cy < 0.0 || cx >= self.w as f32 || cy >= self.h as f32 {
			return None;
		}
		Some(self.top[cy as usize * self.w as usize + cx as usize]).filter(|&t| t > NONE)
	}

	fn raise(&mut self, cx: i64, cy: i64, z: f32) {
		if cx >= 0 && cy >= 0 && (cx as u32) < self.w && (cy as u32) < self.h {
			let t = &mut self.top[cy as usize * self.w as usize + cx as usize];
			*t = t.max(z.min(self.ceil));
		}
	}

	fn cell_of(&self, v: f32, k: usize) -> i64 {
		((v - self.origin[k]) / self.cell).floor() as i64
	}

	fn add(&mut self, p: &[V3; 3]) {
		let c = self.cell;
		let r = |k: usize| (p[0][k].min(p[1][k]).min(p[2][k]), p[0][k].max(p[1][k]).max(p[2][k]));
		let (x, y, z) = (r(0), r(1), r(2));
		let (x0, x1, y0, y1) = (self.cell_of(x.0, 0), self.cell_of(x.1, 0), self.cell_of(y.0, 1), self.cell_of(y.1, 1));
		if z.0 > self.ceil || x1 < 0 || y1 < 0 || x0 >= self.w as i64 || y0 >= self.h as i64 {
			return;
		}
		if x1 - x0 <= 1 && y1 - y0 <= 1 {
			(y0..=y1).for_each(|cy| (x0..=x1).for_each(|cx| self.raise(cx, cy, z.1)));
			return;
		}
		let (e1, e2): (V3, V3) = (std::array::from_fn(|k| p[1][k] - p[0][k]), std::array::from_fn(|k| p[2][k] - p[0][k]));
		let det = e1[0] * e2[1] - e1[1] * e2[0];
		let span = (x.1 - x.0).max(y.1 - y.0);
		if det.abs() < 0.02 * span * span {
			return self.wall(p, z.1);
		}
		let (gx, gy) = ((e1[2] * e2[1] - e2[2] * e1[1]) / det, (e2[2] * e1[0] - e1[2] * e2[0]) / det);
		let lift = (gx.abs() + gy.abs()) * c * 0.5;
		// The margin of each share of the plane: half a cell over the length of the edge across from it.
		let m = [flat(p[2], p[0]), flat(p[0], p[1]), flat(p[1], p[2])].map(|l| c * 0.5 / l.max(1e-3));
		for cy in y0.max(0)..=y1.min(self.h as i64 - 1) {
			for cx in x0.max(0)..=x1.min(self.w as i64 - 1) {
				let (dx, dy) = (self.origin[0] + (cx as f32 + 0.5) * c - p[0][0], self.origin[1] + (cy as f32 + 0.5) * c - p[0][1]);
				let (u, v) = ((dx * e2[1] - dy * e2[0]) / det, (e1[0] * dy - e1[1] * dx) / det);
				if u >= -m[0] && v >= -m[1] && u + v <= 1.0 + m[2] {
					let at = p[0][2] + u.clamp(0.0, 1.0) * e1[2] + v.clamp(0.0, 1.0) * e2[2];
					if at <= self.ceil {
						self.raise(cx, cy, (at + lift).min(z.1));
					}
				}
			}
		}
	}

	fn wall(&mut self, p: &[V3; 3], top: f32) {
		let long = [(p[0], p[1]), (p[1], p[2]), (p[2], p[0])].into_iter().max_by(|a, b| flat(a.0, a.1).total_cmp(&flat(b.0, b.1)));
		let Some((a, b)) = long else { return };
		let steps = ((flat(a, b) / (self.cell * 0.5)).ceil().max(1.0) as i64).min(8192);
		for s in 0..=steps {
			let t = s as f32 / steps as f32;
			let (cx, cy) = (self.cell_of(a[0] + (b[0] - a[0]) * t, 0), self.cell_of(a[1] + (b[1] - a[1]) * t, 1));
			self.raise(cx, cy, top);
		}
	}
}

fn flat(a: V3, b: V3) -> f32 {
	((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt()
}

/// The place the map covers, per axis: 0.1 % .. 99.9 % of a sample of the corners, widened by half of it + 30 m. A stray far piece makes
/// the cells no coarser.
fn window(solid: &[[V3; 3]]) -> [(f32, f32); 2] {
	std::array::from_fn(|k| {
		let mut v: Vec<f32> = solid.iter().step_by((solid.len() / 65536).max(1)).map(|t| t[0][k]).filter(|x| x.is_finite() && x.abs() < 1.0e5).collect();
		if v.len() < 1000 {
			return (f32::MIN, f32::MAX);
		}
		v.sort_unstable_by(f32::total_cmp);
		let (lo, hi) = (v[v.len() / 1000], v[v.len() - 1 - v.len() / 1000]);
		let pad = (hi - lo) * 0.5 + 30.0;
		(lo - pad, hi + pad)
	})
}

/// The map of these triangles for drops that fall from `ceil`; None without any.
pub fn build(solid: &[[V3; 3]], ceil: f32) -> Option<Roof> {
	let (win, mut lo, mut hi) = (window(solid), [f32::MAX; 2], [f32::MIN; 2]);
	for p in solid.iter().flatten().filter(|p| p.iter().all(|x| x.is_finite()) && (0..2).all(|k| p[k] >= win[k].0 && p[k] <= win[k].1)) {
		(0..2).for_each(|k| (lo[k], hi[k]) = (lo[k].min(p[k]), hi[k].max(p[k])));
	}
	if lo[0] > hi[0] {
		return None;
	}
	let cell = CELL.max(((hi[0] - lo[0]).max(hi[1] - lo[1]) + 2.0) / MAX_DIM as f32);
	let side = |k: usize| (((hi[k] - lo[k]) / cell).floor() as u32 + 2).min(MAX_DIM);
	let (w, h) = (side(0), side(1));
	let mut r = Roof { origin: lo.map(|v| v - cell * 0.5), cell, w, h, ceil, top: vec![NONE; (w * h) as usize] };
	solid.iter().filter(|t| t.iter().flatten().all(|x| x.is_finite() && x.abs() < 1.0e5)).for_each(|t| r.add(t));
	Some(r)
}

#[cfg(test)]
mod tests {
	use super::*;

	/// A 30 m floor with a 4 x 4 m roof 3 m over it, a slope of 10 m and a wall of 6 m.
	#[test]
	fn the_map_follows_floor_roof_slope_and_wall() {
		let quad = |x0: f32, y0: f32, x1: f32, y1: f32, z: f32| [[[x0, y0, z], [x1, y0, z], [x1, y1, z]], [[x0, y0, z], [x1, y1, z], [x0, y1, z]]];
		let mut t = Vec::new();
		t.extend(quad(0.0, 0.0, 30.0, 30.0, 0.0));
		t.extend(quad(10.0, 10.0, 14.0, 14.0, 3.0));
		t.push([[40.0, 0.0, 0.0], [60.0, 0.0, 10.0], [60.0, 20.0, 10.0]]);
		t.push([[0.0, 40.0, 0.0], [20.0, 40.0, 0.0], [20.0, 40.0, 6.0]]);
		let r = build(&t, 100.0).expect("map");
		assert!(r.at(5.0, 5.0).unwrap().abs() < 1e-3);
		assert!((r.at(12.0, 12.0).unwrap() - 3.0).abs() < 1e-3);
		assert!((4.0..6.5).contains(&r.at(50.0, 2.0).unwrap()));
		assert!(r.at(10.0, 40.0).unwrap() > 5.0 && r.at(10.0, 43.5).is_none() && r.at(-50.0, 0.0).is_none());
		assert!(build(&[], 100.0).is_none());
		// Rain from 2 m falls under that roof: the floor is the top there.
		assert!(build(&t, 2.0).expect("map").at(12.0, 12.0).unwrap().abs() < 1e-3);
	}
}
