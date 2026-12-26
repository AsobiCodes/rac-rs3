//! [PC] [b23 P2c] R&C3's Modern 2.0 Weapons grid, GAME-THREAD side. Like modern2_help.rs the retail page keeps running underneath;
//! this reads it; [b36 NM4] NATIVE: no pad pulses (the Drive is gone). While the page's input handler carries our hand (nm4_grid.rs)
//! the grid's pad bits never reach retail; a move / pick / back / tab is the game's own code run from inside that handler, one tick
//! each; retail's bank sounds are hushed. [b37 NM5] Quick Select: fully native (nm5_qs.rs: moves, slot, ring, assignment, mouse).
//! - page = pause stack top whose handler is root + 0x55d8 (Weapons; Gadgets +0x7638, Items +0xcf80 are NOT drawn yet);
//! - retail cursor (x 0..9, y 0..1) = the unique word run {x, y, x, y} preceded by {ptr, 0}, at 0x1d841c (level 2) / 0x1d84dc (level 14);
//! - the retail grid is the owned weapons packed from the left (cell = y * 10 + x); empty cells show "---" in the text buffers;
//! - item records (0xf0 each, +0 kind 1 = weapon, +1 tier, +4 name text id, +0x8a max ammo) at T + 0xf0 * item, T found by the
//!   kind / tier pattern of the base weapons; owned byte 0x142ca0 + item, ammo u32 0x1427f0 + 4 * item, current record 0x1425c0 + item;
//! - text buffers "Ammo: 021/035" 0x1df150, "LV 2" 0x1df168, "Power: 50" 0x1df170, "Next: 147/250" 0x1df190.
//! [b37 NM5] the cell ORDER is retail's own (Weapons lookup table, nm4_grid::weapons_item); the old guess (acquisition list, ring, id)
//! is only the fallback when the Weapons handler is not decoded.
use crate::modern2_optlist::set_pending_tab;
use crate::scan_gate::Gate;
use crate::pause_root::{decode, find_text_anchor, rd, text, text_table, TEXT_RANGE};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

mod live;

pub const WEAPONS_OFF: u32 = 0x55d8;
/// [b23 P2d] Gadgets page handler offset (rec 0x1df1b0) and its cursor marker: the cursor word pair (x 0..4, y 0..1) sits 8 bytes after the
/// word holding root + 0x11bfd8 (the page's second handler, 0x571c00 on level 2) [C dumps d296..d342].
pub const GADGETS_OFF: u32 = 0x7638;
/// [b24 P2e] Quick Select page handler offset (rec 0x1df1d0); its cursor (x 0..4, y 0..3) sits 4 bytes after the word root + 0x11bfd8 [C dumps qsA / qsB: x 0 -> 1 at 0x1d87a0 after a Right press].
pub const QUICK_OFF: u32 = 0x8d28;
const GADGET_MARK: u32 = 0x11_bfd8;
pub const COLS: usize = 10;
pub const CELLS: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Kind {
	#[default]
	Weapons,
	Gadgets,
	/// [b24 P2e] Items page (modern2_items.rs): 5 x 2 plates, only the selected item is read.
	Items,
	/// [b24 P2e] Quick Select page: 5 x 4 owned weapons + the 8-slot ring (ring 1 at RING1).
	Quick,
}

impl Kind {
	/// Retail cursor columns (Weapons 10 x 2, Gadgets 5 top + 4 bottom).
	pub fn cols(self) -> usize {
		match self {
			Kind::Weapons => COLS,
			Kind::Gadgets | Kind::Items | Kind::Quick => 5,
		}
	}
	/// Plates drawn.
	pub fn cells(self) -> usize {
		match self {
			Kind::Weapons => CELLS,
			Kind::Gadgets => 9,
			Kind::Items => 10,
			Kind::Quick => crate::nm5_qs::CELLS, // [b37 NM5] grid 0 (5 x 4) + grid 1 (4 x 2)
		}
	}
}
const OWNED: u32 = 0x14_2ca0;
const AMMO: u32 = 0x14_27f0;
const SLOT: u32 = 0x14_25c0;
const ACQ: u32 = 0x14_2670;
const RING1: u32 = 0x1d_4c60;
const REC: u32 = 0xf0;
const BASES: [u32; 8] = [0x27, 0x2f, 0x37, 0x3f, 0x47, 0x4f, 0x77, 0x7f];

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Cell {
	pub item: u32,
	pub model: Option<u16>,
	pub name: String,
	pub tier: u8,
	pub ammo: Option<(u32, u32)>,
	/// The level a mod gives it, of the same moment as the rest.
	pub level: Option<String>,
}

impl Cell {
	/// The level a page writes: a mod's own ("LV 16"), else the game's "V4".
	pub fn label(&self) -> String {
		self.level.clone().unwrap_or_else(|| format!("V{}", u32::from(self.tier) + 1))
	}

	/// The name a page writes: without the game's version beside a mod's level.
	pub fn title(&self) -> &str {
		if self.level.is_some() { crate::arsenal::bare_name(&self.name) } else { &self.name }
	}
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Facts {
	/// Retail cursor (x, y).
	pub cur: (usize, usize),
	pub cells: Vec<Cell>,
	pub kind: Kind,
	/// Items page texts (counters, bolts, name).
	pub items: Option<crate::modern2_items::Items>,
	/// Quick Select ring 1: item id per slot (0 = empty).
	pub ring: Vec<u32>,
	/// Description of the selected cell (the retail page's own text, "" when not found).
	pub desc: String,
	/// Retail text buffers of the selection (dashes when empty).
	pub ammo: String,
	/// [b37 NM5] Quick Select: the ring slot the next assignment goes to, and which ring (0 / 1) `ring` is.
	pub slot: usize,
	pub ring_sel: u32,
	pub level_txt: String,
	pub mods_label: Option<String>,
	pub power: String,
	pub next: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Req {
	Cell(usize, bool),
	Slot(usize),
	Ring,
	Back,
	Tab(usize),
}

pub fn is_weapons(ram: &[u8], top: u32, root_h: u32) -> bool {
	page_kind(ram, top, root_h) == Some(Kind::Weapons)
}

pub fn page_kind(ram: &[u8], top: u32, root_h: u32) -> Option<Kind> {
	if root_h == 0 || top == 0 {
		return None;
	}
	match rd(ram, top + 4)?.wrapping_sub(root_h) {
		WEAPONS_OFF => Some(Kind::Weapons),
		GADGETS_OFF => Some(Kind::Gadgets),
		crate::modern2_items::ITEMS_OFF => Some(Kind::Items),
		QUICK_OFF => Some(Kind::Quick),
		// [b73 M] Not a grid page. (b70 M1 logged every other pause page here as "has no modern page": the root (+0), Missions
		// (+0xeba0), the Galactic Map (+0xab80) and the Arena picker (+0x16eb0) all have one. pause_root.rs `field` logs real misses.)
		_ => None,
	}
}

/// The Gadgets cursor (address of x).
pub fn find_gadget_cursor(ram: &[u8], root_h: u32) -> Option<u32> {
	let w = |a: u32| rd(ram, a).unwrap_or(u32::MAX);
	(0x1c_0020u32..0x1f_0000).step_by(4).find(|&a| w(a - 8) == root_h + GADGET_MARK && w(a) < 5 && w(a + 4) < 2)
}

/// The Quick Select cursor (address of x): the word before it is the page's second handler, 8 bytes before that the preview handler [C qsA/qsB].
pub fn find_quick_cursor(ram: &[u8], root_h: u32) -> Option<u32> {
	let w = |a: u32| rd(ram, a).unwrap_or(u32::MAX);
	(0x1c_0020u32..0x1f_0000).step_by(4).find(|&a| w(a - 4) == root_h + GADGET_MARK && w(a - 8) == root_h + 0x10_93d8 && w(a) < 5 && w(a + 4) < 4)
}

/// The owned gadgets (item record +8 = 3, kind 0) in display order [?]: sorted by the record's byte 2 (Thruster-Pack 10, Heli-Pack 9),
/// packed to the right of the bottom row (cells 5..9). Only two gadgets seen, so the real slot rule is not proven.
pub fn gadget_cells(ram: &[u8], t: u32, names: Option<(u32, u32)>) -> Vec<Cell> {
	let key = |i: u32| b(ram, t + REC * i + 2);
	let mut own: Vec<u32> = (1..0xa0u32).filter(|&i| b(ram, OWNED + i) != 0 && b(ram, t + REC * i) == 0 && b(ram, t + REC * i + 8) == 3).collect();
	own.sort_by_key(|&i| std::cmp::Reverse(key(i)));
	own.truncate(4);
	let mut out = vec![Cell::default(); 9];
	let first = 9 - own.len();
	for (k, &i) in own.iter().enumerate() {
		let id = rd(ram, t + REC * i + 4).unwrap_or(0);
		let name = names.and_then(|(s, n)| text(ram, s, n, id)).unwrap_or_else(|| format!("#{i:x}"));
		out[first + k] = Cell { item: i, name, tier: 0, ammo: None, model: model_class(ram, t + REC * i), level: None };
	}
	out
}

/// The retail description of `name`: the level keeps the selected item's name as ASCII with its description 0x80 bytes later [C d324].
pub fn find_desc(ram: &[u8], name: &str) -> String {
	let n = name.as_bytes();
	if n.len() < 3 {
		return String::new();
	}
	let (lo, hi) = (0x20_0000usize, 0x40_0000usize.min(ram.len()));
	let Some(at) = ram.get(lo..hi).and_then(|m| m.windows(n.len() + 1).position(|w| &w[..n.len()] == n && w[n.len()] == 0)) else { return String::new() };
	let d = lo + at + 0x80;
	let s = ram.get(d..(d + 0x100).min(ram.len())).map(decode).unwrap_or_default();
	if s.chars().next().is_some_and(|c| c.is_alphanumeric()) { s } else { String::new() }
}

/// The retail cursor word run (address of x).
pub fn find_cursor(ram: &[u8]) -> Option<u32> {
	let w = |a: u32| rd(ram, a).unwrap_or(u32::MAX);
	let ptr = |v: u32| (0x10_0000..0x200_0000).contains(&v);
	(0x1c_0010u32..0x1f_0000).step_by(4).find(|&a| {
		let (x, y) = (w(a), w(a + 4));
		x < COLS as u32 && y < 2 && w(a + 8) == x && w(a + 12) == y && w(a - 4) == 0 && ptr(w(a - 8)) && ptr(w(a - 12)) && w(a + 16) > 0x3000_0000
	})
}

fn b(ram: &[u8], a: u32) -> u8 {
	ram.get(a as usize).copied().unwrap_or(0)
}

/// The item record table: the lowest T where every base weapon's V1 and V4 records read kind 1 / tier 0 and 3.
pub fn find_table(ram: &[u8]) -> Option<u32> {
	(0x20_0000u32..0x70_0000).step_by(4).find(|&t| table_ok(ram, t))
}

fn table_ok(ram: &[u8], t: u32) -> bool {
	BASES.iter().all(|&it| [0u32, 3].iter().all(|&k| b(ram, t + REC * (it + k)) == 1 && b(ram, t + REC * (it + k) + 1) == k as u8))
}

/// The kind/tier pattern repeats every eight records. Absolute V2 links distinguish
/// the real start of the table from a shifted match or a partially loaded overlay.
pub(crate) fn refill_table_ok(ram: &[u8], t: u32) -> bool {
	(0x20_0000..0x70_0000).contains(&t) && table_ok(ram, t)
		&& BASES.iter().all(|&i| rd(ram, t + REC * i + 0x46) == Some(i + 1))
}

/// For writes require the exact active record, never the grid's display fallback.
/// Some upgrades live outside the base item's eight-record block.
pub(crate) fn refill_capacity(ram: &[u8], t: u32, i: u32) -> Option<u32> {
	let current = u32::from(b(ram, SLOT + i));
	let mut id = i;
	for tier in 0..=7 {
		if !(1..0xff).contains(&id) { return None; }
		let rec = t + REC * id;
		if b(ram, rec) != 1 || b(ram, rec + 1) != tier { return None; }
		if id == current {
			// Only priced, finite ammo. Special inventory also contains 0xefff and 0xffff.
			let max = rd(ram, rec + 0x88)? >> 16;
			return (rd(ram, rec + 0x84)? & 0xffff != 0 && (1..0xffff).contains(&max)).then_some(max);
		}
		id = rd(ram, rec + 0x46)? & 0xffff;
	}
	None
}

fn ascii(ram: &[u8], a: u32) -> String {
	ram.get(a as usize..(a as usize + 0x20).min(ram.len())).map(decode).unwrap_or_default()
}

/// [b31 LA] The four panel texts by their shape, so they match in every game language
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
	/// "Label: n/m"
	Frac,
	/// "Label: n"
	Num,
	/// "Label n"
	Level,
}

/// Whether `s` is a panel text of shape `sh`: a short word, then the digits (or dashes of an empty cell).
fn shaped(s: &str, sh: Shape) -> bool {
	let (label, rest) = match sh {
		Shape::Level => match s.rsplit_once(' ') {
			Some(p) => p,
			None => return false,
		},
		_ => match s.split_once(':') {
			Some(p) => p,
			None => return false,
		},
	};
	let word = !label.is_empty() && label.chars().count() <= 16 && label.chars().next().is_some_and(char::is_alphabetic) && !label.contains(|c: char| c.is_ascii_digit() || c == '/');
	let rest = rest.trim();
	let digits = |t: &str| !t.is_empty() && t.chars().all(|c| c.is_ascii_digit() || c == '-');
	word && match sh {
		Shape::Frac => rest.split_once('/').is_some_and(|(a, b)| digits(a.trim()) && digits(b.trim())),
		Shape::Num | Shape::Level => digits(rest),
	}
}

/// The retail text buffer at `a` only when it holds the page's own words (`sh`; the dashes of an empty cell pass too). On Veldin the
/// buffers sit elsewhere and `a` holds floats (the panel showed the glyphs "x#>"): empty then.
fn tagged(ram: &[u8], a: u32, sh: Shape) -> String {
	let a = a + text_shift(ram);
	let s = ascii(ram, a);
	if shaped(&s, sh) || (!s.is_empty() && s.chars().all(|c| c == '-' || c == ' ')) { s } else { String::new() }
}

/// [b31 MP] The four panel buffers keep their layout (Ammo +0, LV +0x18, Power +0x20, Next +0x40) but their base moves with the level:
/// 0x1df150 on Florana, 0x1e07d0 on Veldin [C ram dump of states_l1_2640_w2]. Offset of the real base from 0x1df150, found by a scan
/// of the 0x1c0000..0x200000 window for the three shapes Frac / Num / Frac at those spacings (no English words: [b31 LA]) and cached
/// while it still matches.
fn text_shift(ram: &[u8]) -> u32 {
	static SHIFT: AtomicU32 = AtomicU32::new(0);
	const BASE: u32 = 0x1d_f150;
	let ok = |a: u32| shaped(&ascii(ram, a), Shape::Frac) && shaped(&ascii(ram, a + 0x20), Shape::Num) && shaped(&ascii(ram, a + 0x40), Shape::Frac);
	let cached = SHIFT.load(Ordering::Relaxed);
	if ok(BASE.wrapping_add(cached)) {
		return cached;
	}
	let found = (0x1c_0000u32..0x20_0000).step_by(16).find(|&a| ok(a)).map_or(0, |a| a.wrapping_sub(BASE));
	SHIFT.store(found, Ordering::Relaxed);
	found
}

/// The owned base weapons in cell order.
pub fn owned_weapons(ram: &[u8], t: u32) -> Vec<u32> {
	let weapon = |i: u32| i > 0 && i < 0xa0 && b(ram, OWNED + i) != 0 && b(ram, t + REC * i) == 1 && b(ram, t + REC * i + 1) == 0;
	let mut out: Vec<u32> = Vec::new();
	let acq = (0..CELLS as u32).map_while(|k| rd(ram, ACQ + 4 * k).filter(|&v| v != 0 && v < 0xa0));
	let ring = (0..16u32).filter_map(|k| rd(ram, RING1 + 4 * k));
	for i in acq.chain(ring).chain(1..0xa0) {
		if weapon(i) && !out.contains(&i) {
			out.push(i);
		}
	}
	out.truncate(CELLS);
	out
}

pub fn cells(ram: &[u8], t: u32, names: Option<(u32, u32)>) -> Vec<Cell> {
	owned_weapons(ram, t).into_iter().map(|i| cell_for(ram, t, names, i)).collect()
}

/// [b37 NM5] The Weapons plates in retail's own cell order: plate i = cell (x = i % 10, y = i / 10), its item read through the
/// Weapons page's own lookup table (nm4_grid::weapons_item); a weapon not owned is an empty plate. Cross on the gold plate equips it.
pub fn retail_weapon_cells(ram: &[u8], t: u32, names: Option<(u32, u32)>) -> Vec<Cell> {
	(0..CELLS as u32)
		.map(|i| match crate::nm4_grid::weapons_item(ram, i % COLS as u32, i / COLS as u32) {
			Some(it) if it != 0 && b(ram, OWNED + it) != 0 => cell_for(ram, t, names, it),
			_ => Cell::default(),
		})
		.collect()
}

pub(crate) fn model_class(ram: &[u8], record: u32) -> Option<u16> {
	u16::try_from(rd(ram, record.checked_add(0x10)?)?).ok().filter(|&id| id != 0)
}

/// [b70 M2] The ammo pair a plate shows: infinite ammo (debug F6, Ammo Max, the 0xffff fill) leaves the word above the weapon's
/// maximum ("65535 / 175"); as R&C1 / R&C2 show full ammo, the count never goes above the maximum.
pub fn shown_ammo(n: u32, max: u32) -> (u32, u32) {
	if max > 0 { (n.min(max), max) } else { (n.min(0xffff), max) }
}

/// The plate of item `i` (its current upgrade record's name, tier, ammo).
pub fn cell_for(ram: &[u8], t: u32, names: Option<(u32, u32)>, i: u32) -> Cell {
	// Most tiers are consecutive but the Mega links can leave the block.
	let slot = u32::from(b(ram, SLOT + i));
	let own = crate::arsenal::own(i).filter(|(r, _)| b(ram, t + REC * r) == 1);
	let cur = if let Some((r, _)) = own { r } else if slot != 0 && slot < 255 && b(ram, t + REC * slot) == 1 { slot } else { i };
	let rec = t + REC * cur;
	let tier = b(ram, rec + 1);
	let id = rd(ram, rec + 4).unwrap_or(0);
	let name = names.and_then(|(s, n)| text(ram, s, n, id)).unwrap_or_else(|| format!("#{i:x}"));
	let max = ram.get(rec as usize + 0x8a..rec as usize + 0x8c).map_or(0, |s| u32::from(u16::from_le_bytes([s[0], s[1]])));
	let max = own.map_or(max, |(_, o)| if max > 0 { o.max } else { 0 });
	let ammo = (max > 0 || rd(ram, rec + 0x84).is_some_and(|v| v & 0xffff != 0)).then(|| shown_ammo(crate::arsenal::rounds(i, rd(ram, AMMO + 4 * i).unwrap_or(0)), max));
	Cell { item: i, name, tier, ammo, model: model_class(ram, rec), level: crate::arsenal::own_level(i) }
}

#[derive(Default)]
struct State {
	cursor: u32,
	kind: Kind,
	desc: (String, String),
	slots: u32,
	table: u32,
	names: Option<(u32, u32)>,
	/// [b26 R] Limiters of the full-RAM scans (reset when the page closes).
	g_cursor: Gate,
	g_table: Gate,
	g_names: Gate,
	g_desc: Gate,
	g_slots: Gate,
	seq: u32,
	prev: u16,
	was_up: bool,
	eat: u16,
	/// [b73 M3] The field this page was first seen (0 = not yet): its scans retry every field for the first PAGE_SETTLE fields
	/// (a miss backs off 8+ fields; the body stayed empty for 4..8 fields at every tab change, a frame without page content).
	since: u64,
}

const PAGE_SETTLE: u64 = 16;

static STATE: Mutex<Option<State>> = Mutex::new(None);
static FACTS: Mutex<Option<Facts>> = Mutex::new(None);
static REQ: Mutex<Option<(u32, Req)>> = Mutex::new(None);
static SEQ: AtomicU32 = AtomicU32::new(0);
static RING: Mutex<Option<crate::pause_root::stack::Ring>> = Mutex::new(None);

fn lock<T>(m: &'static Mutex<T>) -> std::sync::MutexGuard<'static, T> {
	m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Game thread, per field from pause_root.rs `field` (twin of modern2_help::field). True = this field's picture is the grid page's.
pub fn field(ram: &[u8], field: u64, top: u32, root_h: u32, modern: bool, shut: bool, buttons: &mut u16) -> bool {
	let mut g = lock(&STATE);
	let st = g.get_or_insert_with(State::default);
	if modern && root_h!=0 { crate::pc_save::bank(ram,root_h); }
    let kind = if modern { page_kind(ram, top, root_h) } else { None };
	let on = kind.is_some();
	lock(&RING).get_or_insert_with(Default::default).put(field, on);
	if !on || rd(ram, top) != Some(1) {
		*st = State::default();
		lock(&REQ).take();
		*lock(&FACTS) = None;
		crate::nm4_grid::set_up(false);
		return on;
	}
	let kind = kind.unwrap_or_default();
	ROOT.store(root_h, Ordering::Relaxed);
	if st.kind != kind {
		*st = State {kind, ..Default::default()};
	}
	if kind == Kind::Items {
		return items_field(ram, st, field, buttons, shut);
	}
	if kind == Kind::Quick && quick_field(ram, st, field, root_h, buttons, shut) {
		return true;
	}
	let grid = live::Grid::read(ram, root_h);
	if let Some(c) = grid.and_then(|g| g.cursor(ram,kind)) {
		st.cursor = c;
	} else if kind == Kind::Gadgets {
		if st.cursor == 0 || rd(ram, st.cursor - 8) != Some(root_h + GADGET_MARK) {
			st.cursor = st.g_cursor.run(field, || find_gadget_cursor(ram, root_h)).unwrap_or(0);
		}
	} else if kind == Kind::Quick {
		if st.cursor == 0 || rd(ram, st.cursor - 4) != Some(root_h + GADGET_MARK) {
			st.cursor = st.g_cursor.run(field, || find_quick_cursor(ram, root_h)).unwrap_or(0);
		}
	} else if st.cursor == 0 || rd(ram, st.cursor + 8) != rd(ram, st.cursor) {
		st.cursor = st.g_cursor.run(field, || find_cursor(ram)).unwrap_or(0);
	}
	live::tables(st,ram,root_h,field,grid);
	if st.cursor == 0 || st.table == 0 {
		if st.since == 0 { st.since = field; }
		if field.saturating_sub(st.since) < PAGE_SETTLE {
			(st.g_cursor, st.g_table, st.g_names, st.g_desc, st.g_slots) = Default::default();
		}
		*lock(&FACTS) = None;
		return true;
	}
	let cur = (rd(ram, st.cursor).unwrap_or(0) as usize, rd(ram, st.cursor + 4).unwrap_or(0) as usize);
	if !st.was_up {
		st.was_up = true;
		st.eat = *buttons;
	}
	st.eat &= *buttons;
	*buttons &= !st.eat;
	native_input(ram, st, root_h, kind, cur, shut, buttons);
	let cells = match kind {
		Kind::Gadgets => grid.and_then(|g| g.gadgets(ram, st.names)).unwrap_or_else(|| gadget_cells(ram, st.table, st.names)),
		Kind::Weapons if crate::nm4_grid::weapons_table().is_some() => retail_weapon_cells(ram, st.table, st.names),
		_ => cells(ram, st.table, st.names),
	};
	let selected = cells.get(cur.1 * kind.cols() + cur.0).filter(|c| c.item != 0);
	let name = selected.map(|c| c.name.clone()).unwrap_or_default();
	// A miss is remembered under its name and retried on the gate's schedule only.
	if st.desc.0 != name {
		st.g_desc = Gate::default();
		st.desc = (name.clone(), String::new());
		let d = live::description(ram, st, selected).unwrap_or_else(|| find_desc(ram, &name));
		st.g_desc.note(field, !d.is_empty());
		st.desc.1 = d;
	} else if st.desc.1.is_empty() && !name.is_empty() && st.g_desc.due(field) {
		let d = live::description(ram, st, selected).unwrap_or_else(|| find_desc(ram, &name));
		st.g_desc.note(field, !d.is_empty());
		st.desc.1 = d;
	}
	let ring = if kind == Kind::Quick { (0..8u32).map(|k| rd(ram, RING1 + 4 * k).unwrap_or(0)).collect() } else { Vec::new() };
	// [b31 MP] On Veldin the retail page never fills its buffers (they keep the "---" of an empty cell [C ramv2 dump]): for an owned
	// weapon dashes are no value, so the panel falls back to the record (LV) or shows nothing.
	let sel = cells.get(cur.1 * kind.cols() + cur.0).map(|c| c.item);
	let on_item = selected.is_some();
	let real = |t: String| if on_item && (t.starts_with('-') || t.ends_with("--")) { String::new() } else { t };
	let level = selected.and_then(|c| c.level.clone());
	*lock(&FACTS) = Some(Facts {
		cur,
		ring,
		kind,
		desc: st.desc.1.clone(),
		cells,
		ammo: real(tagged(ram, 0x1d_f150, Shape::Frac)),
		level_txt: level.unwrap_or_else(|| real(tagged(ram, 0x1d_f168, Shape::Level))),
		mods_label: (kind == Kind::Weapons && crate::retail_ui::active())
			.then(|| crate::retail_ui::screens::mods_label(ram, root_h)).flatten(),
		power: String::new(),
		next: String::new(),
		..Default::default()
	});
	if kind == Kind::Weapons {
		// [b32 SK] Power / Next from the record + XP table on every level (Veldin's retail buffers stay empty)
		let l = sel.and_then(|i| crate::sk_wp::lines(ram, st.table, st.names, i));
		if let Some(f) = lock(&FACTS).as_mut() {
			(f.power, f.next) = l.unwrap_or_else(|| (real(tagged(ram, 0x1d_f170, Shape::Num)), real(tagged(ram, 0x1d_f190, Shape::Frac))));
		}
	}
	true
}

/// [b37 NM5] The Quick Select page while its input handler Q carries the nm5_qs hand: cursor (grid, x, y), slot, ring and plates read
/// from Q's own words (retail's real grid tables: grid 0 = 20 plates, grid 1 = 8), input native. False: Q not hooked (old path).
fn quick_field(ram: &[u8], st: &mut State, field: u64, root_h: u32, buttons: &mut u16, shut: bool) -> bool {
	if !crate::nm3_hand::hooked(crate::nm5_qs::input_of(root_h)) {
		return false;
	}
	if !st.was_up {
		st.was_up = true;
		st.eat = *buttons;
	}
	st.eat &= *buttons;
	*buttons &= !st.eat;
	let req = lock(&REQ).take().filter(|(s, _)| *s != st.seq);
	if let Some((seq, _)) = req {
		st.seq = seq;
	}
	let Some(v) = crate::nm5_qs::input(ram, root_h, shut, buttons, req.map(|r| r.1)) else { return false };
	live::tables(st,ram,root_h,field,live::Grid::read(ram,root_h));
	if st.table == 0 {
		*lock(&FACTS) = None;
		return true;
	}
	if req.is_some() && std::env::var_os("RAC3_UI_FEED").is_some() {
		eprintln!("rac3: quick input field {field} ring {} slot {} cursor {:?} plates {:?}", v.sel, v.slot, v.cur, v.ring);
	}
	let cells: Vec<Cell> = v.items.iter().map(|&i| if i == 0 { Cell::default() } else { cell_for(ram, st.table, st.names, i) }).collect();
	let sel = crate::nm5_qs::index(v.cur.0, v.cur.1, v.cur.2).unwrap_or(0);
	let selected = cells.get(sel).filter(|c| c.item != 0);
	let name = selected.map(|c| c.name.clone()).unwrap_or_default();
	if st.desc.0 != name {
		st.g_desc = Gate::default();
		st.desc = (name.clone(), String::new());
		let d = live::description(ram, st, selected).unwrap_or_else(|| find_desc(ram, &name));
		st.g_desc.note(field, !d.is_empty());
		st.desc.1 = d;
	}
	let on_item = cells.get(sel).is_some_and(|c| c.item != 0);
	let level = cells.get(sel).and_then(|c| c.level.clone());
	let real = |t: String| if on_item && (t.starts_with('-') || t.ends_with("--")) { String::new() } else { t };
	*lock(&FACTS) = Some(Facts {
		cur: (sel % 5, sel / 5),
		ring: v.ring,
		slot: v.slot as usize,
		ring_sel: v.sel,
		kind: Kind::Quick,
		desc: st.desc.1.clone(),
		cells,
		ammo: real(tagged(ram, 0x1d_f150, Shape::Frac)),
		level_txt: level.unwrap_or_else(|| real(tagged(ram, 0x1d_f168, Shape::Level))),
		..Default::default()
	});
	true
}

/// [b24 P2e] The Items page's field. [b75 IT] cells, names and descriptions from retail's cell table, cursor = retail's word.
fn items_field(ram: &[u8], st: &mut State, field: u64, buttons: &mut u16, shut: bool) -> bool {
	if !st.was_up {
		st.was_up = true;
		st.eat = *buttons;
	}
	st.eat &= *buttons;
	*buttons &= !st.eat;
	let rcur = crate::nm4_grid::cursor(ram, crate::nm4_grid::Kind::Items).map(|(x, y)| (x as usize, y as usize));
	native_input(ram, st, st_root(), Kind::Items, rcur.unwrap_or((0, 0)), shut, buttons);
	if !crate::modern2_items::held(ram, st.slots) {
		st.slots = st.g_slots.run(field, || crate::modern2_items::find_slots(ram)).unwrap_or(0);
	}
	// [b75 IT] Every cell from retail's own table (modern2_items.rs `table`); the selected cell's name / description from its record;
	// the counter slots only for the counters and the bolts (blank until found).
	let root = st_root();
	let decoded = crate::modern2_items::table(ram, root).zip(crate::menu_sites::text_bank(ram, root));
	if st.slots == 0 && decoded.is_none() {
		*lock(&FACTS) = None;
		return true;
	}
	let mut it = if st.slots == 0 { Default::default() } else { crate::modern2_items::read(ram, st.slots) };
	let cur = rcur.unwrap_or(if it.name.is_empty() { (1, 0) } else { (0, 0) });
	if let Some((t, bank)) = decoded {
		use crate::modern2_items::{entries, game_text, LABEL_IDS};
		let all = entries(ram, t);
		// [P86 UI] An item that has a model shows it: the item record with the same name.
		if crate::orbit::enabled() {
			live::tables(st, ram, root, field, live::Grid::read(ram, root));
		}
		let table = st.table;
		let cells: Vec<Cell> = all
			.iter()
			.map(|e| e.map_or_else(Cell::default, |e| Cell { item: e.rec + 1, name: game_text(ram, bank, e.name, false), model: named_model(ram, table, e.name), ..Default::default() }))
			.collect();
		let sel = all.get(cur.1 * Kind::Items.cols() + cur.0).copied().flatten();
		it.name = cells.get(cur.1 * Kind::Items.cols() + cur.0).map(|c| c.name.clone()).unwrap_or_default();
		it.desc = sel.map(|e| game_text(ram, bank, e.desc, true)).unwrap_or_default();
		for (l, (&id, en)) in it.labels.iter_mut().zip(LABEL_IDS.iter().zip(["Titanium Bolts", "Sewer Crystals"])) {
			*l = Some(game_text(ram, bank, id, false)).filter(|s| !s.is_empty()).unwrap_or_else(|| en.to_string());
		}
		*lock(&FACTS) = Some(Facts { kind: Kind::Items, cur, cells, desc: it.desc.clone(), items: Some(it), ..Default::default() });
		return true;
	}
	if st.desc.0 != it.name {
		st.g_desc = Gate::default();
		st.desc = (it.name.clone(), String::new());
		let d = crate::modern2_items::suit_desc(ram, &it.name);
		st.g_desc.note(field, !d.is_empty());
		st.desc.1 = d;
	} else if st.desc.1.is_empty() && !it.name.is_empty() && st.g_desc.due(field) {
		let d = crate::modern2_items::suit_desc(ram, &it.name);
		st.g_desc.note(field, !d.is_empty());
		st.desc.1 = d;
	}
	it.desc = st.desc.1.clone();
	// [b30 GL] The retail cursor is not read: an empty name means it stands on an empty cell, so the gold cursor goes to the first empty one.
	// [b36 NM4] the gold cursor is the retail cursor word (nm4_grid decodes its address); the plates stay as before (run n_it: a
	// cells list with only the cursor's plate lost the item icon on plate 0).
	let cell = Cell { item: 1, name: it.name.clone(), ..Default::default() };
	it.labels = ["Titanium Bolts".into(), "Sewer Crystals".into()];
	let cells = vec![cell];
	*lock(&FACTS) = Some(Facts { kind: Kind::Items, cur, cells, desc: it.desc.clone(), items: Some(it), ..Default::default() });
	true
}

/// [P86 UI] The model of the item record called `name` (a text id), if the menus know how to stand it.
pub(crate) fn named_model(ram: &[u8], table: u32, name: u32) -> Option<u16> {
	(table != 0 && name != 0).then_some(())?;
	(1..0xa0u32).map(|i| table + REC * i).filter(|&r| rd(ram, r + 4) == Some(name)).find_map(|r| model_class(ram, r).filter(|&c| crate::orbit::show::of(c).is_some()))
}

static ROOT: AtomicU32 = AtomicU32::new(0);

pub(crate) fn equipped_cell(ram:&[u8],root:u32)->Option<Cell>{
	let i=rd(ram,crate::weapon_keys::IN_HAND as u32).filter(|v|(1..0xa0).contains(v))?;
	let mut st=State::default();
	let grid=live::Grid::read(ram,root)?;
	live::tables(&mut st,ram,root,crate::pause_root::field_now(),Some(grid));
	(st.table!=0 && b(ram,st.table+REC*i)==1).then(||cell_for(ram,st.table,st.names,i))
}

/// Snapshot the equipped quick slots with the same record resolver as the editor.
/// Called once on entry, never polling the entire item directory on a redraw.
pub(crate) fn wheel_cells(ram:&[u8],outer:bool)->Vec<Cell>{
	let root=st_root();
	let mut st=State::default();
	live::tables(&mut st,ram,root,crate::pause_root::field_now(),live::Grid::read(ram,root));
	if st.table==0 {return Vec::new()}
	(0..8).map(|k|{
		let i=rd(ram,RING1+4*k+if outer{32}else{0}).unwrap_or_default();
		if (1..0xa0).contains(&i){cell_for(ram,st.table,st.names,i)}else{Cell::default()}
	}).collect()
}

pub(crate) fn wheel_models(ram:&[u8],root:u32)->Option<Vec<u16>> {
    let g=live::Grid::read(ram,root)?;
    let mut st=State::default();
    live::tables(&mut st,ram,root,crate::pause_root::field_now(),Some(g));
    let models:Vec<_>=(0..16).filter_map(|k|rd(ram,RING1+4*k)).filter(|&i|(1..0xa0).contains(&i))
        .filter_map(|i|cell_for(ram,st.table,None,i).model).collect();
    (!models.is_empty()).then_some(models)
}

fn st_root() -> u32 {
	ROOT.load(Ordering::Relaxed)
}

fn nm4_kind(k: Kind) -> crate::nm4_grid::Kind {
	match k {
		Kind::Weapons => crate::nm4_grid::Kind::Weapons,
		Kind::Gadgets => crate::nm4_grid::Kind::Gadgets,
		Kind::Items => crate::nm4_grid::Kind::Items,
		Kind::Quick => crate::nm4_grid::Kind::Quick,
	}
}

/// [b36 NM4] The page's input while its handler is hooked: our own cursor moves (one tick each), picks / backs / tabs queued for
/// the hand (nm4_grid.rs); the page's pad bits are eaten. Not hooked: retail keeps the player's input (no dead page), mouse requests
/// are dropped (no pulses).
fn native_input(ram: &[u8], st: &mut State, root_h: u32, kind: Kind, cur: (usize, usize), shut: bool, buttons: &mut u16) {
	use crate::nm4_grid::{self as nm, Act};
	use rac_engine::ui::UiSound;
	let nk = nm4_kind(kind);
	let at = nm::input_of(nk, root_h);
	let native = !shut && crate::nm3_hand::hooked(at) && nm::shape_ok(&|a| rd(ram, a).unwrap_or(0), nk, at);
	nm::set_up(native);
	let req = lock(&REQ).take().filter(|(s, _)| *s != st.seq);
	if let Some((seq, _)) = req {
		st.seq = seq;
	}
	if !native {
		if kind == Kind::Quick && !shut {
			quick_pulses(req.map(|r| r.1), buttons);
		}
		return;
	}
	let quick = kind == Kind::Quick;
	if !quick {
		crate::nm1_hush::hold(2); // retail's bank sounds stay silent while the native grid is up
	}
	let bits: u16 = if quick { 0x10 | 0x900 } else { 0xffff };
	let edge = *buttons & !st.prev & bits;
	st.prev = *buttons;
	crate::nm2_pause::hold_eat(*buttons & bits);
	*buttons &= !bits;
	let cur = (cur.0 as u32, cur.1 as u32);
	let cols = kind.cols();
	let xy = |i: usize| ((i % cols) as u32, (i / cols) as u32);
	let close = if quick { 0x900 } else { 0x800 };
	let act = match req.map(|r| r.1) {
		Some(Req::Slot(_) | Req::Ring) => None,
		Some(Req::Cell(_, _)) if quick => None,
		Some(Req::Cell(i, true)) if kind != Kind::Items => Some(Act::Pick(xy(i).0, xy(i).1)),
		Some(Req::Cell(i, _)) => Some(Act::Cell(xy(i).0, xy(i).1)).filter(|a| *a != Act::Cell(cur.0, cur.1)),
		Some(Req::Back) => Some(Act::Back),
		Some(Req::Tab(t)) => {
			set_pending_tab(t);
			Some(Act::Back)
		}
		None if edge & 0x10 != 0 => Some(Act::Back),
		None if edge & close != 0 => Some(Act::Close),
		None if quick => None,
		None if edge & 0x40 != 0 && kind != Kind::Items => Some(Act::Pick(cur.0, cur.1)),
		None if edge & 1 != 0 => Some(Act::Prev),
		None if edge & 2 != 0 => Some(Act::Next),
		None => [0x1000u16, 0x4000, 0x8000, 0x2000]
			.into_iter()
			.find(|d| edge & d != 0)
			.map(|d| drawn_step(kind, cur.1 as usize * cols + cur.0 as usize, d).map_or_else(|| nm::step(nk, cur, d), xy)) // [b159 P12a-1]
			.filter(|&c| c != cur)
			.map(|(x, y)| Act::Cell(x, y)),
	};
	let Some(a) = act else { return };
	crate::nm1_hush::tick(match a {
		Act::Cell(..) | Act::Prev | Act::Next => UiSound::Move,
		Act::Pick(..) => UiSound::Select,
		Act::Back | Act::Close => UiSound::Back,
	});
	nm::queue(nk, a);
}

/// [b159 P12a-1] The cell a direction key (pad bit) leads to on the page as it is DRAWN; None = retail's own grid step. Modern 3.0 draws
/// one column with the owned items only: Up / Left = the line above, Down / Right = the line below (the PS2 grid's Down jumped ten
/// entries and stopped on cells that are not in the list). Modern 2.0 draws the 20 weapons in rows of five over retail's rows of ten.
pub(crate) fn drawn_step(kind: Kind, sel: usize, dir: u16) -> Option<usize> {
	if crate::orbit::enabled() {
		let f = facts().filter(|f| f.kind == kind)?;
		return Some(rac_engine::ui::orbit::pages::list_step(f.cells.iter().map(|c| c.item != 0), sel, dir & 0x6000 != 0));
	}
	const ROW: usize = crate::modern2_grid_page::PER_ROW;
	match dir {
		0x4000 if kind == Kind::Weapons => Some((sel + ROW) % CELLS),
		0x1000 if kind == Kind::Weapons => Some((sel + CELLS - ROW) % CELLS),
		_ => None,
	}
}

/// [b70 K] Quick Select with no nm5_qs hand bound (a code copy whose hash differs): the mouse works through the PAD, like the pad
/// path: a request becomes a queue of button presses (one field pressed, one released, so each is an edge) that retail's own
/// handler reads. Slot = L1 / R1 steps to the plate, Ring = 0x80, Cell = D-pad steps from the drawn cursor then Cross (pick),
/// Back = 0x10, Tab = Back with the tab pending.
fn quick_pulses(req: Option<Req>, buttons: &mut u16) {
	use std::collections::VecDeque;
	static QUEUE: Mutex<(VecDeque<u16>, bool)> = Mutex::new((VecDeque::new(), false));
	let mut q = lock(&QUEUE);
	if let Some(r) = req {
		let f = facts();
		let plan = pulse_plan(r, f.as_ref().map(|f| (f.cur, f.slot)));
		if !plan.is_empty() {
			*q = (plan.into(), false);
		}
	}
	let (list, gap) = &mut *q;
	if *gap {
		*gap = false;
	} else if let Some(b) = list.pop_front() {
		*buttons |= b;
		*gap = true;
	}
}

fn pulse_plan(r: Req, now: Option<((usize, usize), usize)>) -> Vec<u16> {
	const UP: u16 = 0x1000;
	const RIGHT: u16 = 0x2000;
	const DOWN: u16 = 0x4000;
	const LEFT: u16 = 0x8000;
	match r {
		Req::Back => vec![0x10],
		Req::Tab(t) => {
			set_pending_tab(t);
			vec![0x10]
		}
		Req::Ring => vec![0x80],
		Req::Slot(i) => {
			let Some((_, slot)) = now else { return vec![] };
			let fwd = (i + 8 - slot % 8) % 8;
			match fwd {
				0 => vec![],
				1..=4 => vec![8; fwd],
				_ => vec![4; 8 - fwd],
			}
		}
		Req::Cell(i, pick) => {
			let Some((cur, _)) = now else { return vec![] };
			let c = Kind::Quick.cols();
			let (tx, ty) = (i % c, i / c);
			let mut v = Vec::new();
			v.extend(std::iter::repeat(if tx > cur.0 { RIGHT } else { LEFT }).take(tx.abs_diff(cur.0)));
			v.extend(std::iter::repeat(if ty > cur.1 { DOWN } else { UP }).take(ty.abs_diff(cur.1)));
			if pick {
				v.push(0x40);
			}
			v
		}
	}
}

pub fn facts() -> Option<Facts> {
	lock(&FACTS).clone()
}

pub fn picture(pic: u64) -> bool {
	lock(&RING).as_ref().and_then(|r| r.get(pic.wrapping_sub(1))).unwrap_or(false)
}

pub fn request(r: Req) {
	let seq = SEQ.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
	crate::pause_root::post(&mut lock(&REQ), seq, r, |r| matches!(r, Req::Cell(_, false)));
}

#[cfg(test)]
#[path = "modern2_grid_tests.rs"]
mod tests;
