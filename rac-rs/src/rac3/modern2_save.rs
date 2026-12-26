//! [PC] [b25 P1b] R&C3's Modern 2.0 Save and Load pages (retail pause Options > Save / Load), GAME-THREAD side, the twin of
//! modern2_audio.rs: the retail page keeps running underneath (cursor, card access, box states); the modern page is drawn from the
//! facts read here. [b35 NM3] Native: own cursor and ticks; picks are the game's own functions (nm3_save.rs hand); no pad pulses.
//!
//! Facts [C] (find-out runs p1_b2 .. p1_b6, Veldin, card of run lg2 = 1 used slot, dumps ./p1dump):
//! - The page record (pause stack top) has handler root + 0x2888 (Veldin 0x481da8, record 0x1e06d0). Its kind record {+0 act 1, +4
//!   handler} has handler root + 0x19f8 (Load, 0x480f18) or root + 0x1a58 (Save, 0x480f78) (Veldin 0x1d8398); +0x6c = the cursor
//!   slot 0..3 (4 slots), and the word at -8 = 0 normally, 2 while a retail box is up (the overwrite question on Save of a used slot, the
//!   "Saving Data." / "Loading Data." message during the card access) [C pictures b4 / b5 / b6].
//! - The slots' texts are 0x20-byte C strings in four blocks 0x800 apart (Veldin 0x6d2000 name or "EMPTY", +0x800 "95.00.00" (3 hex
//!   bytes), +0x1000 "00:00", +0x1800 bolts as decimal), found by that shape. Load has no question: Cross on a used slot loads at once.
//! - The overwrite box: Circle = Yes, Triangle = No [C picture b4]. Pad bits: Cross 0x40, Triangle 0x10, Circle 0x20 [I from the others].
//! Same guard as the other pages: the buttons held when the page comes up are eaten until released.
//! [b72 X2] The CHALLENGE SAVE screen after the end of the game is this same page [C level 20
//! dumps of the player's q267 / q268]: pause-stack top {1, root + 0x2888}, no root record under it; the items record 0x1d8398 holds
//! 4 x {1, root + CHALLENGE_H} (0x4a1088 = the Save callback + one extra call), cursor +0x6c, box word -8 = 2 at the overwrite
//! question (message 33, the Save page's). It is a Save with its own caption and shell (modern2_save_page.rs `challenge`).
use crate::modern2_optlist::RANGE;
use crate::pause_root::rd;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::Mutex;

pub const SLOTS: usize = 4;
pub const PAGE_H: u32 = 0x2888;
pub const LOAD_H: u32 = 0x19f8;
pub const SAVE_H: u32 = 0x1a58;
/// [b72 X2] The Challenge Save slot callback (root + this) [C].
pub const CHALLENGE_H: u32 = 0x1a98;
pub const CURSOR: u32 = 0x6c;
const PITCH: u32 = 0x20;
const BLOCK: u32 = 0x800;
const TEXT_RANGE: (u32, u32) = (0x30_0000, 0x100_0000);
const RESCAN: u64 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Kind {
	#[default]
	Save,
	Load,
	/// [b72 X2] The Challenge Save screen after the end of the game: a Save outside the pause root.
	Challenge,
}

impl Kind {
	/// Saves to the card (Save and Challenge Save: the overwrite question on a used slot).
	pub fn saves(self) -> bool {
		self != Kind::Load
	}
}

/// What the retail page shows over the slots.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
	#[default]
	None,
	/// Save on a used slot: the overwrite question.
	Ask,
	/// The card access message ("Saving Data." / "Loading Data.").
	Busy,
	/// [b73 M2] The card check after No on a question retail had up already ("Checking Memory Card (PS2)").
	Checking,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Slot {
	pub name: String,
	pub date: String,
	pub time: String,
	pub bolts: String,
	pub empty: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Facts {
	pub kind: Kind,
	pub cur: usize,
	pub slots: Vec<Slot>,
	pub mode: Mode,
}

fn text(ram: &[u8], a: u32) -> Option<String> {
	let s = ram.get(a as usize..a as usize + PITCH as usize)?;
	let n = s.iter().position(|&c| c == 0)?;
	s[..n].iter().all(|&c| (32..127).contains(&c)).then(|| String::from_utf8_lossy(&s[..n]).into_owned())
}

/// [b159 P12b-1] A slot's name in any language: accents are 0x80 + a code byte (l10n.rs). None: not a text (other control bytes).
fn name(ram: &[u8], a: u32) -> Option<String> {
	let s = ram.get(a as usize..a as usize + PITCH as usize)?;
	let (mut out, mut it) = (String::new(), s[..s.iter().position(|&c| c == 0)?].iter().copied());
	while let Some(c) = it.next() {
		out.push(match c {
			0x20..=0x7e => c as char,
			0x80 => crate::l10n::letter(it.next()?),
			_ => return None,
		});
	}
	Some(out)
}

/// The game's word for an empty slot (text 0x238 of the five banks) [C].
const EMPTY: [&str; 5] = ["EMPTY", "VIDE", "LEER", "VAC\u{cd}O", "VUOTO"];

fn is_date(s: &str) -> bool {
	let b = s.as_bytes();
	b.len() == 8 && b[2] == b'.' && b[5] == b'.' && b.iter().enumerate().all(|(i, c)| i % 3 == 2 || c.is_ascii_hexdigit())
}

fn is_time(s: &str) -> bool {
	let b = s.as_bytes();
	b.len() == 5 && b[2] == b':' && b.iter().enumerate().all(|(i, c)| i == 2 || c.is_ascii_digit())
}

/// The four slots when `base` is the block of names (+0x800 dates, +0x1000 times, +0x1800 bolts).
pub fn slots_at(ram: &[u8], base: u32) -> Option<Vec<Slot>> {
	(0..SLOTS as u32)
		.map(|i| {
			let o = i * PITCH;
			let (name, date, time, bolts) = (name(ram, base + o)?, text(ram, base + BLOCK + o)?, text(ram, base + 2 * BLOCK + o)?, text(ram, base + 3 * BLOCK + o)?);
			(!name.is_empty() && is_date(&date) && is_time(&time) && !bolts.is_empty() && bolts.bytes().all(|c| c.is_ascii_digit())).then(|| {
				let empty = EMPTY.iter().any(|e| name.eq_ignore_ascii_case(e)) || (date == "00.00.00" && time == "00:00" && bolts == "0");
				Slot { name, date, time, bolts, empty }
			})
		})
		.collect()
}

/// The first block of slot texts in `range` (None: not there).
pub fn find_slots(ram: &[u8], range: (u32, u32)) -> Option<u32> {
	let hi = (range.1 as usize).min(ram.len()).checked_sub(4 * BLOCK as usize + 8)? as u32;
	(range.0..hi).step_by(PITCH as usize).find(|&b| ram.get(b as usize + BLOCK as usize).is_some_and(|&c| c.is_ascii_hexdigit()) && slots_at(ram, b).is_some())
}

/// The kind and cursor when `a` is the kind record (handler `root + LOAD_H` / `SAVE_H`, active, cursor < 4).
pub fn kind_at(ram: &[u8], a: u32, root_h: u32) -> Option<Kind> {
	let k = match rd(ram, a + 4)?.wrapping_sub(root_h) {
		LOAD_H => Kind::Load,
		SAVE_H => Kind::Save,
		CHALLENGE_H => Kind::Challenge,
		_ => return None,
	};
	(rd(ram, a)? == 1 && rd(ram, a + CURSOR)? < SLOTS as u32).then_some(k)
}

/// The first kind record in `range`.
pub fn find_kind(ram: &[u8], range: (u32, u32), root_h: u32) -> Option<(u32, Kind)> {
	let (lo, hi) = ((range.0 & !3) as usize, (range.1 as usize).min(ram.len()).checked_sub(0x70)?);
	(lo..hi).step_by(4).find_map(|a| kind_at(ram, a as u32, root_h).map(|k| (a as u32, k)))
}

/// A window request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Req {
	Row(usize, bool),
	Back,
	Tab(usize),
	/// The overwrite question: Yes (true) / No.
	Answer(bool),
}

#[derive(Default)]
struct State {
	rec: u32,
	blk: u32,
	scan: Option<u64>,
	bscan: Option<u64>,
	seq: u32,
	was_up: bool,
	eat: u16,
	mode: Mode,
	/// [b35 NM3] the native page: own cursor, our question, the game's own functions (nm3_save.rs hand). No pad pulses.
	page: crate::nm3_save::Page,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
static FACTS: Mutex<Option<Facts>> = Mutex::new(None);
static REQ: Mutex<Option<(u32, Req)>> = Mutex::new(None);
static SEQ: AtomicU32 = AtomicU32::new(0);
static RING: Mutex<Option<crate::pause_root::stack::Ring>> = Mutex::new(None);
static FIELD: AtomicU64 = AtomicU64::new(0);
/// [b72 X2] The bolts for the Challenge Save page's header (it has no pause root to borrow them from).
static BOLTS: AtomicU32 = AtomicU32::new(0);

fn lock<T>(m: &'static Mutex<T>) -> std::sync::MutexGuard<'static, T> {
	m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The mode after this field: `boxed` = the box word is set; `was` the mode before; `kind` / `used` = the cursor slot's.
pub fn next_mode(was: Mode, boxed: bool, kind: Kind, used: bool) -> Mode {
	match (was, boxed) {
		(_, false) => Mode::None,
		(Mode::None, true) if kind.saves() && used => Mode::Ask,
		(Mode::None, true) => Mode::Busy,
		(m, true) => m,
	}
}

/// Game thread, per field from pause_root.rs `field`: `top` = the pause stack's top page record. Returns whether the picture drawn
/// from this field's state is the modern Save / Load page's.
pub fn field(ram: &[u8], field: u64, top: u32, root_h: u32, modern: bool, shut: bool, buttons: &mut u16) -> bool {
	FIELD.store(field, Ordering::Relaxed);
	let mut g = lock(&STATE);
	let st = g.get_or_insert_with(State::default);
	let top_pg = modern && root_h != 0 && top != 0 && rd(ram, top + 4) == Some(root_h + PAGE_H);
	if top_pg && crate::story_menu::card::pause() {
		// The message handler gets the real buttons. In particular, never
		// consume Continue during a load or save failure.
		crate::nm3_save::set_up(false);
		st.page.interrupted(*buttons);
		lock(&REQ).take();
		*lock(&FACTS) = None;
		lock(&RING).get_or_insert_with(Default::default).put(field,false);
		return crate::story_menu::card::custom();
	}
	lock(&RING).get_or_insert_with(Default::default).put(field, top_pg);
	let up = top_pg && rd(ram, top) == Some(1);
	if !up {
		*st = State { rec: st.rec, blk: st.blk, scan: st.scan, bscan: st.bscan, ..Default::default() };
		lock(&REQ).take();
		*lock(&FACTS) = None;
		return top_pg;
	}
	let kind = (st.rec != 0).then(|| kind_at(ram, st.rec, root_h).map(|k| (st.rec, k))).flatten();
	let kind = kind.or_else(|| {
		st.rec = 0;
		if st.scan.is_none_or(|l| field < l || field >= l + RESCAN) {
			st.scan = Some(field);
			let f = find_kind(ram, RANGE, root_h);
			st.rec = f.map_or(0, |f| f.0);
			return f;
		}
		None
	});
	if st.blk == 0 || slots_at(ram, st.blk).is_none() {
		st.blk = 0;
		if st.bscan.is_none_or(|l| field < l || field >= l + RESCAN) {
			st.bscan = Some(field);
			st.blk = find_slots(ram, TEXT_RANGE).unwrap_or(0);
		}
	}
	let slots = (st.blk != 0).then(|| slots_at(ram, st.blk)).flatten();
	let (Some((rec, kind)), Some(slots)) = (kind, slots) else {
		*lock(&FACTS) = None;
		return top_pg;
	};
	let cur = rd(ram, rec + CURSOR).unwrap_or(0) as usize;
	if !st.was_up {
		st.was_up = true;
		st.eat = *buttons;
	}
	st.eat &= *buttons;
	*buttons &= !st.eat;
	let boxed = rd(ram, rec.wrapping_sub(8)).is_some_and(|w| w != 0);
	let req = lock(&REQ).take().filter(|(s, _)| *s != st.seq);
	if let Some((seq, _)) = req {
		st.seq = seq;
	}
	// [b35 NM3] NATIVE while the page's input handler carries our hand (its shape decoded in this RAM): own cursor, own ticks, the
	// page's bits never reach retail; picks / the overwrite Yes / back / close are the game's own code (nm3_save.rs). Else retail
	// keeps its input (no dead page) and the page shows retail's cursor.
	let at = crate::nm3_save::input_of(root_h);
	let native = !shut && crate::nm3_hand::hooked(at) && crate::nm3_save::decode(&|a| rd(ram, a).unwrap_or(0), at).is_some();
	crate::nm3_save::set_up(native);
	let mut shown = cur;
	if native {
		use crate::nm3_save::{self as ns, Ask};
		crate::nm1_hush::hold(2); // retail's bank sounds stay silent while the native page is up
		let ask = req.and_then(|(_, r)| match r {
			Req::Row(i, c) => Some(Ask::Row(i, c)),
			Req::Back => Some(Ask::Back),
			Req::Tab(_) if kind == Kind::Challenge => None, // [b72 X2] no pause tabs there
			Req::Tab(t) => {
				crate::modern2_optlist::set_pending_tab(t);
				Some(Ask::Back)
			}
			Req::Answer(y) => Some(Ask::Answer(y)),
		});
		let used: Vec<bool> = slots.iter().map(|s| !s.empty).collect();
		let msg = rd(ram, crate::nm1_native::MSG_W).unwrap_or(0);
		crate::nm2_pause::hold_eat(*buttons & ns::BITS);
		if let Some(a) = st.page.field(cur, kind.saves(), &used, boxed, msg, buttons, ask, ns::pending(), crate::nm1_hush::tick) {
			ns::queue(a);
		}
		st.mode = if st.page.ask {
			Mode::Ask
		} else if st.page.busy && st.page.checking {
			Mode::Checking
		} else if st.page.busy || boxed {
			Mode::Busy
		} else {
			Mode::None
		};
		shown = st.page.sel;
	} else {
		st.page = Default::default();
		st.mode = next_mode(st.mode, boxed, kind, slots.get(cur).is_some_and(|s| !s.empty));
	}
	BOLTS.store(rd(ram, crate::modern2_vendor::BOLTS).unwrap_or(0), Ordering::Relaxed);
	*lock(&FACTS) = Some(Facts { kind, cur: shown, slots, mode: st.mode });
	top_pg
}

/// [b72 X2] The bolts of the newest field the page was up (the Challenge Save header).
pub fn bolts() -> u32 {
	BOLTS.load(Ordering::Relaxed)
}

pub fn facts() -> Option<Facts> {
	lock(&FACTS).clone()
}

pub fn picture(pic: u64) -> bool {
	lock(&RING).as_ref().and_then(|r| r.get(pic.wrapping_sub(1))).unwrap_or(false)
}

pub fn request(r: Req) {
	let seq = SEQ.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
	crate::pause_root::post(&mut lock(&REQ), seq, r, |r| matches!(r, Req::Row(_, false)));
}

#[cfg(test)]
#[path = "modern2_save_tests.rs"]
mod tests;
