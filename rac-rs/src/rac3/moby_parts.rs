//! Parts of a moby class ("bangles") [C Veldin state x157: class 0x18573c0 of the robot id 0x18a2, near 51 / far 28 packets, part
//! table at header + [+0x2c] * 16 with exist mask 0x007f, parts 0..6 = packets 80x5, 85x4, 89x5, 94x4, 98x1, 99x1, 100x1; the same
//! layout as R&C2, `rac_formats::rc2::mobies::parts`]. A destroyed robot becomes seven records (id 0x1f02) with the robot's class
//! header and the part masks (+0x7c) 0x8001, 0x8002 .. 0x8040: each draws ONE part of the class and never the base packets (the
//! flying debris of an explosion). A positive mask is an intact moby that draws the base and every part whose bit is set (R&C2
//! props.rs `draw_ids`). Each part is decoded as a class of its own under a unit key, so the window side (scene_draw.rs) needs no
//! part rule: it draws units.

use rac_formats::rc2::mobies::{PartTable, draw_units};

/// A unit key with this bit is a part (a class header address is below 0x0200_0000).
const PART: u32 = 0x8000_0000;

/// The unit key of part `bit` of the class at `hdr`.
pub fn key(hdr: u32, bit: u32) -> u32 {
	PART | (bit & 0xf) << 26 | hdr & 0x01ff_ffff
}

/// The class header of a unit key and, for a part, its bit.
pub fn split(unit: u32) -> (u32, Option<u32>) {
	if unit & PART != 0 { (unit & 0x01ff_ffff, Some(unit >> 26 & 0xf)) } else { (unit, None) }
}

/// The units a record of the class at `hdr` with the raw part mask `raw` (+0x7c) draws: the base unless it is a piece (bit 15),
/// then the part of every set bit the class has packets for.
pub fn units(ram: &[u8], hdr: u32, raw: u16) -> Vec<u32> {
	if raw == 0 { return vec![hdr]; }
	let Some(table) = PartTable::read(ram, hdr as usize) else { return vec![hdr] };
	draw_units(table.mask(raw)).filter_map(|bit| match bit {
		None => Some(hdr),
		Some(k) => table.get(k).map(|_| key(hdr, k)),
	}).collect()
}

/// Only the high-detail mesh is uploaded, even for a far draw.
pub fn range(ram: &[u8], unit: u32) -> Option<(usize, usize)> {
	let (hdr, bit) = split(unit);
	let bit = bit?;
	let p = PartTable::read(ram, hdr as usize)?.get(bit)?.near;
	Some((p.first, p.count))
}

#[cfg(test)]
mod captures;

#[cfg(test)]
mod tests {
	use super::*;

	/// A class at 0x1000 whose part table (row 4 from the header) has the parts 0 and 2.
	fn ram() -> Vec<u8> {
		let mut ram = vec![0u8; 0x4000];
		ram[0x1000..0x1004].copy_from_slice(&0x2000u32.to_le_bytes());
		ram[0x102c] = 4;
		let t = 0x1040;
		ram[t + 2..t + 4].copy_from_slice(&0x0005u16.to_le_bytes());
		ram[t + 4..t + 8].copy_from_slice(&[80, 5, 0, 0]);
		ram[t + 12..t + 16].copy_from_slice(&[89, 3, 0, 0]);
		ram
	}

	#[test]
	fn keys_split_back() {
		assert_eq!(split(0x018573c0), (0x018573c0, None));
		assert_eq!(split(key(0x018573c0, 6)), (0x018573c0, Some(6)));
		assert_ne!(key(0x018573c0, 0), key(0x018573c0, 1));
	}

	#[test]
	fn a_piece_draws_only_its_part() {
		let ram = ram();
		assert_eq!(units(&ram, 0x1000, 0), vec![0x1000]);
		assert_eq!(units(&ram, 0x1000, 0x8001), vec![key(0x1000, 0)]);
		assert_eq!(units(&ram, 0x1000, 0x8004), vec![key(0x1000, 2)]);
		assert_eq!(units(&ram, 0x1000, 0x8002), Vec::<u32>::new(), "a part the class has no packets for draws nothing");
		assert_eq!(units(&ram, 0x1000, 0x0007), vec![0x1000, key(0x1000, 0), key(0x1000, 2)], "an intact moby: base and its parts");
		assert_eq!(range(&ram, key(0x1000, 2)), Some((89, 3)));
		assert_eq!(range(&ram, 0x1000), None);
	}

	#[test]
	fn attached_and_detached_parts_replace_only_their_own_retail_lods() {
		let mut ram = ram();
		ram[0x1004] = 1;
		ram[0x1044..0x1048].copy_from_slice(&[1, 2, 5, 2]);
		ram[0x104c..0x1050].copy_from_slice(&[3, 2, 0, 0]);
		let index = |k: u8| rac_engine::gsfull::orphan::key(1, 0x12d, [k; 4].into_iter());
		for k in 0..7usize {
			let row = 0x2000 + k * 16;
			let start = 0x3000 + k * 16;
			ram[row..row + 4].copy_from_slice(&(start as u32).to_le_bytes());
			ram[row + 4] = 1;
			ram[start..start + 4].copy_from_slice(&0x6e01_812du32.to_le_bytes());
			ram[start + 4..start + 8].fill(k as u8);
		}
		let keys = |u| crate::scene::index_keys_of(&ram, u);
		let mut both = [1, 2, 5, 6].map(index);
		both.sort_unstable();
		let mut near = [3, 4].map(index);
		near.sort_unstable();
		assert_eq!(keys(0x1000), vec![index(0)]);
		assert_eq!(keys(units(&ram, 0x1000, 1)[1]), both);
		assert_eq!(keys(units(&ram, 0x1000, 0x8001)[0]), both);
		assert_eq!(keys(key(0x1000, 2)), near);
		assert!(keys(key(0x1000, 1)).is_empty(), "a missing part never claims the base");
		assert_eq!(range(&ram, key(0x1000, 0)), Some((1, 2)), "geometry stays high detail");
	}

	#[test]
	fn a_class_without_a_part_table_is_whole() {
		let mut ram = ram();
		ram[0x102c] = 0;
		assert_eq!(units(&ram, 0x1000, 0x8001), vec![0x1000]);
		assert_eq!(units(&ram, 0x1000, 0x0003), vec![0x1000]);
	}
}
