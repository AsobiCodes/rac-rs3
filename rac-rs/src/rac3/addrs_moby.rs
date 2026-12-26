//! R&C3 moby table in live game RAM: finder by shape + plain field reads
//!
//! R&C3 keeps R&C2's moby record (0x100 bytes, every field the R&C2 scene reader uses at the same offset [C Veldin dump
//! f19_ram.bin]). What differs is only where the table words sit: R&C2 keeps {start, own end, spawned end} 0x8000..0xd000 below
//! the camera basis; on R&C3 Veldin they are at basis - 0x77e4 (0x1e001c, basis 0x1e7800). The finder looks for them by shape in
//! basis - 0x10000 .. basis + 0x4000. Not wired into the game yet (no `mod` line).

/// Size of one moby record [C].
pub const MOBY_SIZE: u32 = 0x100;
/// Window around the camera basis searched for the table words (below, above) [I: Veldin -0x77e4].
pub const SEARCH_BELOW: u32 = 0x1_0000;
pub const SEARCH_ABOVE: u32 = 0x4000;
/// Heap map word holding the first moby record, basis + 0x3198 (0x1ea998 on Veldin; the core-base word is basis + 0x3158) [C Veldin].
pub const HEAP_MOBY_ABOVE: u32 = 0x3198;
/// Longest table the finder accepts (Veldin 0x45e00 bytes, R&C2 level 2 0x49300) [I].
const MAX_SPAN: u32 = 0x10_0000;

// Record fields (same offsets as R&C2 `rac2::scene` / `rac2::ram_anim`; R&C3 values from the Veldin hero record 0x1d3b1c0) [C].
/// f32 x 3 world position (m).
pub const POS: u32 = 0x10;
/// Slot byte: >= 0xfd unused (Veldin: 0xfd x 102, 0xfe x 4, 0xff x 1 inside the spawned range, not at its end [?]).
pub const SLOT: u32 = 0x20;
/// Draw alpha byte (0x80 solid; retail skips < 8 on R&C2).
pub const ALPHA: u32 = 0x23;
/// Class header address (core block or a run-time class block); 0 = record whose class is not loaded (Veldin: 647 of 1011 live).
pub const CLASS: u32 = 0x24;
/// f32 scale (class header +0x24 x instance factor; hero 0.146).
pub const SCALE: u32 = 0x2c;
/// Byte: drawn by the game last frame (hero 1).
pub const DRAWN: u32 = 0x31;
/// u16 flags (bit 0x200 additive on R&C2; +0x34 & 0x10 = tint word +0x78 in use).
pub const FLAGS: u32 = 0x34;
/// Light word (slot A, slot B << 8, blend << 16).
pub const LIGHT: u32 = 0x38;
/// Ambient RGB bytes (Veldin level mobies 0x4a5251 / 0x3f3f3f).
pub const AMBIENT: u32 = 0x3c;
/// Animation bytes frame A, frame B, sequence A, sequence B (hero 22 23 02 02), then f32 blend t at +0x44 (hero 0.6).
pub const ANIM: u32 = 0x40;
pub const ANIM_T: u32 = 0x44;
/// Layer list (+0x50), joint override records (+0x54), frame pointers A / B (+0x58, +0x5c) as `rac2::ram_anim` [I same meaning].
pub const LAYERS: u32 = 0x50;
pub const JOINT_FX: u32 = 0x54;
pub const FRAME_A: u32 = 0x58;
pub const FRAME_B: u32 = 0x5c;
/// Metal fade byte: the draw loop's metal-pass alpha is min(((byte << 10) - trunc(z - w)) >> 7, 0x80) * +0x23 >> 7, 0 = no metal
/// pass [C level 8 draw loop 0x424b80 / 0x425aa8..0x425adc, b73 H2; q317: ship hull 0x08, Ratchet's parts 0x10, vendor 0x20, most 0x18].
pub const METAL: u32 = 0x63;
/// Tint colour word.
pub const TINT: u32 = 0x78;
/// Part mask u16.
pub const PARTS: u32 = 0x7c;
/// u16 class id (hero 0) = the disc index entry's id.
pub const CLASS_ID: u32 = 0xaa;
/// Three f32 x 3 rows (model x, y, z axes in world space), 16 bytes apart.
pub const ROWS: u32 = 0xc0;

fn u32_at(ram: &[u8], a: u32) -> Option<u32> {
	ram.get(a as usize..a as usize + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()))
}

fn f32_at(ram: &[u8], a: u32) -> Option<f32> {
	u32_at(ram, a).map(f32::from_bits)
}

fn v3(ram: &[u8], a: u32) -> Option<[f32; 3]> {
	Some([f32_at(ram, a)?, f32_at(ram, a + 4)?, f32_at(ram, a + 8)?])
}

/// The table words of one level.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MobyAddrs {
	/// Address of the {start, own end, spawned end} words.
	pub table: u32,
}

/// One table read: records [start, own_end) are the level's own, [own_end, end) spawned at run time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Table {
	pub start: u32,
	pub own_end: u32,
	pub end: u32,
}

impl Table {
	pub fn records(&self) -> impl Iterator<Item = u32> {
		(self.start..self.end).step_by(MOBY_SIZE as usize)
	}
}

/// Can `s` be Ratchet's record: slot in use, class id 0, a 16-aligned class header above the core base, finite position.
fn hero_shape(ram: &[u8], s: u32, core: u32) -> bool {
	let (Some(&slot), Some(cid)) = (ram.get((s + SLOT) as usize), u32_at(ram, s + 0xa8)) else { return false };
	let hdr = u32_at(ram, s + CLASS).map_or(0, |h| h & 0x01ff_ffff);
	slot < 0xfd && cid >> 16 == 0 && hdr > core && hdr < 0x0200_0000 && hdr & 0xf == 0
		&& v3(ram, s + POS).is_some_and(|p| p.iter().all(|v| v.is_finite() && v.abs() < 1e6))
}

impl MobyAddrs {
	/// The table words by shape near the camera basis `basis` (`addrs::Addrs::basis`), core base `core` (the word at basis + 0x3158):
	/// three words {s, e, e2} with 0x300000 <= s < e <= e2 < 32 MB, both spans multiples of 0x100 and at most 1 MB, record s shaped
	/// like Ratchet. Order (`score`): a start equal to the heap map word (basis + 0x3198) first, then the most live records in the
	/// WHOLE span [s, e2), then the longer span [C Veldin: 0x1e001c, 324 live; the twin 0x1e8590 = basis + 0xd90 {s, 0x1d632c0,
	/// 0x1d636c0} has 256].
	/// A live record counts only when its class word names something header-shaped (`class_shape`): while Florana reloads after a
	/// death the real words lose their shape for some fields and three words at 0x1e56d4 pass as a table of records with garbage
	/// class words [C runs sk3_02, ck2_02: found at field ~3250 and kept, the native mobies were gone for the rest of the run].
	pub fn find(ram: &[u8], basis: u32, core: u32) -> Option<MobyAddrs> {
		Self::find_with(ram, basis, core, old_rule())
	}

	/// `find` with build 19's order (`old`) or this one.
	pub fn find_with(ram: &[u8], basis: u32, core: u32, old: bool) -> Option<MobyAddrs> {
		let heap = u32_at(ram, basis + HEAP_MOBY_ABOVE).map(|w| w & 0x01ff_ffff);
		let mut best: Option<((bool, u32, u32), u32)> = None;
		let mut o = basis.saturating_sub(SEARCH_BELOW) & !3;
		while o < basis + SEARCH_ABOVE {
			if let Some(t) = Self::table_at(ram, o, core) {
				let key = score(ram, &t, heap, old);
				if best.is_none_or(|(k, _)| key > k) {
					best = Some((key, o));
				}
			}
			o += 4;
		}
		best.map(|(_, table)| MobyAddrs { table })
	}

	fn table_at(ram: &[u8], o: u32, core: u32) -> Option<Table> {
		// Plain pointers only: masked, three floats read as a table (level 12: 15.0, 1.0, 1.0 = 0x1700000..0x1800000, 4096 "records",
		// 912 of them "live", which beat the real table [C dump l12_2850]).
		let m = |a| u32_at(ram, a).filter(|&w| w < 0x0200_0000);
		let (s, e, e2) = (m(o)?, m(o + 4)?, m(o + 8)?);
		let ok = (0x30_0000..0x200_0000).contains(&s) && s < e && e <= e2 && e2 < 0x200_0000 && (e - s) % MOBY_SIZE == 0
			&& (e2 - s) % MOBY_SIZE == 0 && e2 - s <= MAX_SPAN && (e2 as usize) <= ram.len() && hero_shape(ram, s, core);
		ok.then_some(Table { start: s, own_end: e, end: e2 })
	}

	/// This field's table (None once the words lose their shape, e.g. during a level load).
	pub fn read(&self, ram: &[u8], core: u32) -> Option<Table> {
		Self::table_at(ram, self.table, core)
	}
}

/// [b20 P] The finder's order of a candidate table: (start = heap map word, live records with a header-shaped class in the whole
/// span [start, end), span length).
fn score(ram: &[u8], t: &Table, heap: Option<u32>, old: bool) -> (bool, u32, u32) {
	if old {
		// Build 19's order (find-out comparison only): live records in [start, own end), then the heap word.
		let live = t.records().take_while(|&r| r < t.own_end).filter(|&r| live_record_min(ram, r, FIND_LO) && class_header(ram, r).is_some_and(|h| h >= FIND_LO && class_shape(ram, h))).count() as u32;
		return (false, live, u32::from(heap == Some(t.start)));
	}
	let live = t.records().filter(|&r| live_record_min(ram, r, FIND_LO) && class_header(ram, r).is_some_and(|h| h >= FIND_LO && class_shape(ram, h))).count() as u32;
	(heap == Some(t.start), live, t.end - t.start)
}

/// [b20 P] `RAC3_MOBYFIND=old`: the finder of build 19 and no re-check (find-out runs: the census before / after on one exe).
pub fn old_rule() -> bool {
	static OLD: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*OLD.get_or_init(|| std::env::var("RAC3_MOBYFIND").is_ok_and(|v| v.trim() == "old"))
}

/// Lowest address a class header can have: the classes every level shares lie BELOW the level's core block (Clank on foot, class id
/// 0xa, at 0x8062a0 with the core at 0x921000 [C dump l7_2860: his record 0x19c6400 beside Ratchet in the level 7 cutscene]).
/// With the old floor 0x300000
/// it was no live record, so the native list left it out and the overlay drew it at PS2 resolution (orphan run). Floor = the boot
/// program's start; `class_shape` still refuses garbage words.
pub const CLASS_LO: u32 = 0x30_0000;

/// [b14 R m4] The part of the boot program's data that holds the held-weapon buffer (0x191ed0): headers below `CLASS_LO` count only
/// in here, so boot CODE words (masked to 25 bits they often look like pointers) are no class headers [C boot data / code split:
/// the permanent boot part ends at 0x1d5680, notes our notes].
pub const BOOT_DATA: std::ops::Range<u32> = 0x19_0000..0x1d_5680;

/// Is `h` an allowed class header address? `min` = the floor for headers outside `BOOT_DATA`.
fn header_ok(h: u32, min: u32) -> bool {
	h < 0x0200_0000 && (h >= min || BOOT_DATA.contains(&h))
}

/// A record the game uses whose class is loaded: slot < 0xfd and a class header in the heap (`CLASS_LO`..32 MB) or the boot data
/// segment (`BOOT_DATA`).
pub fn live_record(ram: &[u8], r: u32, _core: u32) -> bool {
	live_record_min(ram, r, CLASS_LO)
}

/// `live_record` with the floor `min` outside `BOOT_DATA`; the table finder's score uses the plain heap floor `FIND_LO` (the
/// weapon record must not decide which table wins).
pub fn live_record_min(ram: &[u8], r: u32, min: u32) -> bool {
	ram.get((r + SLOT) as usize).is_some_and(|&s| s < 0xfd) && class_header(ram, r).is_some_and(|h| header_ok(h, min))
}

/// The table finder's header floor: only heap headers score.
pub const FIND_LO: u32 = 0x30_0000;

/// A class header by its cheapest signs: word-aligned, and its first word (the packet table) points above the header inside RAM
/// (`rc2::mobies::class_from` refuses a table below the header).
pub fn class_shape(ram: &[u8], hdr: u32) -> bool {
	hdr & 3 == 0 && u32_at(ram, hdr).map(|t| t & 0x01ff_ffff).is_some_and(|t| t > hdr && (t as usize) < ram.len())
}

/// Class header address (masked), None when the word is 0.
pub fn class_header(ram: &[u8], r: u32) -> Option<u32> {
	u32_at(ram, r + CLASS).map(|h| h & 0x01ff_ffff).filter(|&h| h != 0)
}

/// Disc class offset of a record's class: header - core base, the `core off` of the level index's moby class entry (index +0x18
/// table, 32-byte entries) [C Veldin: 359 of 364 class records match offset and id; class 0x18a2 at 0x18573c0 is in no index entry
/// [?]; run-time blocks 0x1f0c000.. lie outside the core and return None].
pub fn disc_offset(ram: &[u8], r: u32, core: u32, core_size: u32) -> Option<u32> {
	class_header(ram, r).filter(|&h| h >= core && h < core + core_size).map(|h| h - core)
}

pub fn class_id(ram: &[u8], r: u32) -> Option<u16> {
	ram.get((r + CLASS_ID) as usize..(r + CLASS_ID) as usize + 2).map(|b| u16::from_le_bytes([b[0], b[1]]))
}

pub fn position(ram: &[u8], r: u32) -> Option<[f32; 3]> {
	v3(ram, r + POS)
}

pub fn rows(ram: &[u8], r: u32) -> Option<[[f32; 3]; 3]> {
	Some([v3(ram, r + ROWS)?, v3(ram, r + ROWS + 0x10)?, v3(ram, r + ROWS + 0x20)?])
}

pub fn scale(ram: &[u8], r: u32) -> Option<f32> {
	f32_at(ram, r + SCALE)
}

pub fn alpha(ram: &[u8], r: u32) -> Option<u8> {
	ram.get((r + ALPHA) as usize).copied()
}

/// The metal fade byte +0x63 and the alpha +0x23 that scales the metal pass (engine `viewer::PROP_METAL`).
pub fn metal(ram: &[u8], r: u32) -> Option<(u8, u8)> {
	Some((*ram.get((r + METAL) as usize)?, alpha(ram, r)?))
}

pub fn drawn(ram: &[u8], r: u32) -> Option<bool> {
	ram.get((r + DRAWN) as usize).map(|&b| b != 0)
}

pub fn flags(ram: &[u8], r: u32) -> Option<u16> {
	u32_at(ram, r + FLAGS).map(|w| w as u16)
}

pub fn additive(ram: &[u8], r: u32) -> Option<bool> {
	flags(ram, r).map(|f| f & 0x200 != 0)
}

/// (ambient RGB, light word).
pub fn light(ram: &[u8], r: u32) -> Option<([u8; 3], u32)> {
	let a = u32_at(ram, r + AMBIENT)?;
	Some(([a as u8, (a >> 8) as u8, (a >> 16) as u8], u32_at(ram, r + LIGHT)?))
}

/// Tint colour when flag 0x10 is set.
pub fn tint(ram: &[u8], r: u32) -> Option<u32> {
	(flags(ram, r)? & 0x10 != 0).then(|| u32_at(ram, r + TINT)).flatten()
}

/// PAL 19 breakable class 0x1d61. Its detached pieces point to the source
/// moby at +0xb8. Use this only to match validated live draw records.
pub fn piece_source(ram: &[u8], r: u32) -> Option<u32> {
	let source = u32_at(ram, r.checked_add(0xb8)?)? & 0x01ff_ffff;
	let delta = source.abs_diff(r);
	(source >= FIND_LO && delta > 0 && delta < MAX_SPAN && delta % MOBY_SIZE == 0).then_some(source)
}

pub fn part_mask(ram: &[u8], r: u32) -> Option<u16> {
	u32_at(ram, r + PARTS).map(|w| w as u16)
}

/// Animation state as `rac2::ram_anim::moby_anim` reads it: (frame A, frame B, sequence A, sequence B, t, frame ptr A, frame ptr B).
pub fn anim(ram: &[u8], r: u32) -> Option<([u8; 4], f32, u32, u32)> {
	let b = ram.get((r + ANIM) as usize..(r + ANIM) as usize + 4)?;
	Some(([b[0], b[1], b[2], b[3]], f32_at(ram, r + ANIM_T)?, u32_at(ram, r + FRAME_A)?, u32_at(ram, r + FRAME_B)?))
}

#[cfg(test)]
mod tests {
	use super::*;

	/// [b14 R m4] Headers below the heap floor count only inside the boot data segment (the weapon buffer), never in boot code.
	#[test]
	fn low_headers_count_only_in_the_boot_data() {
		let mut ram = vec![0u8; 0x40];
		let mut with = |h: u32| {
			ram[CLASS as usize..CLASS as usize + 4].copy_from_slice(&h.to_le_bytes());
			// The finder's score as `MobyAddrs::find` counts it: a live record whose header is a heap header.
			(live_record(&ram, 0, 0), live_record_min(&ram, 0, FIND_LO) && h >= FIND_LO)
		};
		assert_eq!(with(0x191ed0), (true, false), "the held weapon: a record, no table score");
		assert_eq!(with(0x003c_0300), (true, true), "heap class");
		assert_eq!(with(0x0012_0000), (false, false), "boot code word");
		assert_eq!(with(0x1d_5680), (false, false), "past the permanent boot part, below the heap");
		assert_eq!(with(0x0200_0000), (false, false));
	}

	fn put(ram: &mut [u8], a: u32, w: u32) {
		ram[a as usize..a as usize + 4].copy_from_slice(&w.to_le_bytes());
	}

	fn putf(ram: &mut [u8], a: u32, v: f32) {
		put(ram, a, v.to_bits());
	}

	/// A synthetic level: basis 0x1e7800, core 0x922000, table words at basis - 0x77e4 and a decoy pair with fewer live records.
	#[test]
	fn finds_table_by_shape() {
		let mut ram = vec![0u8; 0x200_0000];
		let (basis, core, s) = (0x1e7800u32, 0x922000u32, 0x1d3b1c0u32);
		let rec = |ram: &mut Vec<u8>, r: u32, cid: u16, hdr: u32| {
			ram[(r + SLOT) as usize] = 0;
			ram[(r + ALPHA) as usize] = 0x80;
			put(ram, r + CLASS, hdr);
			ram[(r + CLASS_ID) as usize..(r + CLASS_ID) as usize + 2].copy_from_slice(&cid.to_le_bytes());
			putf(ram, r + POS, 365.8);
			putf(ram, r + POS + 4, 108.6);
			putf(ram, r + POS + 8, 78.6);
			putf(ram, r + SCALE, 0.146);
			for k in 0..3 {
				putf(ram, r + ROWS + 0x10 * k + 4 * k, 1.0);
			}
		};
		rec(&mut ram, s, 0, 0x140f6c0);
		for i in 1..10 {
			rec(&mut ram, s + i * MOBY_SIZE, 0x1f4, 0x14f4e40);
		}
		put(&mut ram, 0x140f6c0, 0x140f700);
		put(&mut ram, 0x14f4e40, 0x14f4f00);
		// A longer "table" whose records carry class words that name no header (Florana's reload) loses against the real one.
		let g = 0x1a00000u32;
		rec(&mut ram, g, 0, 0x140f6c0);
		for i in 1..40 {
			rec(&mut ram, g + i * MOBY_SIZE, 0x1f4, 0x1500000 + i * 0x40);
		}
		put(&mut ram, basis - 0x2000, g);
		put(&mut ram, basis - 0x1ffc, g + 40 * MOBY_SIZE);
		put(&mut ram, basis - 0x1ff8, g + 40 * MOBY_SIZE);
		put(&mut ram, basis - 0x77e4, s);
		put(&mut ram, basis - 0x77e0, s + 10 * MOBY_SIZE);
		put(&mut ram, basis - 0x77dc, s + 12 * MOBY_SIZE);
		put(&mut ram, basis + 0xd90, s);
		put(&mut ram, basis + 0xd94, s + 4 * MOBY_SIZE);
		put(&mut ram, basis + 0xd98, s + 5 * MOBY_SIZE);
		put(&mut ram, basis + HEAP_MOBY_ABOVE, s);
		let a = MobyAddrs::find(&ram, basis, core).unwrap();
		assert_eq!(a.table, basis - 0x77e4);
		let t = a.read(&ram, core).unwrap();
		assert_eq!((t.start, t.own_end, t.end), (s, s + 0xa00, s + 0xc00));
		assert_eq!(t.records().count(), 12);
		assert_eq!(class_id(&ram, s), Some(0));
		assert_eq!(disc_offset(&ram, s, core, 0x1312ee0), Some(0xaed6c0));
		assert_eq!(rows(&ram, s).unwrap()[1], [0.0, 1.0, 0.0]);
		assert!(live_record(&ram, s + MOBY_SIZE, core));
		// A table whose first record is not Ratchet-shaped is refused.
		ram[(s + CLASS_ID) as usize] = 5;
		ram[(g + CLASS_ID) as usize] = 5;
		assert_eq!(MobyAddrs::find(&ram, basis, core), None);
	}

	/// [b20 P, R3-11] A pointer list with the table's start, more records before its "own end" but a shorter span (LOAD GAME, basis +
	/// 0xd94) loses against the real table, whose spawned records lie beyond it.
	#[test]
	fn a_pointer_list_with_the_tables_start_loses() {
		let mut ram = vec![0u8; 0x200_0000];
		let (basis, core, s) = (0x1e7800u32, 0x922000u32, 0x1d3b1c0u32);
		let rec = |ram: &mut Vec<u8>, r: u32, cid: u16, hdr: u32| {
			ram[(r + SLOT) as usize] = 0;
			put(ram, r + CLASS, hdr);
			ram[(r + CLASS_ID) as usize..(r + CLASS_ID) as usize + 2].copy_from_slice(&cid.to_le_bytes());
			putf(ram, r + POS, 365.8);
		};
		rec(&mut ram, s, 0, 0x140f6c0);
		put(&mut ram, 0x140f6c0, 0x140f700);
		put(&mut ram, 0x14a4040, 0x14a4100);
		// 20 records: 0..10 own (real own end s + 10), 10..14 live in the list's own range, 15..20 spawned (Clank, the helmet).
		for i in 1..20 {
			rec(&mut ram, s + i * MOBY_SIZE, 0x50a, 0x14a4040);
		}
		put(&mut ram, basis - 0x77e4, s);
		put(&mut ram, basis - 0x77e0, s + 10 * MOBY_SIZE);
		put(&mut ram, basis - 0x77dc, s + 20 * MOBY_SIZE);
		put(&mut ram, basis + 0xd94, s);
		put(&mut ram, basis + 0xd98, s + 14 * MOBY_SIZE);
		put(&mut ram, basis + 0xd9c, s + 15 * MOBY_SIZE);
		put(&mut ram, basis + HEAP_MOBY_ABOVE, s);
		assert_eq!(MobyAddrs::find(&ram, basis, core).unwrap().table, basis - 0x77e4);
		// The start that is the heap map word comes first, whatever the count.
		put(&mut ram, basis + HEAP_MOBY_ABOVE, s + MOBY_SIZE);
		rec(&mut ram, s + MOBY_SIZE, 0, 0x140f6c0);
		put(&mut ram, basis - 0x2000, s + MOBY_SIZE);
		put(&mut ram, basis - 0x1ffc, s + 2 * MOBY_SIZE);
		put(&mut ram, basis - 0x1ff8, s + 2 * MOBY_SIZE);
		assert_eq!(MobyAddrs::find(&ram, basis, core).unwrap().table, basis - 0x2000);
	}

	/// [b20 P] Find-out: the table the finder takes in a Veldin RAM dump (RC3_RAM; RC3_TABLE = the expected words, hex).
	#[test]
	#[ignore]
	fn dump_table() {
		let Ok(p) = std::env::var("RC3_RAM") else { return };
		let ram = std::fs::read(p).unwrap();
		let basis = crate::addrs::Addrs::find(&ram).expect("camera block").basis;
		let core = u32_at(&ram, basis + 0x3158).unwrap() & 0x01ff_ffff;
		let a = MobyAddrs::find_with(&ram, basis, core, false).unwrap();
		let o = MobyAddrs::find_with(&ram, basis, core, true);
		eprintln!("basis {basis:#x}: table words at {:#x} (basis {:+#x}) {:x?}; build 19 rule {:x?}", a.table, a.table as i64 - basis as i64, a.read(&ram, core), o.map(|o| o.table));
		if let Some(want) = std::env::var("RC3_TABLE").ok().and_then(|v| u32::from_str_radix(v.trim_start_matches("0x"), 16).ok()) {
			assert_eq!(a.table, want);
		}
	}

	/// The Veldin dump: `RC3_RAM=./full\f19_ram.bin cargo test addrs_moby -- --ignored`.
	#[test]
	#[ignore]
	fn veldin_dump() {
		let Ok(p) = std::env::var("RC3_RAM") else { return };
		let ram = std::fs::read(p).unwrap();
		let (basis, core) = (0x1e7800u32, u32_at(&ram, 0x1e7800 + 0x3158).unwrap() & 0x01ff_ffff);
		assert_eq!(core, 0x922000);
		let a = MobyAddrs::find(&ram, basis, core).unwrap();
		assert_eq!(a.table, 0x1e001c);
		let t = a.read(&ram, core).unwrap();
		assert_eq!((t.start, t.own_end, t.end), (0x1d3b1c0, 0x1d681c0, 0x1d80fc0));
		let p = position(&ram, t.start).unwrap();
		assert!((159.0..482.0).contains(&p[0]) && (87.0..461.0).contains(&p[1]) && (29.0..177.0).contains(&p[2]));
		assert_eq!(class_header(&ram, t.start), Some(0x140f6c0));
		assert_eq!(anim(&ram, t.start).unwrap().0, [0x22, 0x23, 2, 2]);
		let live = t.records().filter(|&r| live_record(&ram, r, core)).count();
		assert!(live > 300, "{live}");
	}
}
