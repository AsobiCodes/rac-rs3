//! [PC] [b29 U] Left / right stick dead zone rows (Controls > Controller; keys `lsdz` / `rsdz` = 10..40, no key = Off = today's pad):
//! the pad's sticks are cut in a circle and rescaled before the game reads them (game.rs, on the pad's own bytes and the scripted
//! sticks of test runs, NOT on the mouse / keyboard turn that smooth_cam makes later), so the retail menus, walking and the camera follow.
//! The percentage is of the stick range as the game sees it (a byte 0x80 +- 127). Inside it the stick is centred; outside it the push
//! grows from 0 to the full range, so a full push is still full. The game's own dead zone (about 67 of 127 on the R&C3 stick [I]) still
//! applies after this one.
use rac_engine::pcopts::PcOptions;

pub const LEFT: &str = "lsdz";
pub const RIGHT: &str = "rsdz";
/// Row values: Off, then 10, 20, 30, 40 per cent.
pub const STEP: i32 = 10;
pub const MAX_IDX: i32 = 4;

/// The row value (0..=4) of key `k` in `o`.
pub fn idx(o: &PcOptions, k: &str) -> i32 {
	o.extra_get(k).and_then(|v| v.trim().parse::<i32>().ok()).map_or(0, |p| (p / STEP).clamp(0, MAX_IDX))
}

/// Writes row value `v` of key `k`.
pub fn set(o: &mut PcOptions, k: &str, v: i32) {
	let v = v.clamp(0, MAX_IDX);
	o.extra_set(k, (v != 0).then(|| (v * STEP).to_string()));
}

/// One stick (x, y bytes, centre 0x80) with dead zone `pct`: circular cut, rescaled so full stays full.
pub fn stick(x: u8, y: u8, pct: i32) -> (u8, u8) {
	if pct <= 0 {
		return (x, y);
	}
	let (fx, fy) = ((x as f32 - 128.0) / 127.0, (y as f32 - 128.0) / 127.0);
	let m = (fx * fx + fy * fy).sqrt();
	let dz = pct as f32 / 100.0;
	if m <= dz {
		return (0x80, 0x80);
	}
	if m >= 1.0 {
		return (x, y); // a full push (and the square corners of the range) stays as it is
	}
	let k = (m - dz) / (1.0 - dz) / m;
	let b = |f: f32| (128.0 + f * k * 127.0).round().clamp(1.0, 255.0) as u8;
	(b(fx), b(fy))
}

/// Pad sticks [rx, ry, lx, ly] with the two dead zones of `o`.
pub fn sticks_with(s: [u8; 4], o: &PcOptions) -> [u8; 4] {
	let (l, r) = (idx(o, LEFT) * STEP, idx(o, RIGHT) * STEP);
	if l == 0 && r == 0 {
		return s;
	}
	let (rx, ry) = stick(s[0], s[1], r);
	let (lx, ly) = stick(s[2], s[3], l);
	[rx, ry, lx, ly]
}

/// game.rs: the pad's sticks as the game should get them.
pub fn sticks(s: [u8; 4]) -> [u8; 4] {
	sticks_with(s, &crate::options::get())
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn off_is_untouched() {
		assert_eq!(sticks_with([1, 200, 130, 90], &PcOptions::parse("")), [1, 200, 130, 90]);
	}

	#[test]
	fn small_pushes_are_centred_and_full_stays_full() {
		let o = PcOptions::parse("lsdz=20\nrsdz=10\n");
		// left 15 % (19 counts) is inside 20 %; right 15 % is past 10 %
		assert_eq!(sticks_with([128 + 19, 128, 128 + 19, 128], &o), [128 + 7, 128, 128, 128]);
		assert_eq!(sticks_with([255, 1, 255, 1], &o), [255, 1, 255, 1]);
	}

	#[test]
	fn the_cut_is_round() {
		// 14 % on both axes is 20 % along the diagonal: inside 20 %? 0.14*sqrt2 = 0.198: yes
		assert_eq!(stick(128 + 18, 128 + 18, 20), (0x80, 0x80));
		assert_ne!(stick(128 + 26, 128, 20), (0x80, 0x80));
	}

	#[test]
	fn row_values_round_trip() {
		let mut o = PcOptions::parse("");
		set(&mut o, LEFT, 3);
		assert_eq!(idx(&o, LEFT), 3);
		assert_eq!(o.extra_get(LEFT).as_deref(), Some("30"));
		set(&mut o, LEFT, 0);
		assert_eq!(idx(&o, LEFT), 0);
		assert!(o.extra_get(LEFT).is_none());
	}
}
