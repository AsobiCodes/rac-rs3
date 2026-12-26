//! R&C3's moving data for the script-mod loader (build 32 OM; the template is `rac2/omni_dyn.rs`). The binding (`omni_bind/rac3.json`) names the
//! hero's record and the moby table's three cells as window addresses (engine `omni::window`): reference `HERO + k` is byte `k` of the hero's
//! record, `POOL + 4 * i` is cell `i` of the table {start, own end, end of the spawned records}. `map` is the mapper handed to
//! `game_ext::set_dyn_window`; None = not available now (a level loads, the title).
//!
//! Facts [C addrs_moby.rs]: the table is found by shape near the camera basis (`Addrs::find`, `MobyAddrs::find`); its first record is Ratchet's
//! (slot < 0xfd, class id 0), records are 0x100 bytes, position +0x10, class id +0xaa, draw basis rows +0xc0 / 0xd0 / 0xe0.

use crate::addrs::{Addrs, u32_at};
use crate::addrs_moby::{MobyAddrs, Table};
use std::sync::Mutex;

#[path = "omni_bind/pal_scheduler.rs"]
mod pal;
pub const REGISTRY: u32 = 0x00E2_0000;
pub const HERO: u32 = 0x00E0_0000;
pub const POOL: u32 = 0x00E1_0000;
const HERO_LEN: u32 = 0x100;
const POOL_LEN: u32 = 12;

/// The last table found: (level word, the camera addresses, the table words' address). The shape search scans the heap around the camera
/// basis, so it runs again only when the level changed or the cached words no longer have the table's shape.
static CACHE: Mutex<Option<(u32, Addrs, MobyAddrs)>> = Mutex::new(None);

/// The moby table of the level that runs: (the words' address, the table).
pub fn table(ram: &[u8]) -> Option<(u32, Table)> {
	let level = u32_at(ram, crate::addrs::CUR_LEVEL)?;
	let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
	if let Some((l, a, m)) = *c {
		if l == level && a.valid(ram) {
			if let Some(t) = a.core_base(ram).and_then(|core| m.read(ram, core)) {
				return Some((m.table, t));
			}
		}
	}
	let a = Addrs::find(ram)?;
	let core = a.core_base(ram)?;
	let m = MobyAddrs::find(ram, a.basis, core)?;
	let t = m.read(ram, core)?;
	*c = Some((level, a, m));
	Some((m.table, t))
}

/// The hero's record (RAM offset): the table's first record.
pub fn hero(ram: &[u8]) -> Option<u32> {
	table(ram).map(|(_, t)| t.start)
}

/// Decode only the two address pairs used in the active overlay. The registry
/// offset from the pool varies even between planets on this disc. Also require
/// the pool instruction to name the same live cells found by the pack.
fn registry(ram: &[u8]) -> Option<u32> {
	let pc = pal::scheduler(u32_at(ram, crate::addrs::CUR_LEVEL)?)?;
	let pair = |i: u32, hi: u32, lo: u32| -> Option<u32> {
		let h = u32_at(ram, pc + i)?;
		let l = u32_at(ram, pc + i + 4)?;
		(h >> 16 == hi && l >> 16 == lo).then(|| (h << 16).wrapping_add_signed(l as i16 as i32))
	};
	if u32_at(ram, pc)? != 0x27bdfff0 || u32_at(ram, pc + 40)? != 0x90830020 { return None }
	let (cells, t) = table(ram)?;
	if pair(32, 0x3c04, 0x8c84)? != cells { return None }
	let list = pair(4, 0x3c02, 0xac40)?;
	if !(0x1d_0000..pc).contains(&list) || list & 3 != 0 { return None }
	let first = u32_at(ram, list)?;
	(first == 0 || ((t.start..t.end).contains(&first) && (first - t.start) % 256 == 0)).then_some(list)
}

/// The engine's window mapper for R&C3.
pub fn map(ram: &[u8], reference: u32, len: u32) -> Option<u32> {
	let len = len.max(1);
	if reference == REGISTRY && len == 4 { return registry(ram) }
	if (HERO..HERO + HERO_LEN).contains(&reference) {
		let k = reference - HERO;
		return (k + len <= HERO_LEN).then(|| hero(ram)).flatten().map(|h| h + k);
	}
	if (POOL..POOL + POOL_LEN).contains(&reference) {
		let k = reference - POOL;
		return (k % 4 == 0 && k + len <= POOL_LEN).then(|| table(ram)).flatten().map(|(w, _)| w + k);
	}
	None
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn no_table_means_no_address_never_ram_word_zero() {
		let r = vec![0u8; 32 << 20];
		assert_eq!(map(&r, HERO + 0x10, 4), None);
		assert_eq!(map(&r, POOL, 4), None);
	}

	#[test]
	fn references_outside_the_windows_are_not_ours() {
		let r = vec![0u8; 1 << 20];
		assert_eq!(map(&r, HERO + 0x100, 4), None);
		assert_eq!(map(&r, 0x1234, 4), None);
	}
}
