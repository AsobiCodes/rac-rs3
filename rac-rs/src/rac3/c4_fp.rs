//! [PC] [b29 C4] First-person look toggle: the look key (L1, pad bit 0x4; C by default) pressed once holds L1 for the game, pressed
//! again lets go (row `fptoggle`, `c4_rows.rs`). Retail: L1 held = the look (camera mode word 0x1a6200 = 0xb [C: our notes]); the
//! mouse already turns it (`mouse_fp.rs`). The latch drops when the game is frozen (pause, vendor) or the camera mode is neither the
//! follow camera nor the look (0xb) (a cutscene). Row off: the pad bits pass untouched.
//! [b35 CAM4] STILL NOT NATIVE (a held pad bit): the look is the hero's state 0x2b / 0x2c (the look handler enters it with 0x4130d0 and
//! leaves it with 0x4130c0, look struct 0x1a6120, level 1); the first-person MODE byte 0x1439f4 + SET_VIEW tried in build 35 is NOT the
//! look (run cam4a_fp: the picture stayed third person, "off" left the look flag set).
const L1: u16 = 0x4;
use crate::camera_mode::FLAGS as MODE;

#[derive(Default)]
pub struct Fp {
	latched: bool,
	was: bool,
}

/// The mode word of RAM.
fn mode(ram: &[u8]) -> Option<u32> {
	ram.get(MODE..MODE + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()))
}

impl Fp {
	/// `pb` = this field's pad buttons (with the L1 of the key / pad); the buttons the game gets.
	pub fn field(&mut self, on: bool, ram: &[u8], frozen: bool, pb: u16) -> u16 {
		let down = pb & L1 != 0;
		let ok = !frozen && (crate::camera_mode::follow(ram) || mode(ram) == Some(0xb) || crate::mouse_fp::active(ram)
			|| (self.latched && crate::camera_mode::entering_look(ram)));
		if !on || !ok {
			self.latched = false;
			self.was = down;
			return pb;
		}
		if down && !self.was {
			self.latched = !self.latched;
		}
		self.was = down;
		if self.latched {
			pb | L1
		} else {
			pb & !L1
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn ram(m: u32) -> Vec<u8> {
		let mut r = vec![0u8; 0x1a_7000];
		r[MODE..MODE + 4].copy_from_slice(&m.to_le_bytes());
		r
	}

	#[test]
	fn one_press_holds_the_look_and_the_next_press_ends_it() {
		let (mut f, r) = (Fp::default(), ram(1));
		assert_eq!(f.field(true, &r, false, 0), 0);
		assert_eq!(f.field(true, &r, false, L1), L1);
		assert_eq!(f.field(true, &r, false, 0), L1, "held after the key is up");
		assert_eq!(f.field(true, &r, false, 0x40), L1 | 0x40);
		assert_eq!(f.field(true, &r, false, L1), 0, "the second press ends it");
		assert_eq!(f.field(true, &r, false, 0), 0);
	}

	#[test]
	fn can_toggle_again_after_the_first_look() {
		let mut f = Fp::default();
		for start in [1, 3, 3] {
			assert_eq!(f.field(true, &ram(start), false, L1), L1);
			assert_eq!(f.field(true, &ram(0xb), false, 0), L1);
			assert_eq!(f.field(true, &ram(0xb), false, L1), 0);
			assert_eq!(f.field(true, &ram(3), false, 0), 0);
		}
	}

	fn view(flags: u8, id: u8) -> Vec<u8> {
		let mut r = ram(flags as u32);
		r.resize(0x1a_71a8, 0);
		r[0x1a_6290] = id;
		if id == 2 { r[0x1a_71a4] = 0x1d; }
		r
	}

	#[test]
	fn a_tap_survives_the_transition_and_the_next_tap_releases() {
		let mut f = Fp::default();
		let intermediate = view(3, 2);
		assert!(!crate::camera_mode::follow(&intermediate));
		for start in [1, 3] {
			assert_eq!(f.field(true, &view(start, 0), false, L1), L1);
			assert_eq!(f.field(true, &view(3, 0), false, 0), L1);
			assert_eq!(f.field(true, &intermediate, false, 0), L1);
			assert_eq!(f.field(true, &view(11, 2), false, 0), L1);
			assert_eq!(f.field(true, &view(11, 2), false, L1), 0);
			assert_eq!(f.field(true, &view(3, 0), false, 0), 0);
		}
	}

	#[test]
	fn only_an_active_latch_can_cross_a_gameplay_look_transition() {
		let mut f = Fp::default();
		let mut change = view(3, 2);
		assert_eq!(f.field(true, &change, false, L1), L1);
		assert_eq!(f.field(true, &change, false, 0), 0);
		let back = view(3, 0);
		assert_eq!(f.field(true, &back, false, L1), L1);
		change[0x1a_71a4] = 0;
		assert_eq!(f.field(true, &change, false, 0), 0);
		assert_eq!(f.field(true, &back, false, L1), L1);
		change[0x1a_71a4] = 0x1d;
		change[0x1a_30b0] = 42;
		assert_eq!(f.field(true, &change, false, 0), 0);
		assert_eq!(f.field(true, &back, false, 0), 0);
		assert_eq!(f.field(true, &back, false, L1), L1);
		assert_eq!(f.field(true, &view(7, 2), false, 0), 0);
		assert_eq!(f.field(true, &back, false, 0), 0);
	}

	#[test]
	fn off_frozen_or_a_cutscene_leave_the_pad_alone() {
		let mut f = Fp::default();
		assert_eq!(f.field(false, &ram(1), false, L1), L1);
		assert_eq!(f.field(true, &ram(1), false, 0), 0);
		assert_eq!(f.field(true, &ram(1), false, L1), L1);
		assert_eq!(f.field(true, &ram(1), true, 0), 0, "frozen drops the latch");
		let mut cut = ram(3);
		cut[0x1a_30b0] = 42;
		assert_eq!(f.field(true, &cut, false, L1), L1, "cutscene: untouched");
		assert_eq!(f.field(true, &ram(1), false, 0), 0);
	}
}
