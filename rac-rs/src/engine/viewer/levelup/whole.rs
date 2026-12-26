//! The closed weapon: before the first piece moves and from the lock on the uncut body is drawn, nothing of the works; it makes the small
//! moves the pieces still have in common (its place at the start, the recoil of the lock). And how far the open weapon rises so that
//! nothing hangs into the floor.
use super::clip::{Clip, Row};
use super::cut::Tri;
use super::pose::{self, Pose};

/// Metres (and, for turns, metres at one metre from the middle) a piece may stand off and still be closed.
const SHUT: f32 = 0.0008;
/// The same at the lock, where the flash hides the last way; a piece that is still further off gets some pictures to come home.
const HOME: f32 = 0.012;
const LATE: usize = 6;

/// Seconds: the old body stands until `before`, the new one from the lock on (its last pieces come home in the flash).
#[derive(Clone, Copy, Debug)]
pub struct Closed {
	pub before: f32,
	pub after: f32,
}

impl Closed {
	pub fn of(clip: &Clip) -> Self {
		let shut = |f: usize, side: usize, near: f32| {
			let p = pose::at(clip, f as f32 / clip.fps);
			let body = body(clip, &p, side);
			clip.pieces.iter().zip(&p.places).filter(|(q, _)| q.side == side).all(|(_, m)| off(m, &body) < near)
		};
		let lock = (clip.lock * clip.fps).ceil() as usize;
		let home = (lock..lock + LATE).find(|&f| shut(f, 1, HOME)).unwrap_or(lock + LATE);
		let before = (0..((clip.lock * clip.fps) as usize).min(clip.frames)).take_while(|&f| shut(f, 0, SHUT)).last();
		Self { before: before.map_or(-1., |f| f as f32 / clip.fps), after: if home == lock { clip.lock } else { home as f32 / clip.fps - 1e-4 } }
	}

	/// The body that stands alone at this time.
	pub fn side(&self, t: f32) -> Option<usize> {
		if t >= self.after { Some(1) } else if t <= self.before { Some(0) } else { None }
	}
}

/// Where the uncut body stands: the weapon's place and the move most pieces have in common.
pub fn body(clip: &Clip, p: &Pose, side: usize) -> Row {
	let mut out = p.root;
	for (k, row) in out.iter_mut().enumerate() {
		let mut d: Vec<f32> = clip.pieces.iter().zip(&p.places).filter(|(q, m)| q.side == side && **m != pose::NONE).map(|(_, m)| m[k][3] - p.root[k][3]).collect();
		d.sort_unstable_by(f32::total_cmp);
		row[3] += d.get(d.len() / 2).copied().unwrap_or(0.);
	}
	out
}

fn off(a: &Row, b: &Row) -> f32 {
	(0..3).map(|i| (0..4).map(|k| (a[i][k] - b[i][k]).abs()).sum::<f32>()).fold(0., f32::max)
}

/// The 26 directions of a cube's faces, edges and corners.
pub fn ways() -> impl Iterator<Item = [f32; 3]> {
	(0..27).filter(|&i| i != 13).map(|i| [(i % 3 - 1) as f32, (i / 3 % 3 - 1) as f32, (i / 9 - 1) as f32])
}

/// The outermost corners of a piece in 26 directions.
pub fn hull(tris: &[Tri]) -> Vec<[f32; 3]> {
	let corners = || tris.iter().flat_map(|t| t.c.iter().map(|c| c.p));
	ways().filter_map(|w| corners().max_by(|a, b| pose::dot(*a, w).total_cmp(&pose::dot(*b, w)))).collect()
}

/// Per frame: how far the weapon must rise so that its lowest piece stays above `low`; softly before and after.
pub fn rise(clip: &Clip, hulls: &[Vec<[f32; 3]>], low: f32) -> Vec<f32> {
	const SOFT: usize = 18;
	let mut need: Vec<f32> = (0..clip.frames).map(|f| {
		let p = pose::at(clip, f as f32 / clip.fps);
		let there = p.places.iter().zip(hulls).filter(|(m, _)| **m != pose::NONE);
		there.flat_map(|(m, h)| h.iter().map(|&q| low - pose::point(m, q)[2])).fold(0., f32::max)
	}).collect();
	let near = |v: &[f32], f: usize, n: usize| v[f.saturating_sub(n)..(f + n + 1).min(v.len())].to_vec();
	need = (0..need.len()).map(|f| near(&need, f, SOFT).into_iter().fold(0., f32::max)).collect();
	for _ in 0..2 {
		need = (0..need.len()).map(|f| near(&need, f, SOFT / 2)).map(|v| v.iter().sum::<f32>() / v.len() as f32).collect();
	}
	need
}
