//! [PC] R&C3's underwater look (build 17 item 9): NOT AVAILABLE. R&C2's `rac2/under.rs` feeds the engine (`Gpu::under_flag`) a game
//! word that is 1 while the camera is under water, found by its reader's code (`lui; addiu sp,-0x10; lw; beqz; sd ra`).
//! Three tries to find R&C3's twin, all negative:
//! 1. That reader prologue in the RAM of states of levels 1, 35 and 29: exactly one hit per state, at 0x4e0cb0 /
//!    0x4aeeb0 / 0x4ec400 (the overlay moves it), always reading boot-data word 0x1a6634 (level independent, 0 in all three).
//! 2. Its disassembly (`our own tool`): `if (*0x1a6634) call 0x4b1778`, and 0x4b1778 sets a once-only halfword at 0x1a6fb2 and queues a
//!    deferred call: a one-shot hook, not a water state, no fog swap. Nothing else in RAM reads 0x1a6634 [C: lui 0x1a scan, 0x100000
//!    ..0x500000].
//! 3. R&C3 has no swim state in its notes (RC3_STATUS / rac3 notes: no mention), and the one underwater level (33, Qwark vid-comic
//!    sea floor) has no state on this machine, so no hero state word could be read there.
//! [?] Level 33 is where an underwater flag would show; a state of it (or a travel run) is what a next attempt needs. Until then the
//! flag is false and the engine's underwater look never draws (the PS2 picture stays); the launcher key `underwater` has no effect.

/// The camera is under water: never, until the flag is found.
pub fn camera_under(_ram: &[u8], _level: i32) -> bool {
	false
}

/// The word the R&C2 reader prologue found in R&C3 is NOT a water flag (see the module doc); kept for the notes and the test.
pub const NOT_A_WATER_FLAG: u32 = 0x1a_6634;

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn no_flag_no_underwater() {
		let mut ram = vec![0u8; 0x20_0000];
		ram[NOT_A_WATER_FLAG as usize] = 1;
		assert!(!camera_under(&ram, 33));
	}
}
