//! [PC] The mouse in R&C3's first-person look (L1 held). Facts: `our notes`.
//!
//! The look block [C: runs k2_l1a / k2_l1m / k2_l1y / k2_l1pu / k2_l1pd on exe15, state l1_2640, RAM dumps at the end]: the
//! boot program's word 0x1a6200 is the camera mode (1 = the follow camera in all 24 quick saves of levels 1..36; 0xb while L1
//! is held). The look's angles are boot words too (same address on every level): yaw 0x1a6160 (+ its rate 0x1a6164), pitch
//! 0x1a6180 (+ its rate 0x1a6184), the pitch stops 0x1a61d4 (max, 1.5533) / 0x1a61d8 (min: -1.0472 in the look, -1.5533 out
//! of it). The right stick moves the rates (accelerating, capped), so a mouse through the stick is slow and late: in the look
//! the mouse writes the angles directly before the field, exactly as R&C2's first-person hand (`rac2/modcam_fp.rs`) writes the
//! pitch word. Stick right lowers the yaw (1.5708 -> 1.1471 for 15 counts a field over 50 fields); stick up raises the pitch to
//! 1.5533 = the view down, stick down lowers it to -1.0472 = the view up.
//!
//! [I] that the look integrates its angles from these words (no other RAM word holds the look's pitch: a diff of the whole
//! memory finds only 0x1a6180 and the camera record copies 0x1e29d4 / 0x1e2a54 that are written from it). A self-check guards
//! the claim: a write the game did not keep (the next field's yaw nearer the old one than the written one) counts as a miss;
//! after `MISSES` misses in a row the look goes back to the stick path for the session (log line).
//!
//! WHICH LOOK (fix-RF, report 0121) [C: disassembly of save d0121, level 11; look handler 0x4e9204..0x4e9384, angles 0x3eca80]:
//! the mode word's bits are 1 = the look takes the stick, 2 = the angle words hold the look (set only while the hero's up axis is
//! world up, `up z > 0.99999`), 8 = the hero stands in the look. So on level ground the word is 0xb, on the round moon of Obani Gemini
//! (any tilted ground) it is 9. The word 9 was unknown here: the mouse went through the stick, slow and with both axes turned round.
//! In a look without bit 2 the handler keeps the view as a WORLD direction (0x1a6210): it turns it into the hero's frame (rows
//! forward / left / up at the look's +0xe8), takes yaw and pitch out of it anew, adds the stick, holds the stops and writes it back.
//! There the mouse turns that direction about the hero's up axis instead of the words. `RAC_TUNE fp_round=0` = the word 0xb only.
use rac_engine::camera_turn::first_person::{pitch_after, pitch_room, turn_view, unit};
use std::sync::atomic::{AtomicBool, Ordering};

/// The block the follow camera turn hands round for the look (`mouse_turn::Turn::ready` -> `turn`).
pub const LOOK: usize = 0x1a_6100;
/// [C] The camera mode word and the first-person look's value.
const MODE: usize = 0x1a_6200;
const FIRST_PERSON: u32 = 0xb;
/// [C] The mode's bits: the look takes input, the angle words hold the look, the hero stands in the look (module doc).
const TAKES: u32 = 1;
const WORDS: u32 = 2;
const STANDS: u32 = 8;
/// [C] The look's world direction, and the word that points at the hero's frame (0 = none: the angle words hold the look).
const DIR: usize = 0x1a_6210;
const FRAME: usize = 0x1a_6208;
/// [C] The look's angles (radians) and the pitch stops.
const YAW: usize = 0x1a_6160;
const PITCH: usize = 0x1a_6180;
const PITCH_MAX: usize = 0x1a_61d4;
const PITCH_MIN: usize = 0x1a_61d8;
/// [C] The stops read in the look (used when the words do not hold a sane pair).
const STOPS: (f32, f32) = (-1.0472, 1.5533);
/// Misses in a row before the look goes back to the stick.
const MISSES: u8 = 3;
/// A write smaller than this (radians) is not judged by the self-check.
const JUDGE: f32 = 0.01;

/// The stick path's up / down is the other way round in the look (stick down = the view up): `mouse_look` flips it while set.
static STICK_LOOK: AtomicBool = AtomicBool::new(false);

/// Is the stick path feeding the look this field (`mouse_look::Look::field` flips the y)?
pub fn stick_look() -> bool {
	STICK_LOOK.load(Ordering::Relaxed)
}

fn rf(ram: &[u8], a: usize) -> Option<f32> {
	ram.get(a..a + 4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).filter(|v| v.is_finite() && v.abs() < 100.0)
}

fn mode(ram: &[u8]) -> Option<u32> {
	crate::mouse_turn::rd32(ram, MODE)
}

/// Is the first-person look up (module doc; angles sane)?
pub fn active(ram: &[u8]) -> bool {
	let round = rac_engine::devtune::f32("fp_round", 1.0) != 0.0;
	let on = mode(ram).is_some_and(|m| m == FIRST_PERSON || (round && m & (TAKES | STANDS) == TAKES | STANDS));
	// [061 XH2] The game's lock-strafe view turns by the same words.
	(on || crate::camera_mode::strafe_mode(ram)) && rf(ram, YAW).is_some() && rf(ram, PITCH).is_some()
}

/// The look of a tilted hero: (the view's world direction, the hero's up axis). None = the angle words hold the look.
fn world(ram: &[u8]) -> Option<([f32; 3], [f32; 3])> {
	let v = |a: usize| Some([rf(ram, a)?, rf(ram, a + 4)?, rf(ram, a + 8)?]);
	if mode(ram)? & WORDS != 0 {
		return None;
	}
	let f = crate::mouse_turn::rd32(ram, FRAME)?;
	if !(0x10_0000..0x200_0000).contains(&f) || f & 15 != 0 {
		return None;
	}
	Some((unit(v(DIR)?)?, unit(v(f as usize + 0x20)?)?))
}

/// The pitch of world direction `d` over the hero's up axis (+ = the view down), as the handler takes it out.
fn pitch_of(d: [f32; 3], up: [f32; 3]) -> f32 {
	-(d[0] * up[0] + d[1] * up[1] + d[2] * up[2]).clamp(-1.0, 1.0).asin()
}

/// The pitch stops (min, max) of the look.
fn stops(ram: &[u8]) -> (f32, f32) {
	match (rf(ram, PITCH_MIN), rf(ram, PITCH_MAX)) {
		(Some(a), Some(b)) if a < b && a > -1.6 && b < 1.6 => (a, b),
		_ => STOPS,
	}
}

/// `a` in -pi .. pi.
fn wrap(a: f32) -> f32 {
	let pi = std::f32::consts::PI;
	(a + pi).rem_euclid(2.0 * pi) - pi
}

/// The game thread's side of the look.
#[derive(Default)]
pub struct Fp {
	/// The last field's yaw write: (yaw before, yaw written).
	wrote: Option<(f32, f32)>,
	/// The same for the world direction of a tilted hero.
	wrote_dir: Option<([f32; 3], [f32; 3])>,
	misses: u8,
	/// The game did not keep the writes: the stick path for the rest of the session.
	off: bool,
	logged: bool,
}

impl Fp {
	/// Before a field: may the mouse write the look's angles this field? Judges the last field's write (module doc).
	pub fn ready(&mut self, ram: &[u8]) -> bool {
		let on = active(ram);
		let (wrote, wrote_dir) = (self.wrote.take(), self.wrote_dir.take());
		if on {
			let kept = match (world(ram), wrote, wrote_dir) {
				(None, Some((old, w)), _) if wrap(w - old).abs() > JUDGE => rf(ram, YAW).map(|now| wrap(now - w).abs() < wrap(now - old).abs()),
				(Some((now, _)), _, Some((old, w))) if far(w, old) > JUDGE => Some(far(now, w) < far(now, old)),
				_ => None,
			};
			if let Some(kept) = kept {
				self.misses = if kept { 0 } else { self.misses + 1 };
				if self.misses >= MISSES && !self.off {
					self.off = true;
					eprintln!("rac3: mouse: the first-person look did not keep the mouse's angles: the right stick takes the mouse");
				}
			}
		}
		STICK_LOOK.store(on && self.off, Ordering::Relaxed);
		on && !self.off
	}

	/// Turns the look by `yaw` radians (+ = right) and `pitch` (+ = the view down); nothing is written for 0 / 0.
	/// [b20 C] Returns the late look's facts of the field (the turn written, the pitch room left inside the stops).
	pub fn turn(&mut self, mem: &mut ee_oracle::mem::Mem, yaw: f32, pitch: f32) -> crate::late_look::Field {
		let yaw = if yaw.is_finite() { yaw } else { 0.0 };
		let pitch = if pitch.is_finite() { pitch } else { 0.0 };
		let k = crate::mouse_look::per_count();
		if let Some((d, up)) = world(&mem.ram) {
			return self.turn_dir(mem, d, up, yaw, pitch, k);
		}
		let none = crate::late_look::Field { yaw: 0.0, pitch: 0.0, k, room: [0.0; 2], pivot: crate::late_look::Pivot::Eye };
		let (Some(y), Some(p)) = (rf(&mem.ram, YAW), rf(&mem.ram, PITCH)) else { return none };
		let mut out = crate::late_look::Field { yaw: -yaw, ..none };
		if yaw != 0.0 {
			let w = wrap(y - yaw);
			mem.wr32(YAW as u32, w.to_bits());
			self.wrote = Some((y, w));
		}
		if pitch != 0.0 {
			let (lo, hi) = stops(&mem.ram);
			// A pitch the game holds outside its stops is never pushed further out.
			let w = pitch_after(p, pitch, (lo, hi));
			if w != p {
				mem.wr32(PITCH as u32, w.to_bits());
			}
			out.pitch = w - p;
		}
		let (lo, hi) = stops(&mem.ram);
		let now = p + out.pitch;
		out.room = pitch_room(now, (lo, hi));
		self.log(yaw != 0.0 || pitch != 0.0, "");
		out
	}

	/// `turn` for a hero on tilted ground: the world direction turned about his up axis, then up / down inside the stops.
	fn turn_dir(&mut self, mem: &mut ee_oracle::mem::Mem, d: [f32; 3], up: [f32; 3], yaw: f32, pitch: f32, k: [f32; 2]) -> crate::late_look::Field {
		let (lo, hi) = stops(&mem.ram);
		let p = pitch_of(d, up);
		let dp = if pitch != 0.0 { pitch_after(p, pitch, (lo, hi)) - p } else { 0.0 };
		let mut out = crate::late_look::Field { yaw: 0.0, pitch: 0.0, k, room: pitch_room(p, (lo, hi)), pivot: crate::late_look::Pivot::EyeUp { up } };
		if yaw == 0.0 && dp == 0.0 {
			return out;
		}
		let Some(([w, ..], now)) = turn_view(d, up, p, -yaw, dp, std::f32::consts::PI) else { return out };
		for (i, x) in w.iter().enumerate() {
			mem.wr32((DIR + 4 * i) as u32, x.to_bits());
		}
		self.wrote_dir = Some((d, w));
		(out.yaw, out.pitch, out.room) = (-yaw, now - p, pitch_room(now, (lo, hi)));
		self.log(true, " (tilted ground)");
		out
	}

	fn log(&mut self, turned: bool, how: &str) {
		if turned && !self.logged {
			self.logged = true;
			eprintln!("rac3: mouse: first-person look turned directly{how}");
		}
	}
}

/// How far two directions are apart.
fn far(a: [f32; 3], b: [f32; 3]) -> f32 {
	(0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>().sqrt()
}

#[cfg(test)]
mod tests {
	use super::*;

	fn wf(mem: &mut ee_oracle::mem::Mem, a: usize, v: f32) {
		mem.wr32(a as u32, v.to_bits());
	}

	/// The look as run k2_l1a left it on level 1.
	fn look() -> ee_oracle::mem::Mem {
		let mut mem = ee_oracle::mem::Mem::new();
		mem.wr32(MODE as u32, FIRST_PERSON);
		wf(&mut mem, YAW, 1.5708);
		wf(&mut mem, PITCH, 0.1073);
		wf(&mut mem, PITCH_MAX, 1.5533);
		wf(&mut mem, PITCH_MIN, -1.0472);
		mem
	}

	#[test]
	fn the_look_is_the_mode_word_0xb_only() {
		let mut mem = look();
		assert!(active(&mem.ram));
		mem.wr32(MODE as u32, 1);
		assert!(!active(&mem.ram));
		let mut f = Fp::default();
		assert!(!f.ready(&mem.ram));
	}

	#[test]
	fn mouse_right_lowers_the_yaw_and_mouse_down_raises_the_pitch_within_the_stops() {
		let mut mem = look();
		let mut f = Fp::default();
		assert!(f.ready(&mem.ram));
		f.turn(&mut mem, 0.4, 0.2);
		assert!((rf(&mem.ram, YAW).unwrap() - 1.1708).abs() < 1e-5);
		assert!((rf(&mem.ram, PITCH).unwrap() - 0.3073).abs() < 1e-5);
		f.turn(&mut mem, 0.0, 5.0);
		assert_eq!(rf(&mem.ram, PITCH), Some(1.5533));
		f.turn(&mut mem, 0.0, -9.0);
		assert_eq!(rf(&mem.ram, PITCH), Some(-1.0472));
		// Past -pi the yaw wraps round.
		wf(&mut mem, YAW, -3.1);
		f.turn(&mut mem, 0.1, 0.0);
		assert!((rf(&mem.ram, YAW).unwrap() - (2.0 * std::f32::consts::PI - 3.2)).abs() < 1e-4);
	}

	/// Save d0121's look: the hero upside down on the moon, mode 9.
	#[test]
	fn on_tilted_ground_the_world_direction_turns_about_the_heros_up_axis() {
		let mut mem = look();
		mem.wr32(MODE as u32, 9);
		mem.wr32(FRAME as u32, 0x1a_6060);
		let up = unit([-0.70856f32, 0.16598, -0.68585]).unwrap();
		for i in 0..3 {
			wf(&mut mem, DIR + 4 * i, [-0.57136, 0.40315, 0.71485][i]);
			wf(&mut mem, 0x1a_6080 + 4 * i, up[i]);
		}
		let left = [0.39522f32, 0.89854, -0.19085];
		let mut f = Fp::default();
		assert!(f.ready(&mem.ram));
		let (d0, _) = world(&mem.ram).unwrap();
		let out = f.turn(&mut mem, 0.2, 0.1);
		let (d1, _) = world(&mem.ram).unwrap();
		let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
		assert!((pitch_of(d1, up) - pitch_of(d0, up) - 0.1).abs() < 1e-4, "mouse down = the view down");
		assert!(dot(d1, left) < -0.15, "mouse right = away from the left side");
		assert!((out.yaw + 0.2).abs() < 1e-6 && (out.pitch - 0.1).abs() < 1e-4);
		assert_eq!(rf(&mem.ram, YAW), Some(1.5708), "the angle words stay the game's");
		assert!(f.ready(&mem.ram) && f.misses == 0);
		f.turn(&mut mem, 0.0, -9.0);
		assert!((pitch_of(world(&mem.ram).unwrap().0, up) + 1.0472).abs() < 1e-3);
	}

	#[test]
	fn an_untouched_mouse_writes_nothing() {
		let mut mem = look();
		let before = mem.ram.to_vec();
		let mut f = Fp::default();
		assert!(f.ready(&mem.ram));
		f.turn(&mut mem, 0.0, 0.0);
		assert!(mem.ram[..] == before[..]);
	}

	#[test]
	fn writes_the_game_does_not_keep_hand_the_look_to_the_stick() {
		let mut mem = look();
		let mut f = Fp::default();
		for k in 0..MISSES {
			assert!(f.ready(&mem.ram), "try {k}");
			assert!(!stick_look_of(&f));
			f.turn(&mut mem, 0.3, 0.0);
			// The game puts its own yaw back.
			wf(&mut mem, YAW, 1.5708);
		}
		assert!(!f.ready(&mem.ram));
		assert!(stick_look_of(&f));
		// A kept write resets the count.
		let (mut mem, mut f) = (look(), Fp::default());
		for _ in 0..5 {
			assert!(f.ready(&mem.ram));
			f.turn(&mut mem, 0.3, 0.0);
			let y = rf(&mem.ram, YAW).unwrap();
			wf(&mut mem, YAW, y - 0.002);
		}
		assert!(f.ready(&mem.ram));
	}

	fn stick_look_of(f: &Fp) -> bool {
		f.off
	}
}
