//! [PC] The mouse turns R&C3's follow camera directly (the stick path of `mouse_look.rs` is capped by the game's own camera
//! speed, about 2.9 degrees a field at full deflection [C: runs cy_r1 / cy_l1, 2.559 rad in 50 fields]).
//! [b35 CAM4] It no longer writes the follow camera: this file keeps the block finder, the gate and the turn maths; the turn itself
//! runs inside retail's follow update (`cam4_classic.rs` Classic, `cam3_hand.rs` Smooth). Only the first-person look (`mouse_fp.rs`)
//! is still written from here (left: no hand on the look yet).
//!
//! The follow camera [C: level 1, state l1_2640 and the RAM dumps of runs cy_n1 / cy_r1 / cy_l1; tools `notes\tools\night\
//! our own tool`, `our own tool`]: every level's code has one follow camera data block (level 1: 0x1e5510), reached only through the
//! camera objects' word +0x70. Its vector +0x180 is the TARGET offset of the camera from its focus point (+0xb0, the hero), +0x190
//! the CURRENT offset that the update (level 1: 0x3ea190) eases towards the target, +0x0 the position the block puts out (focus
//! + current offset). The right stick turns the target about z: neutral (0, -4.64, 0), after 50 fields of stick right
//! (2.553, 3.8745, 0). So one mouse count turns BOTH vectors about z before the field runs, and the game's own update carries
//! the turned camera on (collision, easing, the look-at).
//!
//!
//! GATE [C: `our own tool` over 25 quick saves]: the picture's camera position is the boot program's word 0x1a3100 on every
//! level. While the follow camera draws the picture it lies within 2 m of the block's +0x0 (play on levels 1, 7, 14, 17, 18, 21,
//! 22, 28, 29: 0 .. 1.9 m); in a cutscene, the side-view levels 35 / 36 and a vendor it is 8 .. 500 m away or the block is
//! empty. Outside the gate the mouse goes through the right stick as before.

/// The set-up words before the block's `lui` / `addiu` (module doc).
const SIG: [u32; 5] = [0x2406_0780, 0xae02_0050, 0x2404_0001, 0x0226_3018, 0xa444_008e];
/// Where a level's code lies (as tie_hide.rs).
const CODE: std::ops::Range<usize> = 0x1d_0000..0x60_0000;
/// Fields between two code scans while no set-up code is found (a level is loading).
const RESCAN: u32 = 50;
/// Block offsets [C]: the position it puts out, the focus point, the target and the current offset of the camera.
pub(crate) const OUT: usize = 0;
pub(crate) const FOCUS: usize = 0xb0;
pub(crate) const TARGET: usize = 0x180;
pub(crate) const CURRENT: usize = 0x190;
/// [C: dumps c13_one_40 / 41] A copy of the block's position (+0x0), equal to it after every field.
pub(crate) const OUT_COPY: usize = 0x230;
/// [I: runs c2_pd41..60: 0 at rest, -0.0005 / -0.0013 / -0.0051 / -0.0247 rad after 1 / 2 / 5 / 20 fields of a raised camera
/// falling back] The rate of the elevation's ease (the angle ease 0x3f35b0 writes +0x1a0 / +0x1a4).
pub(crate) const PITCH_RATE: usize = 0x1a4;
/// A heading change (radians) in a held field without mouse yaw that counts as the game's collision (0.1 degree; the
/// ease alone changed it by < 0.001 degree [C: runs c2_pd41..60, heading -90.0 throughout]).
pub(crate) const SLID: f32 = 0.002;
/// [C] The position of the camera the picture is drawn from (boot program data, the same word on every level).
const CAM: usize = 0x1a_3100;
/// The gate: the picture's camera within this of the block's own position (m), and an offset of a sane length (m).
const NEAR: f32 = 3.0;
const LEN: std::ops::RangeInclusive<f32> = 0.5..=60.0;
/// Radians per mouse count at 100 % (0.115 degrees: 800 counts, an inch on most mice, turn a quarter).
pub const RAD: f32 = 0.002;
/// [PC] The range of the camera's elevation above the focus point the mouse may set (radians): 20 degrees below (the view up)
/// to 63 degrees above (the view down). Retail neutral on level 1: 0 (target (0, -4.64, 0)) [C: state l1_2640].
pub(crate) const ELEV: std::ops::RangeInclusive<f32> = -0.35..=1.1;

pub(crate) fn rd32(ram: &[u8], a: usize) -> Option<u32> {
	ram.get(a..a + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()))
}

pub(crate) fn vec3(ram: &[u8], a: usize) -> Option<[f32; 3]> {
	Some([f32::from_bits(rd32(ram, a)?), f32::from_bits(rd32(ram, a + 4)?), f32::from_bits(rd32(ram, a + 8)?)])
}

/// The data block named after the set-up words at `a`, None when `a` holds no set-up.
fn block_at(ram: &[u8], a: usize) -> Option<usize> {
	for (k, want) in SIG.iter().enumerate() {
		if rd32(ram, a + 4 * k)? != *want {
			return None;
		}
	}
	let (hi, lo) = (rd32(ram, a + 20)?, rd32(ram, a + 24)?);
	(hi >> 16 == 0x3c03 && lo >> 16 == 0x2463).then_some(())?;
	let b = ((hi & 0xffff) << 16).wrapping_add(lo as u16 as i16 as i32 as u32) as usize;
	(b >= 0x10_0000 && b + 0x780 <= ram.len()).then_some(b)
}

/// The first set-up in the level code: (its address, the block).
fn scan(ram: &[u8]) -> Option<(usize, usize)> {
	let end = CODE.end.min(ram.len().saturating_sub(0x20));
	(CODE.start..end).step_by(4).find_map(|a| (rd32(ram, a)? == SIG[0]).then(|| block_at(ram, a).map(|b| (a, b)))?)
}

/// Does the follow camera of block `b` draw the picture (module doc, GATE)?
fn live(ram: &[u8], b: usize) -> bool {
	live_from(ram, b, None)
}

/// `live`, also passing when the picture's camera is near `was` (the block's position before the last field's turn: the
/// picture is drawn one field late [C: run c2_pd41, 3.48 m from the turned position after a 0.8 rad flick]).
fn live_from(ram: &[u8], b: usize, was: Option<[f32; 3]>) -> bool {
	let (Some(cam), Some(out), Some(focus), Some(t), Some(c)) = (vec3(ram, CAM), vec3(ram, b + OUT), vec3(ram, b + FOCUS), vec3(ram, b + TARGET), vec3(ram, b + CURRENT)) else {
		return false;
	};
	let fine = |v: &[f32; 3]| v.iter().all(|x| x.is_finite() && x.abs() < 1e5);
	if ![cam, out, focus, t, c].iter().all(fine) {
		return false;
	}
	let d2: f32 = (0..3).map(|i| (cam[i] - out[i]).powi(2)).sum();
	let flat = |v: &[f32; 3]| v[0].hypot(v[1]);
	let near = |p: [f32; 3]| (0..3).map(|i| (cam[i] - p[i]).powi(2)).sum::<f32>() < NEAR * NEAR;
	(d2 < NEAR * NEAR || was.is_some_and(near)) && LEN.contains(&flat(&t)) && LEN.contains(&flat(&c))
}

/// [b23 C2] Smooth only: the picture's camera stands within `NEAR` of the follow camera's own eye (`smooth_cam::eye`: the lagged
/// position +0xc0 + current). [C: runs c22v_sflick 268.., c22v_sside / sback 281..: the hero pressed into a slope or just
/// stopped, the picture's camera 3.1..7 m from the position Smooth wrote (+0x0, led by the hero's step) while the game drew its
/// follow camera; the gate shut, the hold paused, the record test failed after 6 fields and the game's view (36..130 degrees
/// away) was drawn.] A cutscene camera is far from that eye; offsets of a sane length as `live_from`.
fn live_eye(ram: &[u8], b: usize) -> bool {
	const EYE_FLAT: f32 = 4.0;
	const EYE_UP: f32 = 6.0;
	let (Some(cam), Some(eye), Some(t), Some(c)) = (vec3(ram, CAM), crate::smooth_cam::eye(ram, b), vec3(ram, b + TARGET), vec3(ram, b + CURRENT)) else {
		return false;
	};
	let fine = |v: &[f32; 3]| v.iter().all(|x| x.is_finite() && x.abs() < 1e5);
	// [C: runs c22x_sback / c23d_l17] The picture's camera stands 3.1..4.2 m from that eye with the camera lifted 54..65 degrees
	// or a long boom (8 m, level 17), mostly in height: the eye's flat place within `EYE_FLAT`, its height within `EYE_UP`.
	let (flat, up) = ((cam[0] - eye[0]).hypot(cam[1] - eye[1]), (cam[2] - eye[2]).abs());
	// [C: run c23f_l17 270..295] The game put its camera straight over the hero (current 0.07 m flat, 89 degrees): the offsets'
	// whole length counts here, not the flat one.
	let l3 = |v: &[f32; 3]| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
	[cam, eye, t, c].iter().all(fine) && flat < EYE_FLAT && up < EYE_UP && LEN.contains(&l3(&t)) && LEN.contains(&l3(&c))
}

/// `v` turned by `a` radians about z.
pub(crate) fn turned(v: [f32; 3], a: f32) -> [f32; 3] {
	let (s, c) = a.sin_cos();
	[v[0] * c - v[1] * s, v[0] * s + v[1] * c, v[2]]
}

/// The game thread's side: where the running level's follow camera block is.
#[derive(Default)]
pub struct Turn {
	/// (set-up address, block) of the code in RAM.
	found: Option<(usize, usize)>,
	/// Fields until the next scan while no set-up was found.
	wait: u32,
	/// [b16 K2] The first-person look (L1): its angles are written directly (mouse_fp.rs).
	fp: crate::mouse_fp::Fp,
}

impl Turn {
	/// The block of the level code in RAM now: kept while the set-up words still stand, scanned for again when they are gone
	/// (another level's code), at most once per `RESCAN` fields.
	fn block(&mut self, ram: &[u8]) -> Option<usize> {
		if let Some((a, b)) = self.found {
			if block_at(ram, a) == Some(b) {
				return Some(b);
			}
			self.found = None;
		}
		if self.wait > 0 {
			self.wait -= 1;
			return None;
		}
		self.found = scan(ram);
		if self.found.is_none() {
			self.wait = RESCAN;
		}
		self.found.map(|f| f.1)
	}

	/// [b29 C4] The follow camera block while it draws the picture (the wheel zoom, c4_zoom.rs); None = a cutscene, a vendor, no block.
	pub fn follow_block(&mut self, ram: &[u8]) -> Option<usize> {
		let b = self.block(ram)?;
		(live(ram, b) || live_eye(ram, b)).then_some(b)
	}

	/// [RV13 M3] Gives the camera back to the game: the held elevation is dropped (F2, no mouse look, the pad's right stick y).
	/// [b35 CAM4] The Classic hold lives in the hand (`cam4_classic.rs`).
	pub fn release(&mut self) {
		crate::cam4_classic::release();
	}

	/// Before a field: the block when the mouse may turn the camera directly this field.
	pub fn ready(&mut self, ram: &[u8]) -> Option<usize> {
		// [b16 K2] In the first-person look the mouse turns the look's own angles (`mouse_fp::LOOK` goes to `turn`).
		if self.fp.ready(ram) {
			crate::cam4_classic::release();
			return Some(crate::mouse_fp::LOOK);
		}
		let smooth = crate::camera_mode::pc_orbit(ram);
		let b = self.block(ram).filter(|&b| live(ram, b) || (smooth && live_eye(ram, b)));
		if b.is_none() {
			// [b22 C] Smooth keeps its held angles over a short gap (smooth_cam.rs `GRACE`): `smooth_cam::sticks` pauses the hold
			// once a field. [b23 C2] Build 22 also paused it here, so a gate gap counted twice (GRACE 25 lasted 13 fields).
			if crate::smooth_cam::log_on() {
				if let Some(bb) = self.found.map(|f| f.1) {
					let v = |o: usize| vec3(ram, bb + o).unwrap_or([f32::NAN; 3]);
					let (cam, out, t, c) = (vec3(ram, CAM).unwrap_or([f32::NAN; 3]), v(OUT), v(TARGET), v(CURRENT));
					let d = (0..3).map(|i| (cam[i] - out[i]).powi(2)).sum::<f32>().sqrt();
					let e = crate::smooth_cam::eye(ram, bb).unwrap_or([f32::NAN; 3]);
					let de = (0..3).map(|i| (cam[i] - e[i]).powi(2)).sum::<f32>().sqrt();
					eprintln!("smooth-cam: gate shut: cam-out {d:.2} cam-eye {de:.2} flat target {:.2} current {:.2} elev {:.1}", t[0].hypot(t[1]), c[0].hypot(c[1]), elevation(c).to_degrees());
				}
			}
		}
		b
	}

	/// The first-person look's mouse turn (`b` = `mouse_fp::LOOK` from `ready`; `mouse_fp.rs`). [b35 CAM4] The follow camera is never
	/// turned from here: Classic queues its turn for the hand inside retail's follow update (`cam4_classic.rs`), Smooth likewise
	/// (`cam3_hand.rs`). None for any other `b`.
	pub fn turn(&mut self, mem: &mut ee_oracle::mem::Mem, b: usize, yaw: f32, pitch: f32) -> Option<crate::late_look::Field> {
		(b == crate::mouse_fp::LOOK).then(|| self.fp.turn(mem, yaw, pitch))
	}
}

/// Writes a vector (only the words that change: a pure yaw leaves z as it was).
pub(crate) fn wv3(mem: &mut ee_oracle::mem::Mem, a: usize, v: [f32; 3]) {
	for (i, x) in v.iter().enumerate() {
		if rd32(&mem.ram, a + 4 * i) != Some(x.to_bits()) {
			mem.wr32((a + 4 * i) as u32, x.to_bits());
		}
	}
}

/// The angle of `v` above the flat plane (radians).
pub(crate) fn elevation(v: [f32; 3]) -> f32 {
	v[2].atan2(v[0].hypot(v[1]))
}

/// The steepest angle `elevated` gives a vector (radians, about 83 degrees).
const MAX_TILT: f32 = 1.45;

/// `v` raised by `d` radians in its own upright plane (length and heading kept); `v` itself when `d` is 0.
pub(crate) fn elevated(v: [f32; 3], d: f32) -> [f32; 3] {
	let flat = v[0].hypot(v[1]);
	if d == 0.0 || flat < 1e-4 {
		return v;
	}
	let len = flat.hypot(v[2]);
	// [RV13 M2] Kept short of straight up / down: past +-90 degrees `c` turns negative and the vector flips to the far side.
	// [RV14 n1] A camera the game already holds steeper than MAX_TILT is never snapped in, only kept from going further out.
	let e = elevation(v);
	let (s, c) = (e + d).clamp(e.min(-MAX_TILT), e.max(MAX_TILT)).sin_cos();
	let k = len * c / flat;
	[v[0] * k, v[1] * k, len * s]
}

#[cfg(test)]
mod tests {
	use super::*;

	fn wr(ram: &mut [u8], a: usize, v: u32) {
		ram[a..a + 4].copy_from_slice(&v.to_le_bytes());
	}

	fn wv(ram: &mut [u8], a: usize, v: [f32; 3]) {
		for (i, x) in v.iter().enumerate() {
			wr(ram, a + 4 * i, x.to_bits());
		}
	}

	/// A RAM image with the set-up at `h` naming block `b`, the hero at `focus`, the camera `off` from it.
	fn level_ram(h: usize, b: usize, focus: [f32; 3], off: [f32; 3]) -> Vec<u8> {
		let mut ram = vec![0u8; 0x80_0000];
		for (k, w) in SIG.iter().enumerate() {
			wr(&mut ram, h + 4 * k, *w);
		}
		wr(&mut ram, h + 20, 0x3c03_0000 | ((b + 0x8000) >> 16) as u32);
		wr(&mut ram, h + 24, 0x2463_0000 | (b & 0xffff) as u32);
		let cam = [focus[0] + off[0], focus[1] + off[1], focus[2] + off[2]];
		wv(&mut ram, b + FOCUS, focus);
		wv(&mut ram, b + TARGET, off);
		wv(&mut ram, b + CURRENT, off);
		wv(&mut ram, b + OUT, cam);
		wv(&mut ram, CAM, cam);
		ram
	}

	#[test]
	fn the_block_is_found_by_the_set_up_words_on_two_levels() {
		// Level 1 (low half below 0x8000) and level 20 (0x1e5950: the low half is negative as a 16-bit word).
		for (h, b) in [(0x3f_5b20, 0x1e_5510), (0x41_4c80, 0x1e_5950), (0x3d_1b18, 0x1e_c450)] {
			let ram = level_ram(h, b, [365.32, 103.21, 80.59], [0.0, -4.64, 0.0]);
			assert_eq!(scan(&ram), Some((h, b)));
			assert_eq!(Turn::default().ready(&ram), Some(b));
		}
		assert_eq!(scan(&vec![0u8; 0x80_0000]), None);
	}

	#[test]
	fn the_gate_refuses_a_cutscene_camera_and_an_empty_block() {
		let (h, b) = (0x3f_5b20, 0x1e_5510);
		let mut ram = level_ram(h, b, [213.88, 371.44, 82.56], [0.19, 4.64, 0.0]);
		assert!(live(&ram, b));
		// The follow camera lags a moving hero a little (level 7: 1.3 m).
		wv(&mut ram, CAM, [213.88 + 0.19 - 1.3, 371.44 + 4.64, 82.56 + 0.13]);
		assert!(live(&ram, b));
		// A cutscene camera far away (level 12, state l12_2600).
		wv(&mut ram, CAM, [137.0, 873.16, 644.4]);
		assert!(!live(&ram, b));
		// A side-view level: the target points straight up, no flat offset (level 35).
		let mut side = level_ram(h, b, [46.34, 100.0, 59.92], [0.0, 0.0, 1.5]);
		assert!(!live(&side, b));
		wv(&mut side, b + TARGET, [f32::NAN, 0.0, 0.0]);
		assert!(!live(&side, b));
	}

	#[test]
	fn a_turn_is_the_sticks_turn_about_z() {
		// 50 fields of stick right took (0, -4.64, 0) to (2.553, 3.8745, 0) [C: run cy_r1]: +2.559 rad.
		let t = turned([0.0, -4.64, 0.25], 2.559);
		assert!((t[0] - 2.553).abs() < 0.01 && (t[1] - 3.8745).abs() < 0.01 && t[2] == 0.25, "{t:?}");
	}

	#[test]
	fn a_pitch_keeps_length_and_heading_and_stays_in_range() {
		let v = [0.0, -4.64, 0.0];
		let up = elevated(v, 0.5);
		assert!((up[0].hypot(up[1]).hypot(up[2]) - 4.64).abs() < 1e-4 && up[0] == 0.0 && up[1] < 0.0, "{up:?}");
		assert!((elevation(up) - 0.5).abs() < 1e-5);
		assert_eq!(elevated(v, 0.0), v);
	}

	#[test]
	fn the_block_is_dropped_when_the_code_leaves_and_found_again_later() {
		let (h, b) = (0x3f_5b20, 0x1e_5510);
		let ram = level_ram(h, b, [1.0, 2.0, 3.0], [0.0, -4.64, 0.0]);
		let mut t = Turn::default();
		assert_eq!(t.ready(&ram), Some(b));
		let empty = vec![0u8; 0x80_0000];
		assert_eq!(t.ready(&empty), None);
		// Another level's code: not scanned for until the wait is over.
		let (h2, b2) = (0x41_4c80, 0x1e_5950);
		let ram2 = level_ram(h2, b2, [1.0, 2.0, 3.0], [4.64, 0.0, 0.0]);
		for _ in 0..RESCAN {
			assert_eq!(t.ready(&ram2), None);
		}
		assert_eq!(t.ready(&ram2), Some(b2));
	}

	#[test]
	fn a_steep_tilt_never_flips_the_camera_to_the_far_side() {
		// [RV13 M2] A current offset already high above the hero (1.3 rad) raised by 0.5 more stays on its own side.
		let v = [2.0 * 1.3f32.cos(), 0.0, 2.0 * 1.3f32.sin()];
		let r = elevated(v, 0.5);
		assert!(r[0] > 0.0, "{r:?}");
		assert!((r[0].hypot(r[2]) - 2.0).abs() < 1e-4);
		assert!((elevation(r) - MAX_TILT).abs() < 1e-4);
	}

	#[test]
	fn a_camera_held_steeper_than_the_limit_is_never_snapped_in() {
		// [RV14 n1] The game's own camera at 1.5 rad: a small turn down moves it by that turn only, a turn up keeps it.
		let v = [2.0 * 1.5f32.cos(), 0.0, 2.0 * 1.5f32.sin()];
		assert!((elevation(elevated(v, -0.01)) - 1.49).abs() < 1e-3);
		assert!((elevation(elevated(v, 0.2)) - 1.5).abs() < 1e-3);
		assert!(elevated(v, 0.2)[0] > 0.0);
	}

	#[test]
	fn smooths_gate_also_takes_the_follow_cameras_own_lagged_eye() {
		// [b23 C2] The picture's camera 5 m from the written position but at the lagged position + current: a follow-camera field.
		let (h, b) = (0x3f_5b20, 0x1e_5510);
		let mut ram = level_ram(h, b, [365.32, 103.21, 80.59], [0.0, -4.64, 0.0]);
		wv(&mut ram, b + OUT, [370.32, 98.57, 80.59]);
		assert!(!live(&ram, b));
		wv(&mut ram, b + crate::smooth_cam::LAGGED, [365.32, 103.21, 80.59]);
		assert!(live_eye(&ram, b));
		// A cutscene camera far from both: shut.
		wv(&mut ram, CAM, [300.0, 50.0, 90.0]);
		assert!(!live_eye(&ram, b));
	}
}
