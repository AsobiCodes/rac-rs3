//! [0.6.2 J] The shop's last row, "Employee Special Discount" (planets 3 and 6) / "Megacorp's Special Warranty" (Slim's shop), asks for a PS2
//! memory card with a save of Ratchet & Clank 1 / 2. On PC there is no card page (R3-NO-MEMCARD, R3-DISCOUNT-HARDLOCK), so the row never
//! gets into the list. The offer itself stays the game's: when the shop opens it looks at the word a card read would have filled (0x1426a8),
//! and grants the 10 % or the free weapons with its own message. Here that word is filled from the saves of our R&C1 / R&C2 ports.
//!
//! Retail [C, PAL map 3, addresses of save 0032]: list 0x4a8470; one row writer 0x4a8390 (index, kind: 0 = Max out Ammo, 1 = this row), its
//! only caller adds one to the count +0x740 afterwards. Card scan 0x4229xx..0x423030: folder `...RATCHET`, `save%d.bin`, 8 bytes, u32 size, u32 CRC of
//! the bytes behind them, then chunks (u32 id, u32 size, bytes, padded to 4; id -1 ends). Chunk 10 = the inventory, a byte per item.
use crate::nm3_hand as nh;
use crate::vendor_native::Site;
use ee_oracle::cpu::Cpu;
use ee_oracle::mc::{Ent, Mc};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// What a card read leaves behind (saved with the game, as in retail).
const FOUND: u32 = 0x14_26a8;
const FIRST: ([&str; 3], u32, &[(usize, u32)]) = (["BASCUS-97199RATCHET", "BESCES-50916RATCHET", "BISCPS-15037RATCHET"], 0x40, &[(0x1f, 1)]);
const SECOND: ([&str; 4], u32, &[(usize, u32)]) = (["BASCUS-97268RATCHET", "BESCES-51607RATCHET", "BISCPS-15056RATCHET", "BASCKA-20011RATCHET"], 0x80,
	&[(0x29, 2), (0x1d, 4), (0x25, 8), (0x2d, 0x10), (0x1c, 0x20)]);

static SAVES: AtomicU32 = AtomicU32::new(0);

/// The row writer of this level's shop code: it lies up to 0x4000 before the shop's input handler.
fn writer(ram: &[u8], s: Site) -> Option<u32> {
	let r = |a| crate::pause_root::rd(ram, a).unwrap_or_default();
	(s.handler.saturating_sub(0x4000)..s.handler).step_by(4).find(|&f| {
		r(f) == 0x2403_0014 && r(f + 0x10) == 0x38a7_0001 && r(f + 0x14) == 0x2ca8_0001 && r(f + 0x18) == 0x2ce7_0001
			&& r(f + 0x1c) == 0x2409_0cdb && r(f + 0x34) == 0xa067_0153 && nh::hi_lo(&r, f + 4, f + 0xc) == s.base
	})
}

/// New code of a level: the hand on the row writer. The saves are looked for once, beside the game.
pub fn flushed(c: &mut Cpu, s: Site) {
	static LOOK: OnceLock<()> = OnceLock::new();
	LOOK.get_or_init(|| drop(std::thread::Builder::new().name("earlier saves".into()).spawn(look)));
	match writer(&c.mem.ram, s) {
		Some(f) => drop(nh::install(c, f, "rc3_vendor_row", row)),
		None => eprintln!("rac3: vendor: the row writer of the shop at {:08x} was not found", s.handler),
	}
}

/// Kind 1 is not written, and the count is put back by the one its caller adds.
fn row(c: &mut Cpu) -> bool {
	let Some(s) = crate::vendor_native::current() else { return false };
	saves(c);
	if c.g(5) as u32 != 1 {
		return false;
	}
	let count = s.base + 0x740;
	let n = c.mem.rd32(count);
	c.mem.wr32(count, n.wrapping_sub(1));
	true
}

fn saves(c: &mut Cpu) {
	let (had, new) = (c.mem.rd32(FOUND), SAVES.load(Relaxed));
	if had | new != had {
		c.mem.wr32(FOUND, had | new);
	}
}

/// Each update of an open shop: the saves' word, and a list that was built with the row (a quick save made inside the shop) loses it.
pub fn tidy(c: &mut Cpu, s: Site) {
	saves(c);
	let n = c.mem.rd32(s.base + 0x740);
	if c.mem.rd32(s.base + 0x50) == 0 && (2..=66).contains(&n) && c.mem.rd8(s.base + 0x140 + 20 * (n - 1) + 19) == 1 {
		c.mem.wr32(s.base + 0x740, n - 1);
		if c.mem.rd32(s.base + 0x80) >= n - 1 {
			c.mem.wr32(s.base + 0x80, 0);
		}
	}
}

fn look() {
	let mut found = 0;
	for dir in folders() {
		for card in ["card.bin", "card.mcd"] {
			let Ok(b) = std::fs::read(dir.join(card)) else { continue };
			let Ok(bits) = std::panic::catch_unwind(|| read(&b)) else { continue };
			if bits != 0 {
				eprintln!("rac3: vendor: saves of the earlier games in {}: {bits:#x}", dir.join(card).display());
			}
			found |= bits;
		}
	}
	SAVES.store(found, Relaxed);
}

/// Player folders of the installed R&C1 / R&C2: the launcher's list, and RAC3_EARLIER_SAVES.
fn folders() -> Vec<PathBuf> {
	let mut v: Vec<PathBuf> = std::env::var_os("RAC3_EARLIER_SAVES").iter().flat_map(std::env::split_paths).collect();
	let data = if cfg!(windows) { std::env::var_os("APPDATA").map(PathBuf::from) } else {
		std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).or_else(|| Some(Path::new(&std::env::var_os("HOME")?).join(".local/share")))
	};
	if let Some(t) = data.and_then(|d| std::fs::read_to_string(d.join("RAC-RS Launcher").join("library.json")).ok()) {
		v.extend(listed(&t).into_iter().map(|f| Path::new(&f).join("player")));
	}
	v
}

/// The values of "folder" in the launcher's list (written by serde: `\\` and `\"` are the only escapes a path has).
fn listed(t: &str) -> Vec<String> {
	let mut v = Vec::new();
	for part in t.split("\"folder\"").skip(1) {
		let Some(q) = part.split_once('"').filter(|(gap, _)| gap.trim() == ":") else { continue };
		let (mut s, mut it) = (String::new(), q.1.chars());
		while let Some(c) = it.next() {
			match c {
				'"' => break,
				'\\' => s.extend(it.next()),
				_ => s.push(c),
			}
		}
		v.push(s);
	}
	v
}

/// The bits a card of ours is good for.
fn read(card: &[u8]) -> u32 {
	let mut mc = Mc::default();
	mc.load_dyn(&mut ee_oracle::snapfile::Rd::new(card));
	mc.cards.iter().flatten().flat_map(|c| &c.root.kids).map(folder).fold(0, |a, b| a | b)
}

fn folder(d: &Ent) -> u32 {
	let (mark, items) = if FIRST.0.contains(&d.name.as_str()) { (FIRST.1, FIRST.2) } else if SECOND.0.contains(&d.name.as_str()) { (SECOND.1, SECOND.2) } else { return 0 };
	d.kids.iter().filter(|f| f.name.starts_with("save") && f.name.ends_with(".bin")).filter_map(|f| inventory(f.data.get(8..)?))
		.map(|inv| items.iter().filter(|i| inv.get(i.0).is_some_and(|&b| b != 0)).fold(mark, |a, i| a | i.1)).fold(0, |a, b| a | b)
}

/// Chunk 10 of a save whose checksum is right.
fn inventory(b: &[u8]) -> Option<&[u8]> {
	let w = |a: usize| Some(u32::from_le_bytes(b.get(a..a + 4)?.try_into().ok()?));
	let body = b.get(8..8usize.checked_add(w(0)? as usize)?)?;
	if w(4)? == 0 || u32::from(crc(body)) != w(4)? {
		return None;
	}
	let mut a = 8;
	loop {
		let (id, n) = (w(a)?, w(a + 4)? as usize);
		match id {
			u32::MAX => return None,
			10 => return b.get(a + 8..(a + 8).checked_add(n)?),
			_ => a = a.checked_add(8 + n.checked_add(3)? / 4 * 4)?,
		}
	}
}

/// 0x4231a8.
fn crc(b: &[u8]) -> u16 {
	let mut v = 0xedb8_8320u32;
	for &x in b {
		v ^= u32::from(x) << 8;
		for _ in 0..8 {
			v = if v & 0x8000 != 0 { v << 1 ^ 0x1f45 } else { v << 1 };
		}
	}
	v as u16
}

#[cfg(test)]
mod tests {
	#[test]
	fn the_launcher_s_list() {
		assert_eq!(super::listed(r#"{"installs":[{"folder": "E:\\a \"b\"", "x":1},{"folder":"/home/p"}]}"#), ["E:\\a \"b\"", "/home/p"]);
	}
}
