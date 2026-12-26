//! [PC] [b24 P2e] Modern 2.0 Items page, game-thread reading (the grid's `Kind::Items`; the retail page keeps running underneath).
//! Facts [C dump `./p2e\items.ram`, level 2 save]: the retail page keeps its texts in 16-byte ASCII slots in the heap (0x6a3000 here):
//! 6 counters (found / remain / used of the two collectibles), the bolts, then the selected item's name; the description is NOT in a buffer,
//! it is the entry of the game's string table that sits in the same list position as the name (suit names list -> suit descriptions list).
//! [b75 IT] The cells are retail's own table (`Table` below); the slots reading stays for the counters and the bolts.
//! - I + 0x23c calls S (0x46f160) after every move; S reads e = cells[cursor] (cells = lui / addiu at S + 0xc / + 0x10: 10 words,
//!   -1 = empty cell; cursor = I + 0x2c's gp word, the same index 0..9 as the plates, row-major 5 x 2) and the 16-byte record
//!   R = recs + 16 * e (lui S + 0x34 / addiu S + 0x6c) = {+0 name text id, +4 description text id, +8 cell icon (-1: the cell is
//!   hidden), +0xc side picture}; it copies the name into the name slot and sets the description widget from +4.
//! - The fill F (0x46f288, end: jal S) sets the cells at page entry: cell 1 = The Hacker (owned 0x142ca0 + 0x14) else the Star Map,
//!   2 Bolt Grabber V2 (+7), 3 Map-O-Matic (+5), 4 Nano-pak (+0x20), 5..8 the Qwark vid-comics (bytes 0x1d554f / 51 / 52 / 50),
//!   9 Master Plan (+0x22) or comic 6 (0x1d5553); cell 0 the armor (record 11 + armor index). Each cell's plate shows icon [R + 8]
//!   (the comics with their number). Counters: titanium bolts found = fn 0x435c00, remain 40 - found, used = fn 0x435ba8;
//!   sewer crystals found = lh [0x1426a2], used = lbu [0x14275e], remain 101 - found - used. Retail shows only icons for them;
//!   their names are the text ids 0xbab "Titanium Bolts" / 0xbaa "Sewer Crystals" (next to the item names 0xba8.. 0xbad).
use crate::nm3_hand::{hi_lo, jal_of, shape_at, top_ok, JAL};
use crate::pause_root::{decode, rd};
use std::collections::HashMap;
use std::sync::Mutex;

pub const ITEMS_OFF: u32 = 0xcf80;
const SLOTS: usize = 7;
pub const CELLS: usize = 10;
/// I + SHOW = `jal S` (the refresh after a move).
const SHOW: u32 = 0x23c;
const S_SHAPE: [(u32, u32); 7] = [(0, 0x8f82_0000), (0xc, 0x3c03_0000), (0x10, 0x2463_0000), (0x2c, 0x8c43_0000), (0x34, 0x3c02_0000), (0x6c, 0x2442_0000), (0x70, 0x2404_0000)];
/// Text ids of the two collectibles' names (titanium bolts, sewer crystals) [C text table, q0121].
pub const LABEL_IDS: [u32; 2] = [0xbab, 0xbaa];

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Items {
	/// found / remain / used of the first, then the second collectible.
	pub counters: [String; 6],
	pub bolts: String,
	pub name: String,
	pub desc: String,
	/// [b75 IT] The two collectibles' names in the game's language (titanium bolts, sewer crystals; English when not found).
	pub labels: [String; 2],
}

/// [b75 IT] Retail's cell table and item records (addresses decoded from the Items page code).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Table {
	pub cells: u32,
	pub recs: u32,
}

/// The table under the pause root `root` (None: the handler or S has not its shape). Pure over the RAM.
pub fn table(ram: &[u8], root: u32) -> Option<Table> {
	let r = |a: u32| rd(ram, a).unwrap_or(0);
	let h = crate::nm4_grid::input_of(crate::nm4_grid::Kind::Items, root);
	if h == 0 || !crate::nm4_grid::shape_ok(&r, crate::nm4_grid::Kind::Items, h) || !top_ok(r(h + SHOW), JAL) {
		return None;
	}
	let s = jal_of(&r, h + SHOW);
	let exact = [(0x18, 0x0002_1080), (0x20, 0x0043_1021), (0x68, 0x0003_1900), (0x74, 0x0062_8821)];
	if !shape_at(&r, s, &S_SHAPE) || r(s) & 0xffff != r(h + 0x2c) & 0xffff || !exact.iter().all(|&(o, w)| r(s + o) == w) {
		return None;
	}
	let t = Table { cells: hi_lo(&r, s + 0xc, s + 0x10), recs: hi_lo(&r, s + 0x34, s + 0x6c) };
	let inside = |a: u32| (0x10_0000..0x200_0000).contains(&a);
	(inside(t.cells) && inside(t.recs)).then_some(t)
}

/// A filled cell: record index and its name / description text ids.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
	pub rec: u32,
	pub name: u32,
	pub desc: u32,
}

/// The ten cells as retail fills them (None: empty, or a record whose icon is -1, which retail hides).
pub fn entries(ram: &[u8], t: Table) -> [Option<Entry>; CELLS] {
	std::array::from_fn(|k| {
		let e = rd(ram, t.cells + 4 * k as u32)?;
		if e >= 0x40 {
			return None;
		}
		let rec = t.recs + 16 * e;
		let (name, desc, icon) = (rd(ram, rec)?, rd(ram, rec + 4)?, rd(ram, rec + 8)?);
		(icon as i32 >= 0 && name < 0x1_0000 && desc < 0x1_0000).then_some(Entry { rec: e, name, desc })
	})
}

/// Texts of a text id, cached per text bank (the cells are read every field; a lookup walks the whole table).
static TEXTS: Mutex<Option<((u32, u32, u32), HashMap<(u32, bool), String>)>> = Mutex::new(None);

/// The game text of `id` (`long`: up to 400 bytes, else a name up to 64), spaces folded ("Issue \x011:" has a sentence break).
pub fn game_text(ram: &[u8], bank: (u32, u32), id: u32, long: bool) -> String {
	let key = (bank.0, bank.1, rd(ram, bank.0).unwrap_or(0));
	let mut g = TEXTS.lock().unwrap_or_else(|e| e.into_inner());
	if g.as_ref().is_none_or(|(k, _)| *k != key) {
		*g = Some((key, HashMap::new()));
	}
	let m = &mut g.as_mut().expect("set above").1;
	m.entry((id, long))
		.or_insert_with(|| {
			let t = if long { crate::modern2_ms::long_text(ram, bank.0, bank.1, id) } else { crate::pause_root::text(ram, bank.0, bank.1, id) };
			t.map(|s| s.split_whitespace().collect::<Vec<_>>().join(" ")).unwrap_or_default()
		})
		.clone()
}

fn digits(ram: &[u8], a: usize) -> bool {
	let Some(s) = ram.get(a..a + 16) else { return false };
	let z = s.iter().position(|&c| c == 0).unwrap_or(16);
	z > 0 && z < 16 && s[..z].iter().all(u8::is_ascii_digit) && s[z..].iter().all(|&c| c == 0)
}

/// Address of the first counter slot: seven digit slots then a name starting with a letter.
pub fn is_slots(ram: &[u8], a: u32) -> bool {
	let a = a as usize;
	a % 16 == 0 && (0..SLOTS).all(|i| digits(ram, a + 16 * i)) && ram.get(a + 16 * SLOTS).is_some_and(u8::is_ascii_alphabetic)
}

/// [b30 MK] The slots found before still stand: the 7 digit slots hold (the name slot is empty on an empty cell, the retail page
/// clears it there, so the page used to vanish when the cursor left the owned cell).
pub fn held(ram: &[u8], a: u32) -> bool {
	let a = a as usize;
	a % 16 == 0 && (0..SLOTS).all(|i| digits(ram, a + 16 * i)) && ram.get(a + 16 * SLOTS).is_some_and(|&c| c == 0 || c.is_ascii_alphabetic())
}

pub fn find_slots(ram: &[u8]) -> Option<u32> {
	(0x40_0000u32..0xa0_0000).step_by(16).find(|&a| is_slots(ram, a))
}

fn slot(ram: &[u8], a: usize) -> String {
	ram.get(a..a + 16).map(decode).unwrap_or_default()
}

/// [b31 LA] The retail text table holds one 16-byte entry per text id (the string pointer first); a suit's description entry sits
/// `DESC_DELTA` bytes after its name's entry, the same ids in every language [C: English items.ram name entry 0x1b605a0 -> desc 0x1b64b20,
/// German de_wp.bin 0x1c366e0 -> 0x1c3ac60, all four suits].
const DESC_DELTA: usize = 0x4580;

/// Description of a suit: the text-table entry whose string is the suit's name (as the page shows it in the game's language) -> the
/// entry `DESC_DELTA` later.
pub fn suit_desc(ram: &[u8], name: &str) -> String {
	let (lo, hi) = (0x100_0000usize, 0x200_0000usize.min(ram.len()));
	let Some(m) = ram.get(lo..hi) else { return String::new() };
	if name.is_empty() {
		return String::new();
	}
	let word = |at: usize| m.get(at..at + 4).map_or(0, |w| u32::from_le_bytes([w[0], w[1], w[2], w[3]]) as usize & 0x1ff_ffff);
	let in_m = |p: usize| p >= lo && p < hi;
	let string_at = |p: usize, n: usize| m.get(p - lo..(p - lo + n).min(m.len())).map(decode).unwrap_or_default();
	for h in (0..m.len().saturating_sub(DESC_DELTA + 4)).step_by(4) {
		let (n, d) = (word(h), word(h + DESC_DELTA));
		if !in_m(n) || !in_m(d) || string_at(n, 64) != name {
			continue;
		}
		let text = string_at(d, 400);
		if text.len() > 20 {
			return text;
		}
	}
	String::new()
}

pub fn read(ram: &[u8], a: u32) -> Items {
	let a = a as usize;
	let mut it = Items { bolts: slot(ram, a + 16 * 6), name: ram.get(a + 16 * SLOTS..a + 16 * SLOTS + 48).map(decode).unwrap_or_default(), ..Default::default() };
	for (i, c) in it.counters.iter_mut().enumerate() {
		*c = slot(ram, a + 16 * i);
	}
	it
}

#[cfg(test)]
mod tests {
	use super::*;

	fn put(r: &mut [u8], a: usize, s: &str) {
		r[a..a + s.len()].copy_from_slice(s.as_bytes());
	}

	#[test]
	fn the_slots_are_found_and_read() {
		let mut r = vec![0u8; 0xa0_0000];
		for (i, s) in ["0", "40", "0", "0", "101", "0", "13924"].iter().enumerate() {
			put(&mut r, 0x6a_3000 + 16 * i, s);
		}
		put(&mut r, 0x6a_3070, "Alpha Combat Suit");
		assert_eq!(find_slots(&r), Some(0x6a_3000));
		let it = read(&r, 0x6a_3000);
		assert_eq!((it.counters[1].as_str(), it.counters[4].as_str(), it.bolts.as_str(), it.name.as_str()), ("40", "101", "13924", "Alpha Combat Suit"));
	}

	/// [b75 IT] The Zeldrin handler words (q0121 dump): I = root + 0xcf80 + 0x10e8 with its shape, I + 0x23c = jal S, S's table words.
	#[test]
	fn the_cell_table_is_decoded_from_the_items_code_and_hidden_cells_are_empty() {
		let mut r = vec![0u8; 0x200_0000];
		let w = |r: &mut Vec<u8>, a: u32, v: u32| r[a as usize..a as usize + 4].copy_from_slice(&v.to_le_bytes());
		let root = 0x4626b8u32;
		let h = crate::nm4_grid::input_of(crate::nm4_grid::Kind::Items, root);
		for (o, v) in [
			(0x24, 0x3083_0800), (0x2c, 0x8f91_c3b0), (0x30, 0x0c11_8760), (0x40, 0x3082_0010), (0x58, 0x0c11_8bf0), (0x164, 0x3082_0001),
			(0x16c, 0x3082_0002), (0x17c, 0x0c11_8bf0), (0x184, 0x0c13_ea50), (0x18c, 0x0c13_e4a2), (0x1b0, 0x0c11_d19a), (0x1b8, 0x0c13_ea50),
			(0x1c0, 0x0c13_e4a2), (0x1d4, 0x3c05_3322), (0x1d8, 0x2624_0025), (0x1dc, 0x0c13_e8ac), (0x1e0, 0x34a5_99de), (SHOW, 0x0c11_bc58),
		] {
			w(&mut r, h + o, v);
		}
		let s = 0x46f160;
		for (o, v) in [(0, 0x8f82_c3b0), (0xc, 0x3c03_001e), (0x10, 0x2463_fb80), (0x18, 0x0002_1080), (0x20, 0x0043_1021), (0x2c, 0x8c43_0000), (0x34, 0x3c02_002c), (0x68, 0x0003_1900), (0x6c, 0x2442_ab70), (0x70, 0x2404_001c), (0x74, 0x0062_8821)] {
			w(&mut r, s + o, v);
		}
		let t = table(&r, root).expect("decoded");
		assert_eq!(t, Table { cells: 0x1d_fb80, recs: 0x2b_ab70 });
		for (k, e) in [13i32, 0, -1, -1, -1, 5, 6, 7, -1, -1].iter().enumerate() {
			w(&mut r, t.cells + 4 * k as u32, *e as u32);
		}
		for (e, (n, d, i)) in [(0u32, (0x4e, 0xad8, 60105)), (5, (0xc6e, 0x1508, 60760)), (6, (0xc6f, 0x1509, -1i32 as u32)), (7, (0xc70, 0x150a, 60760)), (13, (0x13ee, 0x1514, 60052))] {
			let rec = t.recs + 16 * e;
			w(&mut r, rec, n);
			w(&mut r, rec + 4, d);
			w(&mut r, rec + 8, i);
		}
		let got: Vec<Option<u32>> = entries(&r, t).iter().map(|e| e.map(|e| e.name)).collect();
		assert_eq!(got, [Some(0x13ee), Some(0x4e), None, None, None, Some(0xc6e), None, Some(0xc70), None, None], "cell 6's icon -1 = hidden");
		w(&mut r, s, 0x8f82_c3b4); // S reading another gp word than I's cursor
		assert!(table(&r, root).is_none(), "S must read I's cursor word");
	}

	#[test]
	fn the_slots_still_stand_while_the_name_is_empty() {
		let mut r = vec![0u8; 0xa0_0000];
		for (i, s) in ["0", "40", "0", "0", "101", "0", "13924"].iter().enumerate() {
			put(&mut r, 0x6a_3000 + 16 * i, s);
		}
		put(&mut r, 0x6a_3070, "Alpha Combat Suit");
		assert!(held(&r, 0x6a_3000));
		r[0x6a_3070..0x6a_3080].fill(0); // an empty cell: the retail page clears the name
		assert!(!is_slots(&r, 0x6a_3000) && held(&r, 0x6a_3000));
		assert!(!held(&r, 0x6a_3010), "a shifted address is not the slots");
	}

	#[test]
	fn a_missing_description_costs_one_scan_per_gate_step_not_one_per_field() {
		let r = vec![0u8; 0x200_0000];
		let t = std::time::Instant::now();
		assert_eq!(suit_desc(&r, "x"), "");
		let one = t.elapsed();
		let mut g = crate::scan_gate::Gate::default();
		let mut scans = 0;
		for f in 0..600u64 {
			if g.due(f) {
				scans += 1;
				g.note(f, !suit_desc(&r[..0x100_0100], "x").is_empty());
			}
		}
		eprintln!("rac3 R: one 16 MB suit_desc miss {one:?}; 600 fields: {scans} scans (was 600)");
		assert!(scans <= 10);
	}

	#[test]
	fn a_suit_description_is_the_name_entrys_twin_in_any_language() {
		for (names, descs) in [(["Alpha Combat Suit", "Magnaplate Armor"], ["A standard issue suit of armor.", "A full-body armor system."]), (["Alpha-Kampfanzug", "Magnaplatten-Anzug"], ["Ein Pilotenanzug von Ratchet.", "Eine Ganzkoerper-Ruestung."])] {
			let mut r = vec![0u8; 0x200_0000];
			for (k, (n, d)) in names.iter().zip(descs).enumerate() {
				let (na, da) = (0x180_1000 + 0x40 * k, 0x180_2000 + 0x80 * k);
				put(&mut r, na, n);
				put(&mut r, da, d);
				let e = 0x1b0_0000 + 16 * k;
				r[e..e + 4].copy_from_slice(&(na as u32).to_le_bytes());
				r[e + DESC_DELTA..e + DESC_DELTA + 4].copy_from_slice(&(da as u32).to_le_bytes());
			}
			assert_eq!(suit_desc(&r, names[0]), descs[0]);
			assert_eq!(suit_desc(&r, names[1]), descs[1]);
			assert_eq!(suit_desc(&r, "Nothing"), "");
		}
	}
}
