//! [PC] [b20 K] Weapon keys for R&C3: keys 1..8 pick Quick Select ring 1's cells, the mouse wheel the next / previous filled cell,
//! one key the weapon held before. [b159 CONTROLS2] The hand that plays them on the pad is the engine's now (`kbm::weapons`); this file
//! gives R&C3's words and timing.
//!
//! Holding Triangle opens the ring, the LEFT stick picks a cell, releasing Triangle equips
//! it (also when the stick came back to the centre before). The ring only takes the stick after it has been up a while, and no
//! lasting word says that it is open. "In hand" matches a cell when the ids are equal or the hand is one of the cell's linked
//! records (arsenal.rs).
use rac_engine::input::kbm::weapons::{self, Ring, Timing, WeaponKeys};
use rac_engine::input::kbm::opts;

/// [C] The item in hand and Quick Select ring 1 (boot data, the same on every level [I]).
pub const IN_HAND: usize = 0x1d_4c40;
pub const RING1: usize = 0x1d_4c60;
/// [C] Ammo, one u32 per item (ammo_max.rs).
const AMMO: usize = 0x14_27f0;
const TRIANGLE: u16 = 0x10;

/// [C runs k20_t1 / tC equip, k20_q1..q3 / t2 / t3 / t4 / tA / tB / tD do not] The ring takes the stick about 10 fields after the
/// press, and about 27 fields after it while Ratchet is busy [C f21_kd_b20], hence three pushes 10 fields apart. The hand shows
/// the pick 3..20 fields after the release [C f21_kw_b20]; a pick not in hand after `settle` is played once more.
const TIMING: Timing = Timing { first: 11, push: 5, gap: 5, pulses: 3, tail: 1, rest: 3, settle: 25, retries: 1 };

/// Window, every poll: the PC action bits held by keys / buttons (the wheel's notches come through `notch`).
pub fn keys(pc: u32) {
	weapons::keys(pc);
}

/// Window: one wheel notch.
pub fn notch(up: bool) {
	weapons::notch(up);
}

fn rd(ram: &[u8], a: usize) -> u32 {
	ram.get(a..a + 4).map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap()))
}

/// Ring 1's 8 item ids.
pub fn ring(ram: &[u8]) -> [u32; 8] {
	std::array::from_fn(|i| rd(ram, RING1 + 4 * i))
}

/// Whether `hand` is the weapon of a cell holding `cell` (equal or an upgrade in the same family).
pub fn same(hand: u32, cell: u32) -> bool {
	crate::arsenal::same(hand, cell)
}

/// The cells next / previous may stop at: filled ones. `empty` = the items known to be out of ammo.
fn usable(cells: &[u32; 8], empty: &[u32]) -> u8 {
	(0..8).filter(|&c| cells[c] != 0 && !empty.iter().any(|&i| same(i, cells[c]))).fold(0, |m, c| m | 1 << c)
}

/// The game thread's side (game.rs, before `set_pad`).
#[derive(Default)]
pub struct Keys {
	hand: WeaponKeys,
	/// Items without ammo (only looked up while "skip empty weapons" is on, once in 25 fields).
	empty: Vec<u32>,
	/// [062] What the wheel or a key picked, until Ratchet holds it.
	hands: crate::pick_item::Hands,
}

impl Keys {
	fn look(&mut self, ram: &[u8], field: u64) {
		if !opts::skip_empty() {
			self.empty.clear();
		} else if field % 25 == 0 {
			self.empty = crate::ammo_max::capacities(ram, field).into_iter().filter(|&(i, cap)| cap > 0 && rd(ram, AMMO + 4 * i as usize) == 0).map(|(i, _)| i).collect();
		}
	}
}

/// One field: `pb` / `ps` are the pad the game is about to get; a running pick holds Triangle and owns the left stick.
/// The camera and the picker already share the same sampled buttons for this field.
pub fn step(k: &mut Keys, ram: &mut [u8], field: u64, frozen: bool, pb: &mut u16, ps: &mut [u8; 4]) {
	let frozen = frozen || crate::menu_keys::paused();
	k.look(ram, field);
	let cells = ring(ram);
	let view = if crate::quick_pick::on() { crate::quick_pick::view(ram) } else { None };
	let on_foot = crate::situation::of(ram) == rac_engine::input::kbm::Sit::Foot;
	let r = Ring {
		cells,
		hand: rd(ram, IN_HAND),
		last: None,
		usable: usable(&cells, &k.empty),
		play: on_foot && crate::camera_mode::walk(ram) && *pb & TRIANGLE == 0,
		open: None,
	};
	if let Some(v) = view {
		// [062] The item goes to the game itself: no Triangle, no ring, no wait for the pick before.
		let from = k.hands.waiting().unwrap_or(r.hand);
		let ring = v.up || v.closing;
		if let Some(c) = k.hand.ask(&Ring { play: on_foot, ..r }, from, same, frozen && !ring) {
			crate::pick_item::ask(cells[c as usize & 7]);
			eprintln!("rac3: weapon keys: field {}: pick ring 1 cell {c} (item {:#x}, in hand {:#x})", rac_engine::serve::rel(field), cells[c as usize & 7], r.hand);
		}
		k.hands.field(ram, field, on_foot, frozen, ring);
	} else if let Some(c) = k.hand.field(&r, &TIMING, same, frozen, pb, ps) {
		eprintln!("rac3: weapon keys: field {field}: pick ring 1 cell {c} (item {:#x}, in hand {:#x})", cells[c as usize & 7], r.hand);
	}
	crate::kbm_hover::step(ram, field, pb); // [b22 K2] mouse hover / click on the pause rows
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn empty_cells_and_weapons_without_ammo_are_skipped() {
		let cells = [0x27, 0x77, 0x2f, 0, 0x37, 0x3f, 0, 0x4f];
		assert_eq!(usable(&cells, &[]), 0b1011_0111);
		assert_eq!(usable(&cells, &[0x77]), 0b1011_0101);
	}

	#[test]
	fn the_ring_is_read_from_the_boot_words() {
		let mut ram = vec![0u8; 0x1d_5000];
		ram[RING1 + 4..RING1 + 8].copy_from_slice(&0x77u32.to_le_bytes());
		assert_eq!(ring(&ram)[..3], [0, 0x77, 0]);
	}
}
