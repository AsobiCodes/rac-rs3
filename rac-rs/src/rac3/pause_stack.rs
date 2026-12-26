//! [PC] [b21 M] R&C3's pause page STACK and which pictures belong to the Modern 2.0 pause root
//! Build 20 drew the
//! root page while the NEWEST field had the root record active, and the first pause of a level found the root record only at the
//! next 25-field rescan: the retail root showed for up to 19 fields on opening, one field when the pause closed (the game thread is a
//! field ahead of the picture), at a pick (root -> Weapons) and at the PC page's close; the opening / closing dims too. Here each
//! field classes the page the game is on (state before the field = the state the picture of the NEXT field was drawn from), and the
//! window decides per PICTURE (`Ring`, by the GS field it shows).
//!
//! - The page stack: 4 base page records then the top pause page (0 = no pause): Veldin 0x25911c {0x1e02f0, 0x1e03f8, 0x1e0480,
//!   0x1e0518, TOP at +0x10}; level 14 0x2579dc, 18 0x25919c, 20 0x2582dc, 22 0x257f5c, 28 0x25639c, 12 0x258e5c, 16 0x25875c,
//!   29 0x258c5c. Found by shape: 4 consecutive page-record pointers ({+4 handler in
//!   level code, +0x18 = 1}) NOT 0x20 apart (the page pools next to it are runs of 4 records 0x20 apart).
//! - Opening (Start): TOP 0 -> the OPENER record (Veldin 0x1e05f0, handler 0x47df40) for 2 fields (the pictures are the dimmed
//!   frozen frame) -> the root record (0x1e0668, +0 = 1; the menu). The opener and the root record are allocated in the Start field
//!   of the level's first pause.
//! - Closing (Start / Triangle on the root): root +0 = 0 with TOP still the root (the picture still shows the menu) -> the CLOSER
//!   record (0x1e0610, handler 0x47e7c8, an empty function) for 1 field -> TOP 0; the picture after that field is one more dim.
//! - Picture P (GS field P) is drawn by the field that starts from the state before field P - 1: d152 / d153 opener = f153 / f154
//!   dim, d154 root = f155 menu, d200 root = f201 menu, d202 closer = f203 dim, d203 TOP 0 = f204 dim (the trailing dim), f205 play.
//! - The opener and closer handlers sit at fixed distances before the root handler in every level's code (Veldin 0x47f520 - 0x15e0 /
use crate::pause_root::rd;

/// The page stack's base records and its top slot.
pub const BASE: u32 = 4;
pub const TOP_OFF: u32 = 0x10;
/// Root handler minus the opener / closer handler [C].
pub const OPENER_BACK: u32 = 0x15e0;
pub const CLOSER_BACK: u32 = 0xd58;
/// Scans of one miss streak (as pause_root.rs) and fields between them.
pub const MAX_TRIES: u32 = 40;
pub const RESCAN_FIELDS: u64 = 25;

/// The Veldin opener handler 0x47df40, masked as pause_root.rs `SIG`.
pub const OPENER_SIG: [(u32, u32); 24] = [
	(0x27bd0000, 0xffff0000),
	(0x3c030000, 0xffff0000),
	(0xffb00000, 0xffff0000),
	(0xffb30000, 0xffff0000),
	(0x24700000, 0xffff0000),
	(0xffb60000, 0xffff0000),
	(0x0060982d, 0xffffffff),
	(0xffb10000, 0xffff0000),
	(0xffb20000, 0xffff0000),
	(0xffb40000, 0xffff0000),
	(0xffb50000, 0xffff0000),
	(0xffb70000, 0xffff0000),
	(0xffbf0000, 0xffff0000),
	(0x92020000, 0xffff0000),
	(0x10400004, 0xffffffff),
	(0x0080b02d, 0xffffffff),
	(0x92020000, 0xffff0000),
	(0x104000cd, 0xffffffff),
	(0x26620000, 0xffff0000),
	(0x0c000000, 0xfc000000),
	(0x3c140000, 0xffff0000),
	(0x0c000000, 0xfc000000),
	(0x3c170000, 0xffff0000),
	(0x0c000000, 0xfc000000),
];

/// The Veldin closer handler 0x47e7c8 (an empty function `jr ra; nop`, then the code after it), masked the same way.
pub const CLOSER_SIG: [(u32, u32); 24] = [
	(0x03e00008, 0xffffffff),
	(0x00000000, 0xffffffff),
	(0x27bd0000, 0xffff0000),
	(0x3c020000, 0xffff0000),
	(0xffb00000, 0xffff0000),
	(0xffb10000, 0xffff0000),
	(0x24500000, 0xffff0000),
	(0xffb20000, 0xffff0000),
	(0x0080882d, 0xffffffff),
	(0xffbf0000, 0xffff0000),
	(0x8e030000, 0xffff0000),
	(0x10600016, 0xffffffff),
	(0x0040902d, 0xffffffff),
	(0x8e020000, 0xffff0000),
	(0x10430013, 0xffffffff),
	(0x00000000, 0xffffffff),
	(0x0c000000, 0xfc000000),
	(0x24040000, 0xffff0000),
	(0x8e040000, 0xffff0000),
	(0x3c020000, 0xffff0000),
	(0x24420000, 0xffff0000),
	(0x24050000, 0xffff0000),
	(0x00822021, 0xffffffff),
	(0x3c030000, 0xffff0000),
];

/// The whole masked signature matches at `a`.
pub fn sig_at(ram: &[u8], sig: &[(u32, u32)], a: u32) -> bool {
	sig.iter().enumerate().all(|(i, &(v, m))| rd(ram, a + 4 * i as u32).is_some_and(|w| w & m == v))
}

/// The opener and closer handlers of the root handler `root_h` (each 0 when its signature is not there).
pub fn trans_handlers(ram: &[u8], root_h: u32) -> (u32, u32) {
	let at = |back: u32, sig: &[(u32, u32)]| root_h.checked_sub(back).filter(|&a| sig_at(ram, sig, a)).unwrap_or(0);
	(at(OPENER_BACK, &OPENER_SIG), at(CLOSER_BACK, &CLOSER_SIG))
}

/// A page record pointer: in the record range, aligned, +4 a level-code address, +0x18 = 1.
pub fn is_rec(ram: &[u8], p: u32) -> bool {
	let (lo, hi) = crate::modern_open::RECORD_RANGE;
	(lo..hi).contains(&p) && p & 3 == 0 && rd(ram, p + 0x18) == Some(1) && rd(ram, p + 4).is_some_and(|h| crate::modern_open::CODE_RANGES.iter().any(|&(a, b)| (a..b).contains(&h)))
}

/// The base of a stack at `a`: 4 records, no two neighbours 0x20 apart (a pool), no record right before.
pub fn stack_at(ram: &[u8], a: u32) -> bool {
	let p: Vec<u32> = (0..BASE).filter_map(|i| rd(ram, a + 4 * i)).collect();
	p.len() == BASE as usize && p.iter().all(|&r| is_rec(ram, r)) && p.windows(2).all(|w| w[1].wrapping_sub(w[0]) != 0x20) && !a.checked_sub(4).and_then(|b| rd(ram, b)).is_some_and(|r| is_rec(ram, r))
}

/// The first stack in `range`.
pub fn find_stack(ram: &[u8], range: (u32, u32)) -> Option<u32> {
	let (lo, hi) = ((range.0 & !3) as usize, (range.1 as usize).min(ram.len()));
	if hi < lo + 4 * BASE as usize {
		return None;
	}
	let (rlo, rhi) = crate::modern_open::RECORD_RANGE;
	ram[lo..hi - 4 * BASE as usize].chunks_exact(4).enumerate().find_map(|(i, b)| {
		let w = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
		let a = (lo + 4 * i) as u32;
		((rlo..rhi).contains(&w) && stack_at(ram, a)).then_some(a)
	})
}

/// The page the game is on before a field.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Class {
	/// No pause page (or the stack is not known).
	#[default]
	None,
	/// The root (active, or still the top page while it closes / hands over to a sub page).
	Root,
	/// The opener / closer (the dimmed frozen frame).
	Trans,
	/// Any other pause page (Missions, Weapons, Options, ...): the retail one.
	Sub,
}

/// The class from the top page `top` (0 = none) and the root record's active flag. `hs` = (root, opener, closer) handlers (0 =
/// unknown). Pure.
pub fn class(ram: &[u8], top: Option<u32>, root_up: bool, hs: (u32, u32, u32)) -> Class {
	if root_up {
		return Class::Root;
	}
	let Some(t) = top.filter(|&t| t != 0) else { return Class::None };
	match rd(ram, t + 4) {
		Some(h) if h != 0 && h == hs.0 => Class::Root,
		Some(h) if h != 0 && (h == hs.1 || h == hs.2) => Class::Trans,
		_ => Class::Sub,
	}
}

/// Field by field: whether the picture drawn from a class belongs to the modern root.
#[derive(Clone, Copy, Debug, Default)]
pub struct Own {
	prev: Class,
	/// The pause left a retail sub page (its closing dims are retail's).
	from_sub: bool,
}

impl Own {
	/// A recognized child closes through the same transition as the root.
	/// An unknown child still owns its retail slide and trailing dim.
	pub fn page(&mut self, class: Class, handled: bool) -> bool {
		self.step(if handled { Class::Root } else { class })
	}

	/// The class of the state before field k -> the picture of field k + 1 is the modern root's: the root, the opening / closing
	/// dims of a root session and the one trailing dim after the closer.
	pub fn step(&mut self, c: Class) -> bool {
		let owned = match c {
			Class::Root => true,
			Class::Trans => !self.from_sub,
			Class::Sub => false,
			Class::None => self.prev == Class::Trans && !self.from_sub,
		};
		match c {
			Class::Root => self.from_sub = false,
			Class::Sub => self.from_sub = true,
			Class::None => self.from_sub = false,
			Class::Trans => {}
		}
		self.prev = c;
		owned
	}
}

/// The finding: the stack base and the transition handlers of the current root handler.
#[derive(Default)]
pub struct Finder {
	base: u32,
	scan: Option<u64>,
	r#gen: u64,
	tries: u32,
	hs: (u32, u32, u32),
}

impl Finder {
	/// The top page this field (None = no stack known), finding the stack on the way (at most `MAX_TRIES` scans per code load).
	pub fn top(&mut self, ram: &[u8], field: u64, code_gen: u64) -> Option<u32> {
		if code_gen != self.r#gen {
			(self.r#gen, self.tries, self.scan) = (code_gen, 0, None);
		}
		if self.base == 0 || !stack_at(ram, self.base) {
			self.base = 0;
			let due = self.scan.is_none_or(|l| field < l || field >= l + RESCAN_FIELDS);
			if self.tries >= MAX_TRIES || !due {
				return None;
			}
			(self.tries, self.scan) = (self.tries + 1, Some(field));
			self.base = find_stack(ram, crate::modern_open::RECORD_RANGE)?;
			self.tries = 0;
			if std::env::var_os("RAC3_LOG").is_some() {
				eprintln!("rac3: pause stack at {:#x} (field {field})", self.base);
			}
		}
		rd(ram, self.base + TOP_OFF)
	}

	/// The (root, opener, closer) handlers for the root handler `root_h` (signatures checked once per handler).
	pub fn handlers(&mut self, ram: &[u8], root_h: u32) -> (u32, u32, u32) {
		if root_h != self.hs.0 || (root_h != 0 && self.hs.1 == 0 && self.hs.2 == 0) {
			let (o, c) = if root_h == 0 { (0, 0) } else { trans_handlers(ram, root_h) };
			self.hs = (root_h, o, c);
		}
		self.hs
	}

	#[cfg_attr(not(test), allow(dead_code))]
	pub fn base(&self) -> u32 {
		self.base
	}
}

/// [P90 UI] The tab page shown last, by its root row's text id. L2 / R2 go from page to page and leave the root's own cursor on the
/// row that was picked first; Back must bring the root up on the page the player left.
#[derive(Default)]
pub struct LastTab(Option<u32>);

impl LastTab {
	/// Each field: `up` = the root is up, `top` = the stack's top page (0: no pause), `tab` = the text id of the tab page on top.
	pub fn field(&mut self, up: bool, top: u32, tab: Option<u32>) {
		if up {
			return; // the root takes it
		}
		if top == 0 {
			self.0 = None;
		} else if tab.is_some() {
			self.0 = tab;
		}
	}

	/// The root comes up: the row to stand on (once; None = the game's own cursor).
	pub fn take(&mut self, mut rows: impl Iterator<Item = u32>) -> Option<usize> {
		let t = self.0.take()?;
		rows.position(|r| r == t)
	}
}

/// The owned flag of the last fields, by field (the window looks up the field its picture was drawn from).
pub struct Ring {
	e: [(u64, bool); 64],
}

impl Default for Ring {
	fn default() -> Self {
		Ring { e: [(u64::MAX, false); 64] }
	}
}

impl Ring {
	pub fn put(&mut self, field: u64, owned: bool) {
		self.e[(field % 64) as usize] = (field, owned);
	}

	pub fn get(&self, field: u64) -> Option<bool> {
		let (f, o) = self.e[(field % 64) as usize];
		(f == field).then_some(o)
	}
}

#[cfg(test)]
#[path = "pause_stack_tests.rs"]
mod tests;
