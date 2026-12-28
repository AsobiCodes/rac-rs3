//! [PC] [b27 P2g] [b33 NM1 native] R&C3's Modern 2.0 title screen (front end main menu), GAME-THREAD side.
//! b33 NM1: the page is NATIVE. It keeps its own cursor and plays its own ticks (nm1_hush.rs `tick`: one per
//! move); retail gets no input at all while the page is up, and its sounds are hushed. A pick is the game's own action: the row's
//! callback is called from inside the game's main menu handler (nm1_native.rs hand), no pad press. Load game / New game continue
//! on our own slot pages (nm1_slots.rs); Options uses nm1_options. PC Options and Quit are separate.
//! Facts [C] (find-out runs p2g_b2 / p2g_b3 / p2g_b4, dumps ./p1dump\d300..d1330.ram, boot from the ISO, PAL):
//! - The retail menu has 5 rows: Load Game, New Game, Multiplayer, Multiplayer Tutorial, Options (no Quit row).
//! - 0x1d9bf8 holds a pointer whose low 16 bits are 0x82d0 while the main menu is drawn [b33 NM1: it is the front end's display
//!   list, written by 0x389764; not a page record], and the word after it (0x1d9bfc) is the front end's state: 2 main menu, 3 Options,
//!   7 a slot page (nm1_slots.rs); 0x5b4a70 during the logo screens; the menu shows from field ~330.
//! - Its cursor is the word 0x1d8948 (0..4; checked with Down, Down, Up, Up: 0 1 2 1 0). 0x1d6e14 only counts presses, it is NOT the cursor. Cross picks the row.
//! The modern page has 5 rows: New Game (retail row 1), Load = row 0, Options = row 4, PC Options, Quit (this file's Yes / No
//! box, then the window's own quit path). Multiplayer rows are not offered.
use crate::nm1_hush::{self as hush};
use crate::nm1_native::{self as nat, Act};
use crate::nm1_slots::{self as ns, Ask, Next, Slots, View, Want};
use crate::pause_root::{rd, CROSS, DOWN, TRIANGLE, UP};
use rac_engine::ui::UiSound;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

pub const REC: u32 = 0x1d_9bf8;
pub const HANDLER: u32 = 0x5b_82d0;
pub const CURSOR: u32 = 0x1d_8948;
pub const RETAIL_ROWS: usize = 5;
/// Modern row -> retail row (Quit has none).
pub const MAP: [Option<usize>; 5] = [Some(1), Some(0), Some(4), None, None];
/// [b29 T] The PC Options row (opens the engine's PC Options pages, the same as the pause menu; back returns here).
pub const PC: usize = 3;
pub const QUIT: usize = 4;
pub const CIRCLE: u16 = 0x20;
/// Hushed fields asked each field the page is up (retail stays silent; the music is a stream and plays on).
const HUSH_UP: u32 = 2;

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Facts {
	pub options: Option<crate::nm1_options::View>,
	/// The selected modern row.
	pub sel: usize,
	pub ask: bool,
	/// [b33 NM1] Our Load game / New game slot page is up instead of the main rows.
	pub slots: Option<View>,
}

/// A window request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Req {
	/// Select the row; `confirm`: and pick it.
	Row(usize, bool),
	/// The Quit box's answer (or the slot page's overwrite question).
	Answer(bool),
	/// [b33 NM1] Back (right click on a slot page).
	Back,
}

/// On by default in Modern 2.0 (b27 P2h); env `RAC3_TITLE_MODERN=0` turns it off.
pub fn enabled() -> bool {
	static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*ON.get_or_init(|| !std::env::var("RAC3_TITLE_MODERN").is_ok_and(|v| v == "0"))
}

/// [b32 TB] The modern page shows the game's own 3D title background (the retail menu left out of the GS picture, engine `pipe::set_cut`):
/// Native picture only; env `RAC3_TITLE_BG=0` = the plain dark backdrop of b27.
pub fn bg_on() -> bool {
	static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*ON.get_or_init(|| {
		let on = !std::env::var("RAC3_TITLE_BG").is_ok_and(|v| v == "0") && crate::native::picture() == crate::native::Picture::Native;
		// The title's frozen backdrop is a CT32 (psm 0) upload into the same draw buffer as the pause menu's (game.rs `GRAB`, CT24) [C q640 dump: 13 strips DBP 0x1e00..0x2a00].
		rac_engine::gsfull::cut::set_area(rac_engine::gsfull::grab::Grab { base: 0x1e00, blocks: 0xe00, psm: 0 });
		on
	})
}

/// The main menu is up: the front end's page record and the cursor in range.
pub fn is_up(ram: &[u8]) -> bool {
	if crate::pause_root::draw::enabled() {
		return crate::pause_root::draw::front_record(ram, 0x1da148)
			&& rd(ram, CURSOR).is_some_and(|c| (c as usize) < RETAIL_ROWS);
	}
	rd(ram, REC).is_some_and(|h| h & 0xffff == HANDLER & 0xffff && (0x10_0000..0x80_0000).contains(&h)) && rd(ram, REC + 4) == Some(2) && rd(ram, CURSOR).is_some_and(|c| (c as usize) < RETAIL_ROWS)
}

#[derive(Default)]
struct State {
	options: Option<usize>,
	up: bool,
	sel: usize,
	ask: bool,
	prev: u16,
	seq: u32,
	/// [b33 NM1] our slot page (Load / New Game), while it runs
	slots: Option<Slots>,
	/// A row was picked: retail is leaving the main menu (our page stays until it has).
	leaving: bool,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
static FACTS: Mutex<Option<Facts>> = Mutex::new(None);
static REQ: Mutex<Option<(u32, Req)>> = Mutex::new(None);
static SEQ: AtomicU32 = AtomicU32::new(0);
static RING: Mutex<Option<crate::pause_root::stack::Ring>> = Mutex::new(None);

fn lock<T>(m: &'static Mutex<T>) -> std::sync::MutexGuard<'static, T> {
	m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The modern row after `sel` one step in `dir` (+1 Down / -1 Up), wrapping.
pub fn step_sel(sel: usize, dir: i32) -> usize {
	(sel as i32 + dir).rem_euclid(MAP.len() as i32) as usize
}

/// Moves our cursor (one tick when it moves) and picks the row when `confirm`.
fn select(st: &mut State, i: usize, confirm: bool) {
	let i = i.min(MAP.len() - 1);
	if i != st.sel {
		st.sel = i;
		hush::tick(UiSound::Move);
	}
	if !confirm {
		return;
	}
	match MAP[st.sel] {
		Some(r) => {
			hush::tick(UiSound::Select);
			nat::queue(Act::Row(r as u32)); // the game's own row callback, from inside its menu handler
			st.leaving = true;
			st.slots = match r {
				0 => Some(Slots::new(Want::Load)),
				1 => Some(Slots::new(Want::New)),
				_ => None,
			};
		}
		None if st.sel == PC => {
			hush::tick(UiSound::Select);
			crate::modern_open::request_open_title();
		}
		None => {
			hush::tick(UiSound::Select);
			st.ask = true;
			if log_on() { eprintln!("rac3: title: Quit asks Yes / No (default No)"); }
		}
	}
}

/// The player's pad edge on a slot page.
fn slot_ask(edge: u16, asking: bool) -> Option<Ask> {
	if edge & TRIANGLE != 0 {
		Some(if asking { Ask::Answer(false) } else { Ask::Back })
	} else if edge & (CROSS | CIRCLE) != 0 {
		Some(if asking { Ask::Answer(true) } else { Ask::Confirm })
	} else if edge & UP != 0 {
		Some(Ask::Up)
	} else if edge & DOWN != 0 {
		Some(Ask::Down)
	} else {
		None
	}
}

/// Game thread, per field from pause_root.rs `field`. True = this field's picture is the modern title's.
pub fn field(ram: &[u8], field: u64, modern: bool, buttons: &mut u16) -> bool {
	hush::at(field);
	let main = modern && is_up(ram);
	let mut options = crate::nm1_options::current(ram, modern);
	let mut g = lock(&STATE);
	let st = g.get_or_insert_with(State::default);
	// A card failure or follow-up has its own live input handler. Release
	// the slot picker's pad, pending answers, and stale mouse targets.
	if crate::story_menu::card::title() && !crate::story_menu::card::creating() {
        let native = crate::story_menu::card::custom();
        nat::set_up(false);
		if let Some(slots) = st.slots.as_mut() { slots.interrupted(); }
		st.prev = *buttons;
		lock(&REQ).take();
		*lock(&FACTS) = None;
		rac_engine::gsfull::cut::set_cut(field+1,native && bg_on());
		lock(&RING).get_or_insert_with(Default::default).put(field,native);
		return native;
	}
	if st.options.is_some() && options.is_none() {
		st.options = None;
		st.sel = 2;
		st.prev = *buttons;
		lock(&REQ).take();
	}
	if main && st.leaving && st.slots.is_none() && !nat::pending() {
		st.leaving = false; // the pick was not taken (or retail came back): the page goes on
	}
	let on = modern && (main || options.is_some() || st.slots.is_some() || nat::pending());
	nat::set_up(on);
	rac_engine::gsfull::cut::set_cut(field + 1, on && bg_on()); // [b32 TB] this field's GS picture without the retail menu (the 3D title background alone)
	lock(&RING).get_or_insert_with(Default::default).put(field, on);
	if !on {
		if st.up {
			if log_on() { eprintln!("rac3: title: menu down at field {field}: handler {:x?} state {:x?} cursor {:x?}", rd(ram, REC), rd(ram, REC + 4), rd(ram, CURSOR)); }
		}
		*st = State::default();
		lock(&REQ).take();
		*lock(&FACTS) = None;
		return false;
	}
	hush::hold(HUSH_UP);
	if !st.up {
		st.up = true;
		if log_on() { eprintln!("rac3: title: modern menu up at field {field} (native)"); }
		st.sel = 0; // New Game is the first modern row; retail's cursor is left where it is
		st.prev = *buttons;
	}
	let edge = *buttons & !st.prev;
	let held = *buttons & (CROSS | CIRCLE) != 0;
	st.prev = *buttons;
	// [b29 T] The PC Options pages are up over the title: the game gets a neutral pad (modern_open.rs); nothing here acts.
	if rac_engine::ui::is_open() {
		*lock(&REQ) = None;
		return true;
	}
	// The player's pad is ours alone: retail's handlers read a neutral pad (the actions are calls, nm1_native.rs).
	// The separate screen-adjust utility owns its original shortcut.
	*buttons &= if options.is_some() { 8 } else { 0 };
	let req = lock(&REQ).take().filter(|(s, _)| *s != st.seq);
	if let Some((seq, _)) = req {
		st.seq = seq;
	}
	let req = req.map(|r| r.1);
	if let Some(v) = options.as_mut() {
		st.leaving = false;
		let cur = st.options.get_or_insert(0);
		crate::nm1_options::step(cur, edge, req);
		v.cur = *cur;
	} else if let Some(mut sl) = st.slots.take() {
		let ask = match req {
			Some(Req::Row(i, c)) => Some(Ask::Row(i, c)),
			Some(Req::Answer(y)) => Some(Ask::Answer(y)),
			Some(Req::Back) => Some(Ask::Back),
			None => slot_ask(edge, sl.phase == ns::Phase::Ask),
		};
		sl.held = held;
		match sl.field(ram, ask) {
			Next::Stay(_) => st.slots = Some(sl),
			Next::Main => st.leaving = false, // back on the main rows (Back, or the card page never came)
			Next::Release => {
                if sl.phase == ns::Phase::Busy && crate::retail_ui::locked(field+1) {
                    crate::orbit_passage::leaving_slots(field+1);
                }
            }
		}
	} else if !st.leaving {
		main_field(st, edge, req);
	}
	*lock(&FACTS) = Some(Facts { options, sel: st.sel, ask: st.ask, slots: st.slots.as_ref().map(Slots::view) });
	true
}

/// The main rows: our cursor, the Quit box.
fn main_field(st: &mut State, edge: u16, req: Option<Req>) {
	match req {
		Some(Req::Row(i, c)) if !st.ask => select(st, i, c),
		Some(Req::Answer(yes)) if st.ask => answer(st, yes),
		_ => {}
	}
	if st.ask {
		if let Some(y) = crate::qm_ask::pad_answer(edge) {
			answer(st, y);
		}
		return;
	}
	if edge & DOWN != 0 {
		select(st, step_sel(st.sel, 1), false);
	} else if edge & UP != 0 {
		select(st, step_sel(st.sel, -1), false);
	}
	if edge & CROSS != 0 {
		select(st, st.sel, true);
	}
}

fn answer(st: &mut State, yes: bool) {
	if log_on() { eprintln!("rac3: title: Quit box answered {}", if yes { "Yes" } else { "No" }); }
	hush::tick(if yes { UiSound::Select } else { UiSound::Back });
	st.ask = false;
	if yes {
		rac_engine::quit::request();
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
	*lock(&REQ) = Some((seq, r));
}

#[cfg(test)]
#[path = "modern2_title_tests.rs"]
mod tests;

fn log_on() -> bool {
	static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*ON.get_or_init(|| std::env::var_os("RAC3_LOG").is_some())
}
