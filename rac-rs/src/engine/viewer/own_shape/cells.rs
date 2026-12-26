//! Where single pieces of a map are the disc's own (boxes in the list, not the whole map): the surface of our left out bodies as cells, so that
//! exactly their faces leave the ray tracing room and only what was fixed to them goes with them.
use super::{V3, dot, sub};
use std::collections::HashSet;
const SIDE: f32 = 0.25;
/// Around a piece as large as a ship: nothing else stands near it, and fine cells took 45 s for 290 m of it.
const WIDE: f32 = 1.;
type Cell = [i32; 3];
fn cell(p: V3, side: f32) -> Cell { p.map(|v| (v / side).floor() as i32) }

#[derive(Clone)]
pub struct Cells { side: f32, out: HashSet<Cell>, wide: HashSet<Cell>, stay: HashSet<Cell> }
impl Default for Cells { fn default() -> Self { Self::of(false) } }
fn mark(t: &[V3; 3], side: f32, into: &mut HashSet<Cell>) {
	let long = (0..3).map(|i| { let e = sub(t[(i + 1) % 3], t[i]); dot(e, e) }).fold(0f32, f32::max).sqrt();
	if !long.is_finite() { return; }
	let n = ((long / (0.7 * side)).ceil() as usize).clamp(1, 240);
	for i in 0..=n { for j in 0..=n - i {
		let (u, v) = (i as f32 / n as f32, j as f32 / n as f32);
		into.insert(cell(std::array::from_fn(|k| t[0][k] + (t[1][k] - t[0][k]) * u + (t[2][k] - t[0][k]) * v), side));
	} }
}
impl Cells {
	pub fn of(vast: bool) -> Self { Self { side: if vast { WIDE } else { SIDE }, out: HashSet::new(), wide: HashSet::new(), stay: HashSet::new() } }
	/// A face of a body that goes out.
	pub fn leaves(&mut self, t: &[V3; 3]) { mark(t, self.side, &mut self.out); }
	/// A face of something that stays beside it.
	pub fn stays(&mut self, t: &[V3; 3]) { mark(t, self.side, &mut self.stay); }
	/// All bodies are in: one cell of air round those that go, the room's faces are coarser than the bodies'.
	pub fn close(&mut self) {
		self.wide = self.out.iter().flat_map(|c| (-1..=1).flat_map(move |x| (-1..=1).flat_map(move |y| (-1..=1).map(move |z| [c[0] + x, c[1] + y, c[2] + z])))).collect();
	}
	/// Is this place on the surface of a body that goes, and on no other?
	pub fn on(&self, p: V3) -> bool {
		let c = cell(p, self.side);
		let near = |set: &HashSet<Cell>, r: i32| (-r..=r).any(|x| (-r..=r).any(|y| (-r..=r).any(|z| set.contains(&[c[0] + x, c[1] + y, c[2] + z]))));
		near(&self.out, 0) || near(&self.out, 1) && !near(&self.stay, 0) || near(&self.out, 2) && !near(&self.stay, 1)
	}
	/// Does this face of the old ray tracing room belong to a body that goes?
	pub fn holds(&self, t: &[V3; 3]) -> bool {
		let mid: V3 = std::array::from_fn(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.);
		let all = [t[0], t[1], t[2], mid].map(|p| cell(p, self.side));
		all.iter().all(|c| self.wide.contains(c)) && (all.iter().all(|c| self.out.contains(c)) || !all.iter().all(|c| self.stay.contains(c)))
	}
	/// Edge length, the cells of the bodies that go and of those that stay, for the file (shelf.rs).
	pub fn sets(&self) -> (f32, Vec<[i32; 3]>, Vec<[i32; 3]>) { (self.side, self.out.iter().copied().collect(), self.stay.iter().copied().collect()) }
	pub fn from_sets(side: f32, out: Vec<[i32; 3]>, stay: Vec<[i32; 3]>) -> Self {
		let mut c = Self { side, out: out.into_iter().collect(), wide: HashSet::new(), stay: stay.into_iter().collect() };
		c.close();
		c
	}
	pub fn len(&self) -> usize { self.out.len() }
}
