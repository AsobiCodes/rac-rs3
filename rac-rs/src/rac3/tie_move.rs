//! Runtime scenery transforms, adapted from R&C2 tie_move. R&C3 already
//! locates the table in tie_hide. Its third pointer holds one 4x4 matrix
//! per record, including scenery placed off the map until the game moves it.

use rac_engine::viewer::Gpu;
use std::sync::Arc;

/// One tie matrix in RAM.
const STRIDE: usize = 0x40;
/// One tie record in RAM [C: (records end - records) / 0x20 == count on every helper level, b60 T our own tool].
const REC_SIZE: usize = 0x20;
/// More ties than any level has: a count past it is not a tie table.
const MAX_TIES: usize = 0x4000;
/// [b60 T] A moved tie whose position jumps more than this (game units = m, smooth.rs `SNAP_DIST`) or one of whose axes turns past
/// `SNAP_COS` between two fields is a teleport: drawn at the newest field's matrix instead of sliding.
const SNAP_DIST: f32 = 4.0;
const SNAP_COS: f32 = 0.7;

/// A tie matrix without its w lanes, as f32 bits: x axis, y axis, z axis, position (xyz each). Same layout as the file's
/// column-major placement (`rac_formats::ties::placement`).
pub type Mat = [u32; 12];

fn rd32(ram: &[u8], a: usize) -> Option<u32> {
	ram.get(a..a + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()))
}

/// The 12 matrix words of one 0x40-byte RAM matrix (lanes 0..2 of each of the four rows).
fn mat_of(c: &[u8]) -> Mat {
	std::array::from_fn(|k| {
		let a = (k / 3) * 16 + (k % 3) * 4;
		u32::from_le_bytes(c[a..a + 4].try_into().unwrap())
	})
}

/// The 12 words of a file placement (column-major 4x4, `rac_formats::ties::placement`).
fn mat_of_file(m: &[f32; 16]) -> Mat {
	std::array::from_fn(|k| m[(k / 3) * 4 + k % 3].to_bits())
}

/// The tie matrix array of the tie globals at R (R records, R+4 records end, R+8 matrices, R+0xc count), None unless they hold
/// together [C: (end - records) / 0x20 == count and the matrices in [end, end + 0x40) on every helper level, b60 T our own tool].
fn table_of(ram: &[u8], r: usize) -> Option<&[u8]> {
	let g = |o: usize| rd32(ram, r + o).map(|v| (v & 0x01ff_ffff) as usize);
	let (rec, end, p, n) = (g(0)?, g(4)?, g(8)?, rd32(ram, r + 0xc)? as usize);
	(n > 0 && n <= MAX_TIES && end >= rec && end - rec == n * REC_SIZE && p >= end && p < end + STRIDE).then_some(())?;
	ram.get(p..p + n * STRIDE)
}

/// Game-thread side: the tie matrix table each field, the same `Arc` while nothing in it changed.
#[derive(Default)]
pub struct Reader {
	last: Option<Arc<Vec<Mat>>>,
	level: i32,
	/// [b77 H] The level whose garbage table was already logged (once per level).
	warned: Option<i32>,
}

/// [b77 H] One matrix of a real tie table: all words finite, each axis 1e-3..1e3 long, |position| <= 1e5. The game's WAD loader
/// overwrites the tie block with compressed data after a death (our notes); 1931 of 1935 such words fail this.
fn sane(m: &Mat) -> bool {
	let f: [f32; 12] = m.map(f32::from_bits);
	f.iter().all(|v| v.is_finite())
		&& (0..3).all(|k| {
			let l = (f[k * 3] * f[k * 3] + f[k * 3 + 1] * f[k * 3 + 1] + f[k * 3 + 2] * f[k * 3 + 2]).sqrt();
			(1e-3..=1e3).contains(&l)
		})
		&& f[9..12].iter().all(|v| v.abs() <= 1e5)
}

impl Reader {
	pub fn read(&mut self, ram: &[u8], level: i32, globals: Option<usize>) -> Option<Arc<Vec<Mat>>> {
		if level != self.level {
			self.level = level;
			self.last = None;
		}
		let table = globals.and_then(|r| table_of(ram, r));
		let Some(table) = table else {
			self.last = None;
			return None;
		};
		if let Some(l) = self.last.as_ref().filter(|l| same(l, table)) {
			return Some(l.clone());
		}
		let v: Vec<Mat> = table.chunks_exact(STRIDE).map(mat_of).collect();
		// [b77 H] Any changed matrix that is not a matrix: the block holds other data this field, keep the last table.
		let last = self.last.as_ref().filter(|l| l.len() == v.len());
		let bad = v.iter().enumerate().any(|(i, m)| last.map_or(true, |l| l[i] != *m) && !sane(m));
		if bad {
			if self.warned != Some(level) {
				self.warned = Some(level);
				eprintln!("rac3: tie_move: the tie table holds no matrices this field (level {level}): kept the last one");
			}
			return self.last.clone();
		}
		let v = Arc::new(v);
		self.last = Some(v.clone());
		Some(v)
	}
}

/// `table` (0x40 bytes per tie) holds exactly the matrices of `l`.
fn same(l: &[Mat], table: &[u8]) -> bool {
	l.len() * STRIDE == table.len() && l.iter().zip(table.chunks_exact(STRIDE)).all(|(m, c)| *m == mat_of(c))
}

/// The affine that takes a tie from file placement `f` to placement `c` (both `Mat`; column-major 3x4 in f64, the engine's
/// `Affine`): `c * inverse(f)`. None when `f`'s axes are singular.
pub fn delta(f: &Mat, c: &Mat) -> Option<[f64; 12]> {
	let g = |m: &Mat, k: usize| f32::from_bits(m[k]) as f64;
	// Column-major linear part: l[col][row].
	let lf: [[f64; 3]; 3] = std::array::from_fn(|col| std::array::from_fn(|row| g(f, col * 3 + row)));
	let lc: [[f64; 3]; 3] = std::array::from_fn(|col| std::array::from_fn(|row| g(c, col * 3 + row)));
	let (tf, tc) = ([g(f, 9), g(f, 10), g(f, 11)], [g(c, 9), g(c, 10), g(c, 11)]);
	// a(row, col) of the file matrix.
	let a = |r: usize, k: usize| lf[k][r];
	let det = a(0, 0) * (a(1, 1) * a(2, 2) - a(1, 2) * a(2, 1)) - a(0, 1) * (a(1, 0) * a(2, 2) - a(1, 2) * a(2, 0)) + a(0, 2) * (a(1, 0) * a(2, 1) - a(1, 1) * a(2, 0));
	if !det.is_finite() || det.abs() < 1e-12 {
		return None;
	}
	// inv(row, col) by cofactors.
	let inv = |r: usize, k: usize| {
		let (r1, r2, k1, k2) = ((k + 1) % 3, (k + 2) % 3, (r + 1) % 3, (r + 2) % 3);
		(a(r1, k1) * a(r2, k2) - a(r1, k2) * a(r2, k1)) / det
	};
	// x = c.L * inv(f.L); x(row, col) = sum_j c(row, j) * inv(j, col).
	let x = |r: usize, k: usize| (0..3).map(|j| lc[j][r] * inv(j, k)).sum::<f64>();
	let mut out = [0f64; 12];
	for k in 0..3 {
		for r in 0..3 {
			out[k * 3 + r] = x(r, k);
		}
	}
	for r in 0..3 {
		out[9 + r] = tc[r] - (0..3).map(|k| x(r, k) * tf[k]).sum::<f64>();
	}
	out.iter().all(|v| v.is_finite()).then_some(out)
}

/// Render-thread side, one per loaded level: each tie record's engine index and file matrix, and the matrix the engine has.
#[derive(Default)]
pub struct TieMove {
	/// Per tie record: (engine tie index, file matrix); None for a record the engine has no tie for.
	file: Vec<Option<(usize, Mat)>>,
	/// Per tie record: the matrix the engine's tie is at.
	given: Vec<Mat>,
	/// The table last applied (`Reader` hands the same `Arc` while it is unchanged).
	seen: Option<Arc<Vec<Mat>>>,
	/// The first table was compared (one log line per level).
	logged: bool,
	/// Records whose standing surface the engine has.
	stood: std::collections::HashSet<usize>,
}

impl TieMove {
	/// `placements`: the level file's tie records (`gameplay::tie_placements`); `placed`: per record whether the engine has a tie
	/// for it (`rc2::ties::lit_placements` Some; the engine index counts only those).
	pub fn new(placements: &[(u32, [f32; 16])], placed: &[bool]) -> TieMove {
		let mut at = 0;
		let file: Vec<Option<(usize, Mat)>> = placements
			.iter()
			.zip(placed)
			.map(|((_, m), &p)| {
				p.then(|| {
					at += 1;
					(at - 1, mat_of_file(m))
				})
			})
			.collect();
		let given = file.iter().map(|f| f.map_or([0; 12], |x| x.1)).collect();
		TieMove { file: if placements.len() == placed.len() { file } else { Vec::new() }, given, seen: None, logged: false, stood: Default::default() }
	}

	/// The ties whose RAM matrix changed since the last table: (tie record, engine index, affine from the file place or None = back
	/// at it). Empty when `mats` is the table already applied or not this level's (its length differs).
	pub fn changes(&mut self, mats: &Arc<Vec<Mat>>) -> Vec<(usize, usize, Option<[f64; 12]>)> {
		if self.seen.as_ref().is_some_and(|s| Arc::ptr_eq(s, mats)) {
			return Vec::new();
		}
		self.seen = Some(mats.clone());
		if mats.len() != self.file.len() {
			if !self.logged {
				self.logged = true;
				eprintln!("rac3: tie_move: RAM tie table has {} ties, the level file {}: ties stay at their file places", mats.len(), self.file.len());
			}
			return Vec::new();
		}
		let mut out = Vec::new();
		for (rec, ((f, g), cur)) in self.file.iter().zip(&mut self.given).zip(mats.iter()).enumerate() {
			let Some((at, fm)) = f else { continue };
			if g == cur {
				continue;
			}
			*g = *cur;
			if cur == fm {
				out.push((rec, *at, None));
			} else if let Some(x) = delta(fm, cur) {
				out.push((rec, *at, Some(x)));
			}
		}
		if !self.logged {
			self.logged = true;
			let differ = self.file.iter().zip(mats.iter()).filter(|(f, c)| f.is_some_and(|(_, m)| m != **c)).count();
			eprintln!("rac3: tie_move: {} ties, {differ} differ from the file placements at the first field", self.file.len());
		}
		out
	}

	/// Hands this field's moved ties to the engine (`Gpu::move_tie`). [b60 T R10] A change the engine did not take (no scene yet,
	/// the tie out of range) is not marked as given, so the next table hands it again.
	pub fn apply(&mut self, g: &mut Gpu, mats: Option<&Arc<Vec<Mat>>>) {
		let Some(m) = mats else { return };
		for (rec, at, xf) in self.changes(m) {
			if !g.move_tie(at, xf.as_ref()) {
				self.refused(rec);
			}
		}
	}

	/// After `apply`: hands the standing surfaces of the ties, once each, also at their file place.
	pub fn stand(&mut self, g: &mut Gpu, floors: &crate::tie_stand::Floors) {
		for (&rec, s) in floors.iter().filter(|_| !self.file.is_empty()) {
			let Some(Some((at, fm))) = self.file.get(rec) else { continue };
			if self.stood.contains(&rec) || self.given.get(rec).is_none_or(|m| m[0] == u32::MAX) {
				continue;
			}
			let Some(back) = delta(&s.mat, fm) else { continue };
			if g.stand_tie(*at, s.body, s.at_file(&back)) {
				self.stood.insert(rec);
			}
		}
	}

	/// [b60 T R10] Tie record `rec`'s change was not taken: its given matrix becomes one no table holds (all bits set = NaN axes).
	fn refused(&mut self, rec: usize) {
		if let Some(g) = self.given.get_mut(rec) {
			*g = [u32::MAX; 12];
		}
		// The same table again must be compared again.
		self.seen = None;
	}
}

/// [b60 T R1] The tie matrices between field `a` and field `b` at `t` (frame smoothing, smooth.rs `blend`): each tie whose matrix
/// differs between the two fields stands at the per-word lerp of its two matrices (one field's turn is small: the axis shrink
/// cos(turn / 2) is negligible), unless it jumped (`SNAP_DIST` / `SNAP_COS`: drawn at `b`). `b`'s own `Arc` when no tie differs,
/// so a level where nothing moves costs one compare per redraw and `TieMove::changes` sees the same table.
pub fn blend(a: &Option<Arc<Vec<Mat>>>, b: &Option<Arc<Vec<Mat>>>, t: f32) -> Option<Arc<Vec<Mat>>> {
	let (Some(av), Some(bv)) = (a, b) else { return b.clone() };
	if !(t < 1.0) || av.len() != bv.len() || Arc::ptr_eq(av, bv) {
		return b.clone();
	}
	let t = t.max(0.0);
	let mut out: Option<Vec<Mat>> = None;
	for (i, (ma, mb)) in av.iter().zip(bv.iter()).enumerate() {
		if ma == mb {
			continue;
		}
		if let Some(m) = lerp(ma, mb, t) {
			out.get_or_insert_with(|| (**bv).clone())[i] = m;
		}
	}
	out.map_or_else(|| b.clone(), |v| Some(Arc::new(v)))
}

/// `a` -> `b` at `t` word by word, None when the tie jumped (position past `SNAP_DIST`, an axis turned past `SNAP_COS`, or a
/// degenerate axis).
fn lerp(a: &Mat, b: &Mat, t: f32) -> Option<Mat> {
	let f = |m: &Mat, k: usize| f32::from_bits(m[k]);
	let d2: f32 = (9..12).map(|k| (f(b, k) - f(a, k)).powi(2)).sum();
	if !(d2 <= SNAP_DIST * SNAP_DIST) {
		return None;
	}
	let dot = |p: &Mat, q: &Mat, c: usize| (0..3).map(|r| f(p, c * 3 + r) * f(q, c * 3 + r)).sum::<f32>();
	for c in 0..3 {
		let cos = dot(a, b, c) / (dot(a, a, c) * dot(b, b, c)).sqrt();
		if !(cos >= SNAP_COS) {
			return None;
		}
	}
	Some(std::array::from_fn(|k| (f(a, k) + (f(b, k) - f(a, k)) * t).to_bits()))
}

#[derive(Default)]
pub struct History {
	level: i32,
	frames: std::collections::VecDeque<(u64, Arc<Vec<Mat>>)>,
}

impl History {
	pub fn push(&mut self, field: u64, level: i32, table: Option<Arc<Vec<Mat>>>) {
		if level != self.level || self.frames.back().is_some_and(|x| x.0 >= field) {
			self.frames.clear();
			self.level = level;
		}
		if let Some(m) = table {
			self.frames.push_back((field, m));
			if self.frames.len() > 16 { self.frames.pop_front(); }
		}
	}

	pub fn at(&self, field: u64, t: Option<f32>) -> Option<Arc<Vec<Mat>>> {
		let mut frames = self.frames.iter().rev().filter(|x| x.0 <= field);
		let (n, current) = frames.next().or_else(|| self.frames.front())?;
		if let (Some(t), Some((p, prev))) = (t, frames.next()) {
			if *p + 1 == *n && *n == field {
				return blend(&Some(prev.clone()), &Some(current.clone()), t);
			}
		}
		Some(current.clone())
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn file_mat(axes: [[f32; 3]; 3], pos: [f32; 3]) -> [f32; 16] {
		let mut m = [0f32; 16];
		for k in 0..3 {
			m[k * 4..k * 4 + 3].copy_from_slice(&axes[k]);
		}
		m[12..15].copy_from_slice(&pos);
		m[15] = 1.0;
		m
	}

	fn apply(x: &[f64; 12], p: [f64; 3]) -> [f64; 3] {
		std::array::from_fn(|r| x[r] * p[0] + x[3 + r] * p[1] + x[6 + r] * p[2] + x[9 + r])
	}

	#[test]
	#[ignore]
	fn live_placements() {
		let ram = std::fs::read(std::env::var("RC3_RAM").unwrap()).unwrap();
		let level = std::env::var("RC3_LEVEL").unwrap().parse::<i32>().unwrap();
		let l = rac_formats::rc3::level::load_level(&std::env::var("RC3_ISO").unwrap(), level as usize).unwrap();
		let mut r = crate::tie_hide::Reader::default();
		let flags = r.read(&ram, level).unwrap();
		let mats = Reader::default().read(&ram, level, r.matrix_globals()).unwrap();
		let placements = rac_formats::rc2::gameplay::tie_placements(&l.gameplay).unwrap();
		assert_eq!(mats.len(), placements.len());
		let mut tm = TieMove::new(&placements, &vec![true; flags.len()]);
		for (i, _, _) in tm.changes(&mats).into_iter().take(20) {
			eprintln!("record {i} hidden {} file {:?} now {:?}", flags[i], &placements[i].1[12..15], &mats[i].map(f32::from_bits)[9..]);
		}
	}

	#[test]
	fn read_live_table_and_follow_field_clock() {
		let mut ram = vec![0; 256];
		for (a, v) in [(0, 64u32), (4, 96), (8, 128), (12, 1), (128, 1f32.to_bits()), (148, 1f32.to_bits()), (168, 1f32.to_bits())] {
			ram[a..a+4].copy_from_slice(&v.to_le_bytes());
		}
		let mut reader = Reader::default();
		let mut frames = History::default();
		frames.push(3, 1, reader.read(&ram, 1, Some(0)));
		ram[176..180].copy_from_slice(&2f32.to_le_bytes());
		frames.push(4, 1, reader.read(&ram, 1, Some(0)));
		assert_eq!(frames.at(4, Some(0.5)).unwrap()[0][9], 1f32.to_bits());
		ram[128..132].fill(0);
		assert_eq!(reader.read(&ram, 1, Some(0)).unwrap()[0][9], 2f32.to_bits());
		frames.push(5, 2, reader.read(&ram, 2, Some(0)));
		assert!(frames.at(5, None).is_none());
	}

	#[test]
	fn mat_of_skips_the_w_lanes() {
		let mut c = [0u8; 0x40];
		for (i, w) in c.chunks_exact_mut(4).enumerate() {
			w.copy_from_slice(&(i as u32).to_le_bytes());
		}
		assert_eq!(mat_of(&c), [0, 1, 2, 4, 5, 6, 8, 9, 10, 12, 13, 14]);
		let f = file_mat([[1.0, 2.0, 3.0], [4.0, 5.0, 6.0], [7.0, 8.0, 9.0]], [10.0, 11.0, 12.0]);
		assert_eq!(mat_of_file(&f), [1.0f32, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 11.0, 12.0].map(f32::to_bits));
	}

	#[test]
	fn delta_maps_the_file_placement_onto_the_ram_one() {
		// File: scaled 0.82 and turned; RAM: turned another way, scaled 1.08, moved far.
		let f = mat_of_file(&file_mat([[0.0, 0.82, 0.0], [-0.82, 0.0, 0.0], [0.0, 0.0, 0.82]], [154.2, 100.0, 467.3]));
		let c = mat_of_file(&file_mat([[0.6 * 1.08, 0.8 * 1.08, 0.0], [-0.8 * 1.08, 0.6 * 1.08, 0.0], [0.0, 0.0, 1.08]], [622.2, 462.4, 448.1]));
		let x = delta(&f, &c).unwrap();
		let m = |w: &Mat, p: [f64; 3]| -> [f64; 3] { std::array::from_fn(|r| (0..3).map(|k| f32::from_bits(w[k * 3 + r]) as f64 * p[k]).sum::<f64>() + f32::from_bits(w[9 + r]) as f64) };
		for local in [[0.0, 0.0, 0.0], [1.0, 2.0, 3.0], [-5.0, 0.5, 9.0]] {
			let (world_f, world_c) = (m(&f, local), m(&c, local));
			let got = apply(&x, world_f);
			for r in 0..3 {
				assert!((got[r] - world_c[r]).abs() < 1e-9, "{got:?} vs {world_c:?}");
			}
		}
		// Same placement: the identity.
		let id = delta(&f, &f).unwrap();
		for (k, v) in id.iter().enumerate() {
			let want = if k < 9 && k % 4 == 0 { 1.0 } else { 0.0 };
			assert!((v - want).abs() < 1e-12, "{id:?}");
		}
		// Singular axes.
		assert!(delta(&mat_of_file(&file_mat([[0.0; 3]; 3], [1.0, 2.0, 3.0])), &c).is_none());
	}

	#[test]
	fn a_change_the_engine_refused_is_handed_again() {
		let f0 = file_mat([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], [1.0, 2.0, 3.0]);
		let mut tm = TieMove::new(&[(5, f0)], &[true]);
		let mut mats = vec![mat_of_file(&f0)];
		mats[0][9] = 4.0f32.to_bits();
		let t = Arc::new(mats);
		assert_eq!(tm.changes(&t).len(), 1);
		tm.refused(0);
		// The same table again: handed again.
		let ch = tm.changes(&t);
		assert_eq!((ch.len(), ch[0].0, ch[0].1), (1, 0, 0));
		assert!(tm.changes(&t).is_empty());
	}

	#[test]
	fn blend_slides_moved_ties_and_snaps_jumps() {
		let id = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
		let m = |pos: [f32; 3]| mat_of_file(&file_mat(id, pos));
		let a = Some(Arc::new(vec![m([0.0; 3]), m([10.0, 0.0, 0.0]), m([50.0, 0.0, 0.0]), m([0.0; 3])]));
		// Tie 1 moves 2 m, tie 2 jumps 10 m, tie 3 turns 90 degrees in one field.
		let turned = mat_of_file(&file_mat([[0.0, 1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]], [0.0; 3]));
		let b = Some(Arc::new(vec![m([0.0; 3]), m([12.0, 0.0, 0.0]), m([60.0, 0.0, 0.0]), turned]));
		let h = blend(&a, &b, 0.5).unwrap();
		assert_eq!(h[0], b.as_ref().unwrap()[0]);
		assert_eq!(f32::from_bits(h[1][9]), 11.0);
		assert_eq!(h[2], b.as_ref().unwrap()[2], "a jump snaps");
		assert_eq!(h[3], turned, "a turn past SNAP_COS snaps");
		// Nothing differs, t = 1, or either side missing: b's own Arc.
		assert!(Arc::ptr_eq(&blend(&b, &b, 0.5).unwrap(), b.as_ref().unwrap()));
		assert!(Arc::ptr_eq(&blend(&Some(Arc::new((**b.as_ref().unwrap()).clone())), &b, 0.5).unwrap(), b.as_ref().unwrap()));
		assert!(Arc::ptr_eq(&blend(&a, &b, 1.0).unwrap(), b.as_ref().unwrap()));
		assert!(blend(&a, &None, 0.5).is_none());
		assert!(Arc::ptr_eq(&blend(&None, &b, 0.5).unwrap(), b.as_ref().unwrap()));
	}

	#[test]
	fn changes_only_for_moved_ties_and_back_home() {
		let f0 = file_mat([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], [1.0, 2.0, 3.0]);
		let f2 = file_mat([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], [7.0, 8.0, 9.0]);
		let placements = vec![(5, f0), (6, f0), (7, f2)];
		// Record 1's class is unknown: records 0 and 2 are engine ties 0 and 1.
		let mut tm = TieMove::new(&placements, &[true, false, true]);
		let mut mats: Vec<Mat> = placements.iter().map(|p| mat_of_file(&p.1)).collect();
		let t = Arc::new(mats.clone());
		assert!(tm.changes(&t).is_empty());
		assert!(tm.changes(&t).is_empty());
		mats[2][9] = 20.0f32.to_bits();
		mats[1][9] = 30.0f32.to_bits(); // no engine tie: ignored
		let ch = tm.changes(&Arc::new(mats.clone()));
		assert_eq!(ch.len(), 1);
		assert_eq!((ch[0].0, ch[0].1), (2, 1));
		let x = ch[0].2.unwrap();
		assert!((x[9] - 13.0).abs() < 1e-9 && x[10].abs() < 1e-9 && x[11].abs() < 1e-9);
		// The same values in a new table: nothing.
		assert!(tm.changes(&Arc::new(mats.clone())).is_empty());
		// Back at the file place: None.
		mats[2] = mat_of_file(&f2);
		assert_eq!(tm.changes(&Arc::new(mats.clone())), vec![(2, 1, None)]);
		// Another level's table: nothing.
		assert!(tm.changes(&Arc::new(vec![[0; 12]; 5])).is_empty());
	}
}
