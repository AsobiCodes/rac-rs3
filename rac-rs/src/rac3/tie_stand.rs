//! What the hero stands on when the game moves a piece of scenery (tram, lift, landed ship). The picture is a tie, the standing body an
//! often invisible moby with a collision mesh at exactly the same place, moved with it [C: map 3 tram = tie 340 with class 0x18e9, the
//! ship of maps 3 and 4 = three ties with 0x1921, 0x1923, 0x1925; the hero's feet lie on its faces to the millimetre].
//! Found by the place alone, no list of classes.

use crate::tie_move::Mat;
use std::collections::HashMap;
use std::sync::Arc;

type Tri = [[f32; 3]; 3];
/// Moby and tie are at one place within this (m), x y z. The tram's body floats 8 mm over its tie [C].
const SAME: [f32; 3] = [0.005, 0.005, 0.012];
/// A body one can stand on is at least this wide both ways (m).
const WIDE: f32 = 3.0;
/// Fields between two looks while the scenery moves, and without any change.
const EVERY: u32 = 10;
const IDLE: u32 = 100;

/// The surface of one tie as it was read: where the tie stood then, the triangles in the world, counter-clockwise from above.
pub struct Stand {
	pub body: u32,
	pub mat: Mat,
	tris: Vec<Tri>,
}
/// By tie record.
pub type Floors = HashMap<usize, Arc<Stand>>;

impl Stand {
	/// The triangles under the affine `a` (column-major, `tie_move::delta`).
	pub fn at_file(&self, a: &[f64; 12]) -> Arc<Vec<Tri>> {
		Arc::new(self.tris.iter().map(|t| t.map(|p| std::array::from_fn(|r| ((0..3).map(|k| a[3 * k + r] * p[k] as f64).sum::<f64>() + a[9 + r]) as f32))).collect())
	}
}

#[derive(Default)]
pub struct Reader {
	level: i32,
	last: Option<Arc<Vec<Mat>>>,
	wait: u32,
	idle: u32,
	/// The last field given: one that does not follow it (a quick load) reads all anew.
	field: u64,
	of: Arc<Floors>,
}

fn word(ram: &[u8], a: usize) -> Option<u32> {
	ram.get(a..a + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()))
}
fn float(ram: &[u8], a: usize) -> Option<f32> {
	word(ram, a).map(f32::from_bits).filter(|v| v.is_finite())
}

/// The collision triangles of the moby record at `q` in the world, None without a wide mesh of its own [C: class +0x10, moby +0x10 position,
/// +0x2c scale, +0xc0 rows; block: u16 u16, bytes of shapes, faces, vertices, then these from +0x10; `our notes` 7b].
fn mesh(ram: &[u8], q: usize) -> Option<([f32; 3], Vec<Tri>)> {
	let hdr = word(ram, q + 0x24)? as usize & 0x01ff_ffff;
	if hdr < 0x30_0000 || *ram.get(q + 0x20)? >= 0xfd {
		return None;
	}
	let k = word(ram, hdr + 0x10)? as usize & 0x01ff_ffff;
	if k < 0x30_0000 {
		return None;
	}
	let [shapes, faces, verts] = [word(ram, k + 4)? as usize, word(ram, k + 8)? as usize, word(ram, k + 12)? as usize];
	if shapes > 0x4000 || !(8..0x4000).contains(&faces) || !(24..=0x800).contains(&verts) {
		return None;
	}
	let pos = [float(ram, q + 0x10)?, float(ram, q + 0x14)?, float(ram, q + 0x18)?];
	let s = float(ram, q + 0x2c)? / 1024.0;
	let mut row = [[0f32; 3]; 3];
	for (i, r) in row.iter_mut().enumerate() {
		for (j, v) in r.iter_mut().enumerate() {
			*v = float(ram, q + 0xc0 + 16 * i + 4 * j)?;
		}
	}
	let v: Vec<[f32; 3]> = ram
		.get(k + 16 + shapes..k + 16 + shapes + verts)?
		.chunks_exact(8)
		.map(|b| {
			let l: [f32; 3] = std::array::from_fn(|j| i16::from_le_bytes([b[2 * j], b[2 * j + 1]]) as f32 * s);
			std::array::from_fn(|j| pos[j] + (0..3).map(|i| row[i][j] * l[i]).sum::<f32>())
		})
		.collect();
	let wide = |j: usize| v.iter().fold(f32::MIN, |a, p| a.max(p[j])) - v.iter().fold(f32::MAX, |a, p| a.min(p[j])) >= WIDE;
	if !(wide(0) && wide(1)) {
		return None;
	}
	let at = |i: u8| v.get(i as usize).copied();
	let f = ram.get(k + 16 + shapes + verts..k + 16 + shapes + verts + faces)?;
	Some((pos, f.chunks_exact(4).filter_map(|t| Some([at(t[0])?, at(t[2])?, at(t[1])?])).collect()))
}

impl Reader {
	/// Once a field, with the tie matrices of the same field.
	pub fn read(&mut self, ram: &[u8], field: u64, level: i32, mats: Option<&Arc<Vec<Mat>>>) -> Arc<Floors> {
		if level != self.level || field < self.field || field > self.field + 60 {
			*self = Reader { level, ..Default::default() };
		}
		self.field = field;
		let Some(mats) = mats else { return self.of.clone() };
		self.wait = self.wait.saturating_sub(1);
		self.idle += 1;
		let moved = self.last.as_ref().is_none_or(|l| !Arc::ptr_eq(l, mats));
		if self.wait > 0 || !(moved || self.idle >= IDLE) {
			return self.of.clone();
		}
		let t = crate::cam_mobys::table_at();
		let (Some(start), Some(end)) = (word(ram, t).filter(|_| t != 0), word(ram, t + 8)) else { return self.of.clone() };
		if start < 0x30_0000 || end < start || (end - start) as usize > 0x10_0000 {
			return self.of.clone();
		}
		(self.wait, self.idle, self.last) = (EVERY, 0, Some(mats.clone()));
		let mut new: HashMap<usize, Stand> = HashMap::new();
		for q in (start as usize..end as usize).step_by(256) {
			let Some((pos, tris)) = mesh(ram, q).filter(|m| m.0.iter().any(|v| v.abs() > 1.0)) else { continue };
			for (rec, m) in mats.iter().enumerate() {
				if self.of.contains_key(&rec) || (0..3).any(|j| (f32::from_bits(m[9 + j]) - pos[j]).abs() > SAME[j]) {
					continue;
				}
				new.entry(rec).or_insert_with(|| Stand { body: q as u32, mat: *m, tris: Vec::new() }).tris.extend(&tris);
			}
		}
		if !new.is_empty() {
			let mut v: Vec<_> = new.iter().map(|(r, s)| (*r, s.tris.len())).collect();
			v.sort_unstable();
			eprintln!("rac3: tie_stand: (tie, faces one can touch) {v:?}");
			Arc::make_mut(&mut self.of).extend(new.into_iter().map(|(r, s)| (r, Arc::new(s))));
		}
		self.of.clone()
	}
}
