//! RAC_TEXCENSUS=FILE[,FIELD]: find-out list of the pictures in use on a map (engine `texcensus.rs`). Here: every picture decoded from the
//! disc or from the game's own graphics memory, known by size and colours (alpha left out: the port changes it), with a small thumb, so
//! that an enlarged copy is known again too.
use crate::level::Texture;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

/// Side of a thumb.
pub const T: usize = 16;
pub type Thumb = [[f32; 3]; T * T];

pub struct Disc {
	pub w: usize,
	pub h: usize,
	pub thumb: Thumb,
}

pub static DISC: Mutex<Option<HashMap<u64, Disc>>> = Mutex::new(None);

/// The file and the field at which the list is written.
pub fn ask() -> Option<&'static (String, u64)> {
	static A: OnceLock<Option<(String, u64)>> = OnceLock::new();
	A.get_or_init(|| {
		let v = std::env::var("RAC_TEXCENSUS").ok().filter(|v| !v.is_empty())?;
		Some(match v.rsplit_once(',').and_then(|(f, n)| Some((f.to_string(), n.trim().parse().ok()?))) {
			Some(a) => a,
			None => (v, 150),
		})
	})
	.as_ref()
}

pub fn id(w: usize, h: usize, px: &[[u8; 4]]) -> u64 {
	let mut a = 0xcbf2_9ce4_8422_2325u64 ^ ((w as u64) << 32 | h as u64);
	for p in px {
		a = (a ^ u64::from(u32::from_le_bytes([p[0], p[1], p[2], 0]))).wrapping_mul(0x100_0000_01b3);
	}
	a
}

pub fn thumb(w: usize, h: usize, px: &[[u8; 4]]) -> Thumb {
	std::array::from_fn(|i| {
		let (x, y) = (i % T, i / T);
		let span = |k: usize, n: usize| (k * n / T, ((k + 1) * n / T).max(k * n / T + 1).min(n));
		let ((x0, x1), (y0, y1)) = (span(x, w), span(y, h));
		let mut s = [0f32; 3];
		for r in y0..y1 {
			for p in &px[r * w + x0..r * w + x1] {
				for c in 0..3 {
					s[c] += f32::from(p[c]);
				}
			}
		}
		s.map(|v| v / ((x1 - x0) * (y1 - y0)).max(1) as f32)
	})
}

pub fn note(t: &Texture) {
	if ask().is_none() || t.w * t.h < 16 || t.rgba.len() != t.w * t.h {
		return;
	}
	let k = id(t.w, t.h, &t.rgba);
	let mut d = DISC.lock().unwrap_or_else(|e| e.into_inner());
	d.get_or_insert_default().entry(k).or_insert_with(|| Disc { w: t.w, h: t.h, thumb: thumb(t.w, t.h, &t.rgba) });
}

pub fn noted(t: Texture) -> Texture {
	note(&t);
	t
}
