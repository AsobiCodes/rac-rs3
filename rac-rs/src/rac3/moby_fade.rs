//! The game's distance fade of mobies [C level 16 draw loop 0x4529d0..0x452ba0, level 14 0x42c8e0..]: a moby's draw distance is
//! min(s16 +0x32, the level's cap word) metres; the loop draws it while rem = distance - view depth of the bounding sphere's
//! centre (record +0x00, 1/1024 m) is not negative, and scales its alpha by min(rem * 8, 0x80) / 0x80 (rem in metres): a fade-in
//! over the last 16 m before the draw distance. The pack's list already holds only what the loop passed (+0x31); this adds the
//! fade.

use crate::addrs::View;
use crate::scene::MobyRec;
use std::sync::Mutex;

/// `pcpyld s7, at, s7`.
const PCPYLD_S7: u32 = 0x7037_bb89;
/// `lw s7, off(gp)` without its offset.
const LW_S7_GP: u32 = 0x8f97_0000;
/// Level code lies in here (the boot program's permanent part ends at 0x1d5680).
const CODE: std::ops::Range<u32> = 0x1d_0000..0x70_0000;

fn word(ram: &[u8], a: u32) -> Option<u32> {
	ram.get(a as usize..a as usize + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// The gp offset of the level's draw-distance cap (None: the code words are not there).
pub fn cap_offset(ram: &[u8]) -> Option<i16> {
	let mut hit = None;
	for a in CODE.step_by(4) {
		if word(ram, a)? & 0xffff_0000 == LW_S7_GP && word(ram, a + 4) == Some(PCPYLD_S7) {
			if hit.is_some() {
				return None; // two places: not the shape this was read from
			}
			hit = Some(word(ram, a)? as u16 as i16);
		}
	}
	hit
}

/// The fade factor (0..=0x80) of a moby with draw distance `dist` metres at view depth `depth` metres.
pub fn factor(dist: f32, depth: f32) -> u32 {
	((dist - depth) * 8.0).floor().clamp(0.0, 128.0) as u32
}

/// The cap's gp offset of the level `key` (searched once per key).
fn cached(ram: &[u8], key: (u32, u32)) -> Option<i16> {
	static C: Mutex<Option<((u32, u32), Option<i16>)>> = Mutex::new(None);
	let mut c = C.lock().ok()?;
	if c.as_ref().map(|x| x.0) != Some(key) {
		let off = cap_offset(ram);
		if std::env::var_os("RAC3_LOG").is_some() {
			eprintln!("rac3: moby fade: draw-distance cap at gp offset {off:x?}");
		}
		*c = Some((key, off));
	}
	c.as_ref().and_then(|x| x.1)
}

/// Scales the alpha of every moby of `list` by the game's distance fade for the view `v`; a moby faded to nothing leaves the list.
pub fn apply(ram: &[u8], gp: u32, key: (u32, u32), v: &View, list: &mut Vec<MobyRec>) {
	let cap = cached(ram, key).and_then(|o| word(ram, gp.wrapping_add(o as i32 as u32))).map(|c| c as i32).filter(|&c| c > 0);
	let fwd = [v.basis[0][2], v.basis[1][2], v.basis[2][2]];
	// [P91] The free camera flies: the distance counts from the drawn eye, as for `uw_cull::drawn_sees` and the metal layer (engine). From the
	// game's far camera the body faded away while its layer, measured from the drawn eye, stayed as glass (saves 0113, 0253). Off in play.
	let free = rac_engine::devcam::flying().then(rac_engine::view_cull::eye).flatten();
	list.retain_mut(|m| {
		let a = m.addr as usize;
		let Some(b) = ram.get(a..a + 0x34) else { return true };
		let c = |i: usize| f32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]) / 1024.0;
		let dist = (i16::from_le_bytes([b[0x32], b[0x33]]) as i32).min(cap.unwrap_or(i32::MAX));
		let depth = match free {
			Some(e) => ((c(0) - e[0]).powi(2) + (c(4) - e[1]).powi(2) + (c(8) - e[2]).powi(2)).sqrt(),
			None => (c(0) - v.eye[0]) * fwd[0] + (c(4) - v.eye[1]) * fwd[1] + (c(8) - v.eye[2]) * fwd[2],
		};
		if !depth.is_finite() {
			return true;
		}
		// [PC] Draw distance Medium / High: from its own distance on the object was half see-through, which is another way of drawing it
		// (flat, with holes), and then gone.
		let dist = rac_engine::viewer::fardraw::object_limit(dist as f32, c(12)).unwrap_or(dist as f32);
		let f = factor(dist, depth);
		// The game drew it this field, so its own factor was above 0: a 0 here is the view of another field. Keep it faint.
		m.alpha = ((m.alpha as u32 * f.max(1)) >> 7).min(255) as u8;
		m.alpha != 0
	});
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_fade_runs_over_the_last_sixteen_metres() {
		assert_eq!(factor(100.0, 50.0), 128);
		assert_eq!(factor(100.0, 84.0), 128);
		assert_eq!(factor(100.0, 92.0), 64);
		assert_eq!(factor(100.0, 99.9), 0);
		assert_eq!(factor(100.0, 120.0), 0);
	}

	#[test]
	fn the_cap_offset_is_found_by_its_code_words() {
		let mut ram = vec![0u8; 0x70_0000];
		assert_eq!(cap_offset(&ram), None);
		ram[0x45_2790..0x45_2794].copy_from_slice(&0x8f97_38e0u32.to_le_bytes());
		ram[0x45_2794..0x45_2798].copy_from_slice(&PCPYLD_S7.to_le_bytes());
		assert_eq!(cap_offset(&ram), Some(0x38e0));
		ram[0x40_0000..0x40_0004].copy_from_slice(&0x8f97_1000u32.to_le_bytes());
		ram[0x40_0004..0x40_0008].copy_from_slice(&PCPYLD_S7.to_le_bytes());
		assert_eq!(cap_offset(&ram), None);
	}
}
