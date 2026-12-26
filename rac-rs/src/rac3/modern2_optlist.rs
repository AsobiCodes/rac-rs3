//! [PC] [b23 P1] R&C3's Modern 2.0 Options list (the pause root's twin for the retail Options page: Save, Load, Controls / Camera,
//! Audio / Visual, Quit Game), GAME-THREAD side. R&C2's `modern_optlist.rs` way: the retail list keeps running underneath, the page is
//! drawn by host/screens_sub.rs from `page`, a row pick sends D-pad / Cross pulses (pause_root.rs `Drive`), nothing is written to RAM.
//!
//! Facts [C]: the Options list widget {+0 = 1, +8 cursor,
//! +0xc the root row of Options, +0x10 = 5 rows, +0x14 = 1 depth, +0x18 = 0x14} (Veldin 0x2367e8, level 14 0x2350a8, 18 0x236868, 22
//! 0x235628, 28 0x233a68, 29 0x236328) exists from the first visit; found by that shape (one match per dump; Controls has 6 rows, depth 2).
//! The cursor at +8 follows the rows (o1 = 1, o2 = 2, o4 = 4). Quit is the last row (index 4).
//!
//! Held-button guard (b23 P1 item 5): the buttons held when the page comes up (the Cross that opened it) are eaten until released.
//! [b34 NM2] NATIVE (standing rule): no Drive. The page keeps its own cursor (`sel`) and ticks; the list's pad bits never reach
//! retail; picks / back / close / Quit are the game's own code run from inside the Options input handler (nm2_opts.rs hand). Quit:
//! our Yes / No, then the hand does retail's own Yes (retail's box is never opened). L2 / R2 (the neighbour pages) still pass.
//! Quit asks first (item 5): Cross on the Quit row (pad, key or mouse) opens the modern Yes / No box; Yes picks the row, No / Triangle
//! closes the box; while it is up the game gets no buttons. Game thread: `field`; window thread: `facts`, `request`, `ask`, `answer`.
use crate::nm2_opts::{self as no, Act};
use crate::pause_root::{rd, CROSS, DOWN, TRIANGLE, UP as PAD_UP};
use rac_engine::ui::UiSound;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::Mutex;

pub const ROWS: u32 = 5;
pub const QUIT_ROW: usize = 4;
/// Where the list widget can be (level data, `modern_open::RECORD_RANGE`).
pub const RANGE: (u32, u32) = (0x1d_0000, 0x28_0000);
const RESCAN: u64 = 5;

/// The cursor when `w` is the shared pause list widget set up with `rows` rows at `depth` (Options 5 / 1, Controls 6 / 2, Audio / Visual 7 / 2).
pub fn list_at(ram: &[u8], w: u32, rows: u32, depth: u32) -> Option<u32> {
	let v = |o| rd(ram, w + o);
	(v(0)? == 1 && v(0x10)? == rows && v(0x14)? == depth && v(0x18)? == 0x14 && v(0xc)? < 12 && v(8)? < rows).then(|| v(8).unwrap_or(0))
}

/// The Options list widget's cursor.
pub fn widget_at(ram: &[u8], w: u32) -> Option<u32> {
	list_at(ram, w, ROWS, 1)
}

/// The first widget in `range`.
pub fn find_widget(ram: &[u8], range: (u32, u32)) -> Option<u32> {
	find_list(ram, range, ROWS, 1)
}

pub fn find_list(ram: &[u8], range: (u32, u32), rows: u32, depth: u32) -> Option<u32> {
	let (lo, hi) = ((range.0 & !3) as usize, (range.1 as usize).min(ram.len()));
	let end = hi.checked_sub(0x1c)?;
	if lo >= end {
		return None;
	}
	(lo..end).step_by(4).find(|&a| rd(ram, a as u32 + 0x18) == Some(0x14) && list_at(ram, a as u32, rows, depth).is_some()).map(|a| a as u32)
}

/// What the page shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Facts {
	pub cur: usize,
	pub(crate) pal: Option<crate::orbit_c13::Labels<5>>,
	/// The Quit box is up.
	pub ask: bool,
}

/// A window request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Req {
	/// Walk the cursor to the row, `confirm`: and pick it (the Quit row asks first).
	Row(usize, bool),
	Back,
	/// A pause tab (root row): back to the root, then pick that row.
	Tab(usize),
	/// The Quit box: Yes (true) / No.
	Answer(bool),
}

#[derive(Default)]
struct State {
	widget: u32,
	scan: Option<u64>,
	seq: u32,
	was_up: bool,
	eat: u16,
	prev: u16,
	ask: bool,
	/// [b34 NM2] our cursor (retail's list cursor moves only with a pick, set by the hand).
	sel: usize,
	/// [b34 NM2] an action was queued for the hand: no more input until it ran.
	sent: bool,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
static FACTS: Mutex<Option<Facts>> = Mutex::new(None);
static REQ: Mutex<Option<(u32, Req)>> = Mutex::new(None);
static SEQ: AtomicU32 = AtomicU32::new(0);
static FIELD: AtomicU64 = AtomicU64::new(0);
/// The field a tab click was made at (a pending tab older than `TAB_FIELDS` is dropped).
static PENDING_AT: AtomicU64 = AtomicU64::new(0);
const TAB_FIELDS: u64 = 150;
static PENDING_TAB: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(usize::MAX);
static RING: Mutex<Option<crate::pause_root::stack::Ring>> = Mutex::new(None);
static UP: AtomicBool = AtomicBool::new(false);

fn lock<T>(m: &'static Mutex<T>) -> std::sync::MutexGuard<'static, T> {
	m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The pad of this field after the guard and the Quit box: pure part of `field` (tested).
/// Returns (buttons for the game, the Quit box opens now, the box's answer now).
pub fn filter(raw: u16, eat: &mut u16, prev: u16, cur: usize, ask: bool) -> (u16, bool, Option<bool>) {
	*eat &= raw;
	let b = raw & !*eat;
	let edge = b & !prev;
	if ask {
		let ans = if edge & CROSS != 0 { Some(true) } else if edge & TRIANGLE != 0 { Some(false) } else { None };
		if ans.is_some() {
			*eat |= b; // the answering press stays the box's until released (a held Triangle would back out of the page)
		}
		return (0, false, ans);
	}
	if cur == QUIT_ROW && edge & CROSS != 0 {
		return (b & !CROSS, true, None);
	}
	(b, false, None)
}

/// Game thread, per field from pause_root.rs `field`: the page is up (the retail Options record is active) in the Modern style, or
/// the Options page is the top page of the pause stack (`top_is_opts`: it is opening / closing). Returns whether the picture drawn
/// from this field's state belongs to the modern Options page.
pub fn field(ram: &[u8], field: u64, top_is_opts: bool, modern: bool, shut: bool, buttons: &mut u16) -> bool {
	crate::p1_probe::field(ram, field);
	let up = modern && crate::modern_open::options_up();
	let mut g = lock(&STATE);
	let st = g.get_or_insert_with(State::default);
	FIELD.store(field, Ordering::Relaxed);
	UP.store(up, Ordering::Relaxed);
	let owned = modern && (up || top_is_opts);
	lock(&RING).get_or_insert_with(Default::default).put(field, owned);
	// [b35 NM3] native only while the Options input handler carries our hand (else retail keeps its input: no dead page)
	let native = crate::nm3_hand::hooked(crate::modern_open::options_handler().wrapping_add(no::INPUT_OFF));
	no::set_up(up && !shut && native);
	if !up {
		*st = State { widget: st.widget, scan: st.scan, ..Default::default() };
		lock(&REQ).take();
		*lock(&FACTS) = None;
		return owned;
	}
	if st.widget == 0 || widget_at(ram, st.widget).is_none() {
		st.widget = 0;
		if st.scan.is_none_or(|l| field < l || field >= l + RESCAN) {
			st.scan = Some(field);
			st.widget = find_widget(ram, RANGE).unwrap_or(0);
		}
	}
	let cur = (st.widget != 0).then(|| widget_at(ram, st.widget)).flatten();
	let Some(cur) = cur.map(|c| c as usize) else {
		*lock(&FACTS) = None;
		return owned;
	};
	if !native {
		let pal = crate::orbit_c13::options(ram);
		*lock(&FACTS) = (!crate::orbit_c13::enabled() || pal.is_some()).then_some(Facts { cur, ask: false, pal });
		return owned;
	}
	if !st.was_up {
		st.was_up = true;
		st.eat = *buttons; // item 5: the press that opened the page does nothing here
		st.sel = cur; // retail's last row
	}
	if st.sent && !no::pending() {
		st.sent = false; // the hand ran (or was dropped): input again
	}
	crate::nm1_hush::hold(2); // retail's bank sounds stay silent while the native list is up
	let prev = st.prev;
	let was_ask = st.ask;
	let (b, ask, ans) = filter(*buttons, &mut st.eat, prev, st.sel, st.ask);
	st.prev = *buttons & !st.eat;
	let edge = if was_ask { 0 } else { b & !prev };
	crate::nm2_pause::hold_eat(b & NATIVE_BITS);
	*buttons = b & !(NATIVE_BITS); // the list's bits are ours (L2 / R2 too since b35 NM3)
	if ask {
		st.ask = true;
		crate::nm1_hush::tick(UiSound::Select);
	}
	let mut answer = ans;
	let mut want: Option<(usize, bool)> = None;
	let mut back = false;
	if let Some((seq, r)) = lock(&REQ).take().filter(|(s, _)| *s != st.seq) {
		st.seq = seq;
		match r {
			Req::Row(i, true) if i == QUIT_ROW && !st.ask => {
				st.ask = true;
				crate::nm1_hush::tick(UiSound::Select);
			}
			Req::Row(i, c) if !st.ask => want = Some((i, c)),
			Req::Back if !st.ask => back = true,
			Req::Tab(t) if !st.ask => {
				set_pending_tab(t);
				back = true;
			}
			Req::Answer(a) if st.ask => answer = Some(a),
			_ => {}
		}
	}
	if PENDING_TAB.load(Ordering::Relaxed) != usize::MAX && !st.ask && !st.sent {
		back = true; // a tab clicked on a page below this one: back to the root, which picks it (pause_root.rs take_tab)
	}
	if !shut && !st.sent {
		let act = step(st, edge, want, back, answer);
		if let Some(a) = act {
			no::queue(a);
			st.sent = true;
		}
	}
	if answer.is_some() {
		st.ask = false;
	}
	let pal = crate::orbit_c13::options(ram);
	*lock(&FACTS) = (!crate::orbit_c13::enabled() || pal.is_some()).then_some(Facts { cur: st.sel, ask: st.ask, pal });
	owned
}

/// The pad bits the Options list reads (Up, Down, Cross, Triangle, Start, Select).
pub const NATIVE_BITS: u16 = PAD_UP | DOWN | CROSS | TRIANGLE | 0x800 | 0x100 | L2 | R2;
/// [b35 NM3] L2 / R2: the neighbour pause page, by the Options sub-handler's own L2 / R2 code (nm2_opts.rs).
pub const L2: u16 = 0x1;
pub const R2: u16 = 0x2;

/// One field of the native list: our cursor, ticks, and the action for the hand. Pure but for the ticks.
fn step(st: &mut State, b: u16, want: Option<(usize, bool)>, back: bool, answer: Option<bool>) -> Option<Act> {
	let n = ROWS as usize;
	let go = |st: &mut State, i: usize| {
		if i != st.sel {
			st.sel = i;
			crate::nm1_hush::tick(UiSound::Move);
		}
	};
	if let Some(yes) = answer {
		crate::nm1_hush::tick(if yes { UiSound::Select } else { UiSound::Back });
		return yes.then_some(Act::Quit);
	}
	if back {
		crate::nm1_hush::tick(UiSound::Back);
		return Some(Act::Back);
	}
	if let Some((i, c)) = want {
		go(st, i.min(n - 1));
		if c && st.sel < QUIT_ROW {
			crate::nm1_hush::tick(UiSound::Select);
			return Some(Act::Row(st.sel as u32));
		}
		return None;
	}
	if b & DOWN != 0 {
		go(st, (st.sel + 1) % n);
	} else if b & PAD_UP != 0 {
		go(st, (st.sel + n - 1) % n);
	} else if b & CROSS != 0 && st.sel < QUIT_ROW {
		crate::nm1_hush::tick(UiSound::Select);
		return Some(Act::Row(st.sel as u32));
	} else if b & TRIANGLE != 0 {
		crate::nm1_hush::tick(UiSound::Back);
		return Some(Act::Back);
	} else if b & (0x800 | 0x100) != 0 {
		crate::nm1_hush::tick(UiSound::Back);
		return Some(Act::Close);
	} else if b & (L2 | R2) != 0 {
		crate::nm1_hush::tick(UiSound::Move);
		return Some(if b & L2 != 0 { Act::Prev } else { Act::Next });
	}
	None
}

/// Window thread: the newest field's facts (None: no modern Options page this field).
pub fn facts() -> Option<Facts> {
	*lock(&FACTS)
}

/// Window thread: the page is up (newest field).
pub fn up() -> bool {
	UP.load(Ordering::Relaxed)
}

/// Window thread: the picture of GS field `pic` (drawn from the state before field `pic - 1`) is the modern Options list's.
pub fn opt_picture(pic: u64) -> bool {
	lock(&RING).as_ref().and_then(|r| r.get(pic.wrapping_sub(1))).unwrap_or(false)
}

/// The Audio / Visual page's tab click (modern2_audio.rs): the same hand-over as the Options list's.
pub fn set_pending_tab(t: usize) {
	PENDING_AT.store(FIELD.load(Ordering::Relaxed), Ordering::Relaxed);
	PENDING_TAB.store(t, Ordering::Relaxed);
}

/// Game thread (pause_root.rs, root up): the row a tab click asked for once the root is back.
pub fn take_tab() -> Option<usize> {
	let t = PENDING_TAB.swap(usize::MAX, Ordering::Relaxed);
	let fresh = FIELD.load(Ordering::Relaxed).saturating_sub(PENDING_AT.load(Ordering::Relaxed)) < TAB_FIELDS;
	(t != usize::MAX && fresh).then_some(t)
}

/// Window thread: the newest game field.
pub fn field_now() -> u64 {
	FIELD.load(Ordering::Relaxed)
}

/// Window thread: a request for the next field.
pub fn request(r: Req) {
	let seq = SEQ.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
	crate::pause_root::post(&mut lock(&REQ), seq, r, |r| matches!(r, Req::Row(_, false)));
}

#[cfg(test)]
#[path = "modern2_optlist_tests.rs"]
mod tests;
