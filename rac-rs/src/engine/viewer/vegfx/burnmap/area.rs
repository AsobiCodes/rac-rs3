//! Bounds of every possibly nonzero texel, including old, clean uploads.
//! This rectangle lives for the map's lifetime independently of dirty rows.
use super::{BurnU, N, TEXEL};

#[derive(Default)]
pub(super) struct Area(Option<[usize; 4]>);

impl Area {
	pub(super) fn include(&mut self, i: usize) {
		let (x, y) = (i % N, i / N);
		let r = self.0.get_or_insert([x, y, x + 1, y + 1]);
		r[0] = r[0].min(x);
		r[1] = r[1].min(y);
		r[2] = r[2].max(x + 1);
		r[3] = r[3].max(y + 1);
	}

	pub(super) fn shift(&mut self, dx: i32, dy: i32) {
		let Some([x, y, right, bottom]) = self.0 else { return };
		// shift() copies source (x+dx,y+dy) to destination (x,y).
		let slide = |i: usize, delta: i32| (i as i64 - i64::from(delta)).clamp(0, N as i64) as usize;
		let r = [slide(x, dx), slide(y, dy), slide(right, dx), slide(bottom, dy)];
		self.0 = (r[0] < r[2] && r[1] < r[3]).then_some(r);
	}

	pub(super) fn apply(&self, u: &mut BurnU, org: [i32; 2]) {
		let Some([x, y, right, bottom]) = self.0 else { return };
		let [ox, oy] = org.map(|k| k as f32 * TEXEL);
		// burn_rows can precede a camera shift. Never combine two origins.
		if u.map[0] != [ox, oy, 1. / TEXEL, N as f32] || ox.abs().max(oy.abs()) > 8192. { return; }
		let half = TEXEL * 0.5;
		u.map[1][1] = ox + (x + right) as f32 * half;
		u.map[1][2] = oy + (y + bottom) as f32 * half;
		// Half-open texel edges, plus 20 cm per axis for veg_hash jitter.
		// At these magnitudes an extra 30 cm covers f32 rounding throughout
		// the offset, map coordinate subtraction and the centre comparison.
		u.map[1][3] = (right - x).max(bottom - y) as f32 * half + 0.5;
	}
}
