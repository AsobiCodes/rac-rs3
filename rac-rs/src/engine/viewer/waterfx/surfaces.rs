//! Where the waters of a picture lie, for what touches them (`Wakes`, `Rings`, viewer/waterspray.rs): flat waters by their box, sloping
//! ones (rivers, rapids) by their own triangles, so a swimmer, a splash and a falling drop find the surface under the very place; slime
//! like them, marked as thick (`GOO`); lava and mud as places where no water is thrown. Water of the level's own ground has no triangles here (`ground`): there the
//! pack's own splash tells the height (`tell`).

use super::*;
use std::sync::{Arc, Mutex};

type Tri = [[f32; 3]; 3];
pub(in crate::viewer) type Mesh = Arc<[Tri]>;

/// A triangle steeper than this (normal z, 60 degrees) is a fall, no surface to swim in; one within this height of the draw's flat plane
/// belongs to that plane.
const STEEP: f32 = 0.5;
const FLAT: f32 = 0.5;
/// How far over or under a water a thing may be to belong to it (m).
const REACH: f32 = 6.0;
/// Half the width of the flat water a told place stands for (m), and how far its height may be from a new one.
const TOLD: f32 = 10.0;

#[derive(Clone, Debug, Default)]
pub(in crate::viewer) struct Slope {
	bx: [f32; 6],
	mesh: Option<Mesh>,
	murk: f32,
}

/// The murk of slime: all of its own colour, and thick (slow short waves, few heavy drops, no foam).
const GOO: f32 = 2.0;

/// `RAC_TUNE=water_slime=1`: slime takes part (rings, wakes, thrown slime); 0 = the game's own pictures there.
pub(super) fn slime_on() -> bool {
	on() && crate::devtune::f32("water_slime", 1.0) > 0.5
}

/// The surface at a place: its height, its slope (dz/dx, dz/dy) and how much of its own colour the thrown water has (0 = clear, `GOO` = slime).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::viewer) struct Spot {
	pub(in crate::viewer) z: f32,
	pub(in crate::viewer) tilt: [f32; 2],
	pub(in crate::viewer) murk: f32,
}

impl Spot {
	pub(in crate::viewer) fn thick(&self) -> bool {
		self.murk > 1.5
	}
}

fn slope_of(t: &Tri) -> Option<[f32; 2]> {
	let e = |a: usize| -> [f32; 3] { std::array::from_fn(|k| t[a][k] - t[0][k]) };
	let (a, b) = (e(1), e(2));
	let n = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
	let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
	(l > 1e-9 && n[2].abs() > STEEP * l).then(|| [-n[0] / n[2], -n[1] / n[2]])
}

fn inside(t: &Tri, p: [f32; 3]) -> bool {
	let s = |a: [f32; 3], b: [f32; 3]| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
	let d = [s(t[0], t[1]), s(t[1], t[2]), s(t[2], t[0])];
	d.iter().all(|v| *v >= -1e-4) || d.iter().all(|v| *v <= 1e-4)
}

/// `RAC_TUNE water_own=1`: sloping waters by their shape, thrown water in the colour of its own water; 0 = off.
fn on() -> bool {
	crate::devtune::f32("water_own", 1.0) > 0.5
}

/// The sloping part of a water mesh, from its triangles; none if all of it lies in its flat `plane`.
fn mesh(plane: super::mirror::Plane, tris: impl Iterator<Item = Tri>) -> Option<Mesh> {
	let v: Vec<Tri> = tris.filter(|t| !plane.is_some_and(|b| t.iter().all(|p| (p[2] - b[0]).abs() <= FLAT)) && slope_of(t).is_some()).collect();
	(!v.is_empty()).then(|| v.into())
}

impl Slope {
	/// Slime at `p`, its surface within `near` of it.
	pub(super) fn thick_at(&self, p: [f32; 3], near: f32) -> bool {
		self.thick() && self.at(p).is_some_and(|s| (s.z - p[2]).abs() < near)
	}

	pub(super) fn thick(&self) -> bool {
		self.murk > 1.5
	}

	fn at(&self, p: [f32; 3]) -> Option<Spot> {
		let b = &self.bx;
		if p[0] < b[0] || p[0] > b[3] || p[1] < b[1] || p[1] > b[4] || p[2] < b[2] - REACH || p[2] > b[5] + REACH {
			return None;
		}
		let of = |t: &Tri| {
			let g = slope_of(t)?;
			Some(Spot { z: t[0][2] + g[0] * (p[0] - t[0][0]) + g[1] * (p[1] - t[0][1]), tilt: g, murk: self.murk })
		};
		let near = |s: &Spot| (p[2] - s.z).abs();
		self.mesh.iter().flat_map(|m| m.iter()).filter(|t| inside(t, p)).filter_map(of).filter(|s| near(s) < REACH).min_by(|a, b| near(a).total_cmp(&near(b)))
	}
}

impl WaterDraw {
	/// Gives the draw its sloping triangles from quads (4 points each).
	pub(in crate::viewer) fn slopes_of_quads(&mut self, pos: &[[f32; 3]]) {
		if !on() { return; }
		self.slope = mesh(self.plane, pos.chunks_exact(4).flat_map(|q| [[q[0], q[1], q[2]], [q[0], q[2], q[3]]]));
	}

	/// The same from a list of triangles.
	pub(in crate::viewer) fn slopes_of_tris(&mut self, pos: impl Iterator<Item = [f32; 3]>) {
		if !on() { return; }
		let p: Vec<[f32; 3]> = pos.collect();
		self.slope = mesh(self.plane, p.chunks_exact(3).map(|t| [t[0], t[1], t[2]]));
	}

	/// Its own colour in what is thrown out of it: opaque water all of it, the open sea and cold deep water a part.
	fn murk(&self) -> f32 {
		match self.flow {
			_ if !on() => 0.0,
			SLUDGE_SLOT => GOO,
			OPAQUE_SLOT | STILL_DEEP_SLOT => 1.0,
			COLD_SLOT => 0.5,
			_ if self.sea() => SEA_MURK,
			_ => 0.0,
		}
	}
}

const SEA_MURK: f32 = 0.35;

/// The waters of one picture.
#[derive(Clone, Debug, Default)]
pub(in crate::viewer) struct Waters {
	/// (min x, y, z, max x, y), murk.
	flat: Vec<([f32; 5], f32)>,
	slopes: Vec<Slope>,
	/// Lava, mud (and slime while it takes no part).
	other: Vec<[f32; 6]>,
	/// Some of the level's own ground is water in this picture.
	ground: bool,
}

impl Waters {
	pub(super) fn of(draws: &[WaterDraw]) -> Waters {
		let mut w = Waters::default();
		for d in draws {
			w.ground |= d.kind == "terrain water";
			let Some(b) = d.wake_box() else {
				w.other.extend(d.bounds.filter(|_| w.other.len() < 1024));
				continue;
			};
			if let Some(p) = d.plane.filter(|_| w.flat.len() < 1024) {
				w.flat.push(([p[1], p[2], p[0], p[3], p[4]], d.murk()));
			}
			if d.slope.is_some() {
				w.slopes.push(Slope { bx: d.bounds.unwrap_or(b), mesh: d.slope.clone(), murk: d.murk() });
			}
		}
		if w.ground {
			w.flat.extend(told().map(|b| (b, if on() { 1.0 } else { 0.0 })));
		}
		w
	}

	/// The one flat water of the fast renderer (min x, y, z, max x, y, z); without an end = the open sea.
	pub(super) fn add_flat(&mut self, b: [f32; 6]) {
		self.flat.push(([b[0], b[1], b[2], b[3], b[4]], if on() && b[3] - b[0] > 1.0e6 { SEA_MURK } else { 0.0 }));
	}

	pub(super) fn join(&mut self, o: Waters) {
		self.flat.extend(o.flat);
		self.slopes.extend(o.slopes);
		self.other.extend(o.other);
		self.ground |= o.ground;
	}

	pub(in crate::viewer) fn is_empty(&self) -> bool {
		self.flat.is_empty() && self.slopes.is_empty() && !self.ground
	}

	pub(in crate::viewer) fn count(&self) -> usize {
		self.flat.len() + self.slopes.len()
	}

	/// The water nearest over or under `p`; none where slime or lava is nearer.
	pub(in crate::viewer) fn at(&self, p: [f32; 3]) -> Option<Spot> {
		let near = |z: f32| (p[2] - z).abs();
		let flat = self.flat.iter().filter(|(b, _)| p[0] > b[0] && p[0] < b[3] && p[1] > b[1] && p[1] < b[4] && near(b[2]) < REACH);
		let flat = flat.map(|(b, murk)| Spot { z: b[2], tilt: [0.0; 2], murk: *murk });
		let best = flat.chain(self.slopes.iter().filter_map(|s| s.at(p))).min_by(|a, b| near(a.z).total_cmp(&near(b.z)))?;
		let slime = self.other.iter().any(|b| p[0] > b[0] && p[0] < b[3] && p[1] > b[1] && p[1] < b[4] && near(p[2].clamp(b[2], b[5])) + 0.05 < near(best.z));
		(!slime).then_some(best)
	}

	/// The flat waters that touch this box (min x, y, max x, y): what falls inside it can only land on these.
	pub(in crate::viewer) fn under(&self, b: [f32; 4]) -> Vec<[f32; 5]> {
		self.flat.iter().map(|f| f.0).filter(|f| f[0] < b[2] && f[3] > b[0] && f[1] < b[3] && f[4] > b[1]).collect()
	}

	/// `p` with the height of the sloping water there.
	pub(super) fn on_slope(&self, p: [f32; 3]) -> Option<([f32; 3], f32)> {
		self.slopes.iter().find_map(|s| s.at(p)).map(|s| (p, s.z))
	}

	pub(super) fn slopes(&self) -> &[Slope] {
		&self.slopes
	}
}

/// The water boxes as one mover sees them: a sloping water of known shape is flat water at the mover's own place, or not there at all.
pub(super) fn seen_from(boxes: &[[f32; 6]], slopes: &[Slope], p: [f32; 3]) -> Vec<[f32; 6]> {
	let known = |b: &[f32; 6]| b[2] != b[5] && slopes.iter().any(|s| s.bx == *b);
	let mut v: Vec<[f32; 6]> = boxes.iter().filter(|b| !known(b)).copied().collect();
	v.extend(slopes.iter().filter_map(|s| s.at(p)).map(|s| [p[0] - 1.0, p[1] - 1.0, s.z, p[0] + 1.0, p[1] + 1.0, s.z]));
	v
}

/// Where the pack's own splash told of water in the level's ground (min x, y, z, max x, y).
static TELLS: Mutex<Option<[f32; 5]>> = Mutex::new(None);

pub(super) fn told() -> Option<[f32; 5]> {
	TELLS.lock().ok().and_then(|t| *t)
}

pub(in crate::viewer) fn tell(p: Option<[f32; 3]>) {
	if let Ok(mut t) = TELLS.lock() {
		*t = p.map(|p| [p[0] - TOLD, p[1] - TOLD, p[2], p[0] + TOLD, p[1] + TOLD]);
	}
}

impl Waters {
	/// Whether the pack may `tell` here: ground water in the picture and no known surface at `p`.
	pub(in crate::viewer) fn asks(&self, p: [f32; 3]) -> bool {
		on() && self.ground && self.at(p).is_none()
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	/// A river that drops 1 m over 4 m: the height under the place, none beside it, none far over it; slime under it wins where it is nearer.
	#[test]
	fn a_river_has_its_height_at_every_place() {
		let q = [[0.0, 0.0, 10.0], [4.0, 0.0, 9.0], [4.0, 2.0, 9.0], [0.0, 2.0, 10.0]];
		let m = mesh(None, [[q[0], q[1], q[2]], [q[0], q[2], q[3]]].into_iter());
		let mut w = Waters { slopes: vec![Slope { bx: [0.0, 0.0, 9.0, 4.0, 2.0, 10.0], mesh: m, murk: 0.0 }], ..Default::default() };
		let s = w.at([2.0, 1.0, 9.0]).unwrap();
		assert!((s.z - 9.5).abs() < 1e-4 && (s.tilt[0] + 0.25).abs() < 1e-4);
		assert_eq!((w.at([5.0, 1.0, 9.0]), w.at([2.0, 1.0, 30.0])), (None, None));
		let here = seen_from(&[[0.0, 0.0, 9.0, 4.0, 2.0, 10.0]], &w.slopes, [2.0, 1.0, 9.0]);
		assert!(here.len() == 1 && here[0][2] == here[0][5] && (here[0][2] - 9.5).abs() < 1e-4);
		w.other.push([0.0, 0.0, 8.0, 4.0, 2.0, 8.0]);
		assert!(w.at([2.0, 1.0, 9.4]).is_some() && w.at([2.0, 1.0, 8.1]).is_none());
	}

	#[test]
	fn falls_and_the_flat_part_are_left_out() {
		let fall = [[0.0, 0.0, 10.0], [0.1, 0.0, 0.0], [0.1, 2.0, 0.0]];
		assert!(mesh(None, [fall].into_iter()).is_none());
		let flat = [[0.0, 0.0, 5.0], [1.0, 0.0, 5.0], [1.0, 1.0, 5.1]];
		assert!(mesh(Some([5.0, 0.0, 0.0, 1.0, 1.0]), [flat].into_iter()).is_none());
	}
}
