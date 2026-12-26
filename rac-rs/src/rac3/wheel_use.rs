//! [PC] [062] A press that USES something is not the weapon wheel. Triangle is both on the PS2: the prompt in reach takes the press in the
//! same field (interact.rs: "claimed AND newly pressed"), the ring comes only about 8 fields after a press nobody took (quick_pick.rs).
//! Our wheel shows from the first field on, so using a vehicle, a vendor, a lift flashed it. `RAC_TUNE wheel_use` (0 = as before).
//!
//! So: a press made while a prompt wants Triangle, made with the Interact key, or made in a ride (getting out) is not ours: no wheel, no
//! pointer, the mouse keeps the camera, until the game itself has its ring up. Any other press opens the wheel in its first field, as before.
use crate::pause_root::rd;
use std::sync::atomic::{AtomicBool, Ordering};

const TRIANGLE: u16 = crate::mouse_qs::TRIANGLE;
/// The game's own stage word: 3 = the ring is up (quick_pick.rs).
const STAGE: u32 = 0x1d_6a40;
/// Fields a sign of use stays good: the window reads the keys against the offer of a field before, the pad arrives a field later.
const KEEP: u8 = 3;

pub fn on() -> bool {
	rac_engine::devtune::f32("wheel_use", 1.0) > 0.5
}

/// The Interact key gave Triangle in a key poll (window, scripted keys) since the last field.
static KEY: AtomicBool = AtomicBool::new(false);
pub fn note_key(bit: u16) {
	if bit & TRIANGLE != 0 {
		KEY.store(true, Ordering::Relaxed);
	}
}

#[derive(Default)]
pub struct Use {
	/// Fields the last sign of use still counts.
	sign: u8,
	down: bool,
	/// This press belongs to what is used.
	taken: bool,
}

impl Use {
	/// Every field: does the Triangle press of now belong to something else than the wheel?
	pub fn field(&mut self, ram: &[u8], buttons: u16) -> bool {
		let (offer, riding) = crate::interact::wants(TRIANGLE);
		let key = KEY.swap(false, Ordering::Relaxed);
		let ring = rd(ram, STAGE) == Some(3);
		on() && self.step(offer || riding || key, ring, buttons & TRIANGLE != 0)
	}

	fn step(&mut self, sign: bool, ring: bool, down: bool) -> bool {
		self.sign = if sign { KEEP } else { self.sign.saturating_sub(1) };
		let new = down && !std::mem::replace(&mut self.down, down);
		if new {
			self.taken = self.sign > 0;
			if self.taken && crate::pick_item::log_on() {
				eprintln!("rac3: weapon wheel: this press uses something, no wheel");
			}
		} else if !down || ring {
			self.taken = false; // let go, or nobody took it and the game opened its ring
		}
		self.taken
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_press_at_a_prompt_shows_no_wheel_until_the_game_has_its_own() {
		let mut u = Use::default();
		assert!(!u.step(true, false, false));
		assert!(u.step(true, false, true));
		assert!(u.step(false, false, true) && u.step(false, false, true), "the prompt is gone, the press is still its own");
		assert!(!u.step(false, true, true), "the game's ring");
		assert!(!u.step(false, false, true), "and it stays ours");
	}

	#[test]
	fn any_other_press_opens_at_once() {
		let mut u = Use::default();
		assert!(!u.step(false, false, true));
		assert!(!u.step(true, false, true), "walking to a prompt with the wheel up");
		u.step(true, false, false);
		for _ in 0..KEEP {
			u.step(false, false, false);
		}
		assert!(!u.step(false, false, true));
	}
}
