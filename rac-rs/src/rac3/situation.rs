//! [b159 CONTROLS2] Which controls the game listens to now: on foot, in a vehicle, in a turret, Clank or Giant Clank (our notes section 2).
//!
//! Retail [C, state census of 326 quick saves, vehicle code of level 1]: the hero state word 0x31 = "in something", and the word at
//! player + 0x19e0 names the object: class 0x1a17 Turboslider, 0x107e Hovership, 0x1ad5 turret. The controlled body's class
//! (player + 0x25c0) is 0x57 Clank, 0x27d Giant Clank, 0x1a4e his helper robot, 0x1363 Qwark.
//! State and object are tested together: the object word can outlive the ride.
use crate::mouse_turn::rd32;
use rac_engine::input::kbm::Sit;

const STATE: usize = 0x1a_71a4;
const BODY: usize = 0x1a_71a0;
const RIDE: usize = 0x1a_65c0;
const IN_RIDE: u32 = 0x31;

fn class(ram: &[u8], word: usize) -> Option<u32> {
	let p = rd32(ram, word).filter(|p| (0x10_0000..0x200_0000).contains(p) && p & 15 == 0)?;
	rd32(ram, p as usize + 0xa8).map(|w| w >> 16)
}

/// Anything not known is on foot (the design's rule). Menus come before this (menu_keys.rs).
pub fn of(ram: &[u8]) -> Sit {
	if rd32(ram, STATE) == Some(IN_RIDE) {
		match class(ram, RIDE) {
			Some(0x1a17) => return Sit::Drive,
			Some(0x107e) => return Sit::Fly,
			Some(0x1ad5) => return Sit::Turret,
			_ => {}
		}
	}
	match class(ram, BODY) {
		Some(0x27d) => Sit::Giant,
		Some(0x57 | 0x1a4e) => Sit::Clank,
		_ => Sit::Foot,
	}
}

/// In a vehicle or a turret: Triangle gets out of all three [C].
pub fn riding(s: Sit) -> bool {
	matches!(s, Sit::Drive | Sit::Fly | Sit::Turret)
}

#[cfg(test)]
mod tests {
	use super::*;

	fn ram(state: u32, body: u32, ride: Option<u32>) -> Vec<u8> {
		let mut m = vec![0u8; 0x100_0000];
		let mut wr = |a: usize, v: u32| m[a..a + 4].copy_from_slice(&v.to_le_bytes());
		wr(STATE, state);
		wr(BODY, 0x80_0000);
		wr(0x80_00a8, body << 16);
		if let Some(c) = ride {
			wr(RIDE, 0x80_0100);
			wr(0x80_01a8, c << 16);
		}
		m
	}

	#[test]
	fn the_ride_counts_only_in_the_ride_state() {
		for (c, now) in [(0x1a17, Sit::Drive), (0x107e, Sit::Fly), (0x1ad5, Sit::Turret), (0x123, Sit::Foot)] {
			assert!(of(&ram(0x31, 0, Some(c))) == now, "{c:#x}");
			assert!(of(&ram(0, 0, Some(c))) == Sit::Foot, "{c:#x} left");
		}
		assert!(of(&ram(0x31, 0, None)) == Sit::Foot, "a passenger");
	}

	#[test]
	fn the_body_tells_clank_and_giant_clank() {
		for (c, now) in [(0x57, Sit::Clank), (0x1a4e, Sit::Clank), (0x27d, Sit::Giant), (0x1363, Sit::Foot), (0, Sit::Foot)] {
			assert!(of(&ram(0x3f, c, None)) == now, "{c:#x}");
		}
	}
}
