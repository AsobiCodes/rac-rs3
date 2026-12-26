//! [PC] [b33 OM2] OpenRAC "Lock Strafe" for R&C3, behind the row "Lock Strafe" (default Off = nothing touched): the strafe stays on without
//! holding the strafe button. R&C3's strafe is held with L2 or R2 [C, RAM dumps `./om2` l2 / r2 against base, state l1_2640, pad feed
//! holding L2 (0x1) / R2 (0x2) / L1 / R1 from field 150]: word 0x1a6014 goes 0 -> 1 for L2 and for R2 only (L1 gives the look camera word
//! 0x1a6200 = 0xb, R1 other words). So the lock holds L2 on the pad while the game is in play: the follow camera, not
//! frozen (pause / vendor), not a cutscene (word 0x1a30b0, omni_bind.rs) and the level loaded. Pressing the real button changes nothing.
//! `RAC3_LOCKSTRAFE=1` forces it on for runs.
pub const KEY: &str = "lockstrafe";
const L2: u16 = 0x1;
#[cfg(test)]
use crate::camera_mode::FLAGS as CAM_MODE;
const LEVEL: usize = 0x1d_545c;

pub fn on(o: &rac_engine::pcopts::PcOptions) -> bool {
	std::env::var_os("RAC3_LOCKSTRAFE").is_some_and(|v| v != "0") || o.extra_get(KEY).is_some_and(|v| v.trim().eq_ignore_ascii_case("on"))
}

fn rd(ram: &[u8], a: usize) -> Option<u32> {
	ram.get(a..a + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// The buttons the game gets: `pb` plus L2 while the lock applies.
pub fn field(on: bool, ram: &[u8], frozen: bool, pb: u16) -> u16 {
	let play = crate::camera_mode::follow(ram) && rd(ram, LEVEL).is_some_and(|l| l != 0 && l < 64) && !crate::omni_bind::cutscene(ram);
	if on && play && !frozen && !crate::pause_root::paused() {
		pb | L2
	} else {
		pb
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn ram(cam: u32, level: u32, cut: u32) -> Vec<u8> {
		let mut r = vec![0u8; 0x40_0000];
		r[CAM_MODE..CAM_MODE + 4].copy_from_slice(&cam.to_le_bytes());
		r[LEVEL..LEVEL + 4].copy_from_slice(&level.to_le_bytes());
		r[0x1a_30b0..0x1a_30b4].copy_from_slice(&cut.to_le_bytes());
		r
	}

	#[test]
	fn l2_is_added_only_in_play_and_only_when_on() {
		assert_eq!(field(true, &ram(1, 1, 716), false, 0x40), 0x41);
		assert_eq!(field(false, &ram(1, 1, 716), false, 0x40), 0x40, "off");
		assert_eq!(field(true, &ram(1, 1, 716), true, 0), 0, "frozen");
		assert_eq!(field(true, &ram(1, 1, 358), false, 0), 0, "cutscene");
		assert_eq!(field(true, &ram(0xb, 1, 716), false, 0), 0, "look camera");
		assert_eq!(field(true, &ram(1, 0, 716), false, 0), 0, "no level");
	}
}
