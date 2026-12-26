//! Retail can leave the L1 bit set indefinitely after returning from look.
//! Both camera dispatch and the class-0 callback must agree on who consumes input.
use crate::mouse_turn::rd32;

pub(crate) const FLAGS: usize = 0x1a_6200;
const VIEW: usize = 0x1a_6290;

/// The vehicle update sets the player's state to 0x31 and publishes
/// its moby at player + 0x19e0. The ordinary view flags can still be 1.
/// PAL level 26 ship at 0x3522dc and level 4 turret at 0x3d1a88.
pub(crate) fn mounted_aim(ram: &[u8]) -> bool {
	if rd32(ram,0x1a_71a4) != Some(0x31) { return false; }
	let Some(actor) = rd32(ram,0x1a_65c0).filter(|p| (0x10_0000..0x200_0000).contains(p) && p & 15 == 0) else {
		return false;
	};
	matches!(rd32(ram,actor as usize + 0xa8).map(|w| w >> 16), Some(0x107e | 0x1ad5))
}

/// The giant uses a game-controlled target more than six metres above the
/// feet. The normal PC walk camera orbits at 0.9 m. Keep the tall orbit's
/// own aim, collision and changes of range, with the Classic mouse controls.
pub(crate) fn pc_orbit(ram: &[u8]) -> bool {
	if !crate::opt_rows_cam_mode::pc_follow() { return false; }
	let class = rd32(ram, 0x1a_71a0)
		.filter(|p| (0x10_0000..0x200_0000).contains(p) && p & 15 == 0)
		.and_then(|p| rd32(ram, p as usize + 0xa8)).map(|pair| pair >> 16);
	class != Some(0x27d)
}

pub(crate) fn follow(ram: &[u8]) -> bool {
	if mounted_aim(ram) { return false; }
	match rd32(ram, FLAGS) {
		Some(1) => true,
		// q48 and q49, including after reload. Only accept the released,
		// third-person view. A look (0xb) also has both low bits set.
		Some(3) => rd32(ram, VIEW) == Some(0) && !crate::omni_bind::cutscene(ram),
		_ => false,
	}
}

/// [061 XH2] The game's own second control mode ("Camera mode" on its Controls / Camera page): he always strafes, a sight stands in the
/// middle and the shots go to it. [C: 0x4ebe98] Its buttons differ: L2 looks, R2 crouches, L1 jumps too; not while byte 0x1a71c4 is set.
const LOCKED: usize = 0x14_39f4;
const PLAIN_PAD: usize = 0x1a_71c4;

fn lock_mode(ram: &[u8]) -> bool {
	ram.get(LOCKED).is_some_and(|&b| b != 0) && rac_engine::devtune::f32("lock_mouse", 1.0) != 0.0
}

/// The game runs its lock-strafe view (1) or the look out of it (2): both take their angles from the first-person words.
pub(crate) fn strafe_mode(ram: &[u8]) -> bool {
	lock_mode(ram) && matches!(rd32(ram, VIEW), Some(1 | 2)) && !mounted_aim(ram) && !crate::omni_bind::cutscene(ram)
		&& crate::situation::of(ram) == rac_engine::input::kbm::Sit::Foot
}

/// The lock-strafe view itself, its camera behind him (view 2 = the look: the eye is the camera).
pub(crate) fn behind(ram: &[u8]) -> bool {
	strafe_mode(ram) && rd32(ram, VIEW) == Some(1)
}

/// Ratchet walks under the player's hand: the follow camera or the lock-strafe view (weapon keys, wheel, quick pick).
pub(crate) fn walk(ram: &[u8]) -> bool {
	follow(ram) || strafe_mode(ram)
}

static KEYS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Game thread, each field: do the keyboard's look / crouch / strafe buttons need the second mode's places (`keys`)?
pub(crate) fn note_keys(ram: &[u8]) -> bool {
	let on = lock_mode(ram) && ram.get(PLAIN_PAD) == Some(&0) && !mounted_aim(ram) && !crate::omni_bind::cutscene(ram)
		&& crate::situation::of(ram) == rac_engine::input::kbm::Sit::Foot;
	KEYS.store(on, std::sync::atomic::Ordering::Relaxed);
	on
}

/// The keyboard's and mouse's buttons in the second mode: look L1 -> L2, crouch R1 -> R2; the strafe buttons do nothing (he always
/// strafes; R2 would crouch). A gamepad keeps the game's own layout.
pub(crate) fn keys(b: u16) -> u16 {
	if KEYS.load(std::sync::atomic::Ordering::Relaxed) { moved(b) } else { b }
}

fn moved(b: u16) -> u16 {
	(b & !0xf) | ((b & 0x4) >> 2) | ((b & 0x8) >> 2)
}

/// During the L1 transition the view changes before the first-person bit
/// is set. Only an existing look latch can bridge this intermediate state.
pub(crate) fn entering_look(ram: &[u8]) -> bool {
	rd32(ram, FLAGS) == Some(3) && rd32(ram, VIEW) == Some(2)
		&& rd32(ram, 0x1a_71a4) == Some(0x1d) && !crate::omni_bind::cutscene(ram)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn follow_after_look_requires_a_returned_gameplay_view() {
		let mut r = vec![0u8; VIEW + 4];
		for (flags, yes) in [(1, true), (11, false), (3, true), (0, false), (7, false), (3, true)] {
			r[FLAGS] = flags;
			assert_eq!(follow(&r), yes);
		}
		assert!(!follow(&r[..VIEW]));
		r[VIEW] = 1;
		assert!(!follow(&r));
		r[VIEW] = 2;
		assert!(!follow(&r));
		r[VIEW] = 0;
		r[0x1a_30b0..0x1a_30b4].copy_from_slice(&358u32.to_le_bytes());
		assert!(!follow(&r));
	}

	#[test]
	fn the_lock_strafe_mode_walks_and_moves_the_keyboards_buttons() {
		let mut r = vec![0u8; 0x200100];
		r[VIEW] = 1;
		assert!(!walk(&r));
		r[LOCKED] = 1;
		assert!(strafe_mode(&r) && walk(&r) && !follow(&r));
		r[VIEW] = 0;
		assert!(!strafe_mode(&r));
		assert_eq!([0x4, 0x8, 0x2, 0x1, 0x46, 0x90].map(moved), [0x1, 0x2, 0, 0, 0x41, 0x90]);
	}

	#[test]
	fn only_the_controlled_turret_and_ship_leave_follow() {
		let mut r = vec![0u8; 0x200100];
		r[FLAGS] = 1;
		let mount = |r:&mut [u8],ptr:u32|r[0x1a65c0..0x1a65c4].copy_from_slice(&ptr.to_le_bytes());
		for class in [0x1ad5u16,0x107e] {
			r[0x2000aa..0x2000ac].copy_from_slice(&class.to_le_bytes());
			mount(&mut r,0x200000);
			r[0x1a71a4] = 0;
			assert!(follow(&r));
			r[0x1a71a4] = 0x31;
			assert!(mounted_aim(&r));
			assert!(!follow(&r));
			assert!(!mounted_aim(&r[..0x2000aa]));
			for p in [0,0x200001,0x201000,u32::MAX] {
				mount(&mut r,p);
				assert!(follow(&r));
			}
		}
		mount(&mut r,0x200000);
		r[0x2000aa] = 0;
		assert!(follow(&r));
	}

	#[test]
	fn captured_hovership_has_ordinary_flags_but_owns_aim() {
		let Some(path) = std::env::var_os("RAC3_CAPTURE_HOVER") else { return };
		let r = std::fs::read(path).unwrap();
		assert_eq!(rd32(&r, FLAGS),Some(1));
		assert!(mounted_aim(&r));
		assert!(!follow(&r));
	}

	#[test]
	fn saved_return_from_look_keeps_the_live_camera_and_ring() {
		for slot in [47, 48, 49] {
			let Some(r) = crate::states::player_ram(slot) else { continue };
			assert_eq!(rd32(&r, FLAGS), Some(if slot == 47 { 1 } else { 3 }));
			assert!(follow(&r));
			if slot > 47 {
				assert_eq!(crate::mouse_turn::Turn::default().ready(&r), Some(0x1e5650));
				assert!(crate::mouse_qs::open(&r, crate::mouse_qs::TRIANGLE, false));
			}
		}
	}
}
