//! [PC] [b33 NM1] The native front end's ACTIONS and its Load / New Game slot pages, GAME-THREAD side.
//! The title page (modern2_title.rs) and these pages keep their OWN cursor: retail gets no input at all while they are up. An action
//! is the game's own function, called from inside the game's own menu handler (nm1_native.rs hands): the slot item's callback (Load /
//! New Game) or the handler's Back sequence. No pad press, no RAM write from outside. Retail's pages stay hidden under ours.
//!
//! - Front-end state word 0x1d9bfc: 2 main menu, 0 / 5 while the card is checked, 7 = a slot page is up (Load and New Game).
//! - Slot page items 0x1d8a48 + 8 * i = {1, callback} (Load: used slot 0x3b6cc8, empty 0x3b6e50; New Game: all 0x3b6c00); the
//!   cursor 0x1d8ab4 (= items + 0x6c, 0..3); the box word 0x1d8a40 (= items - 8) = 2 while a retail box is up ("Checking Memory
//!   Card", "Loading Data", the New Game overwrite question, saving); the mode word 0x1d8a18 = 1 Load, 2 New Game.
//! - Slot texts at 0x2cffc0 (name, +0x800 date, +0x1000 time, +0x1800 bolts; modern2_save.rs shape; below P1b's pause range).
//! - Load: Cross on a used slot -> "Loading Data" (box 2) at once; ~180 fields later the state word leaves 7 (the level's loading
//!   scene). Empty slot: nothing (an error sound). New Game on a used slot -> overwrite box: Circle = Yes (saving, then the intro;
//!   state leaves 7 ~160 fields later), Triangle = No. Triangle on a slot page -> the main menu at once (state 2).
use crate::modern2_save::{self as sv, Slot};
use crate::modern2_title::is_up;
use crate::nm1_native::{self as nat, Act};
use crate::nm1_hush::{self as hush};
use crate::pause_root::rd;
use rac_engine::ui::UiSound;
use std::sync::atomic::{AtomicU32, Ordering};

pub const STATE_W: u32 = 0x1d_9bfc;
pub const SLOT_PAGE: u32 = 7;
pub const MODE_W: u32 = 0x1d_8a18;
pub const ITEMS: u32 = 0x1d_8a48;
pub const CUR: u32 = ITEMS + 0x6c;
pub const BOX: u32 = ITEMS - 8;
pub const N: usize = 4;
const TEXTS: (u32, u32) = (0x20_0000, 0x100_0000);
/// Guards: a page change that never comes lets go (retail shows again).
const WAIT_CAP: u32 = 900;
const BUSY_CAP: u32 = 1800;
const STOOD: u32 = 10;
// Give a deliberate second press the same reading time as a retail
// overwrite question. Cancel remains immediate for every input device.
const READ: u32 = 25;
pub(crate) fn safe_new_game() -> bool {
	rac_engine::devtune::f32("safe_new_game", 0.) > 0.5
}
const SEEN: u32 = 25;
/// [P91] Fields without a readable list before the page goes back to the main menu by itself, and before a No nobody took is asked again.
const READ_CAP: u32 = 250;
const CLOSE_CAP: u32 = 250;

/// [P91] The questions are numbered; the window tells which one is on the screen (0 = none), and how often the player may have looked away.
static QUEST: AtomicU32 = AtomicU32::new(0);
static ON_SCREEN: AtomicU32 = AtomicU32::new(0);
static AWAY: AtomicU32 = AtomicU32::new(0);
/// Window thread only: the question in the picture that is being made. An attempt proves nothing: `presented` does.
static OFFERED: AtomicU32 = AtomicU32::new(0);

/// Window side, the slot page is drawn into this picture with question `q` (0 = none).
pub fn offer(q: u32) {
	OFFERED.store(q, Ordering::Relaxed);
}
/// The question of the picture that is about to go out; asked once a picture, so none is left for the next one.
pub fn offered() -> u32 {
	OFFERED.swap(0, Ordering::Relaxed)
}
/// The picture with question `q` was really presented, in a window that has the focus.
pub fn presented(q: u32) {
	ON_SCREEN.store(q, Ordering::Release);
}
/// The window lost the focus, was made small or covered: what was shown before counts for nothing.
pub fn away() {
	ON_SCREEN.store(0, Ordering::Release);
	AWAY.fetch_add(1, Ordering::AcqRel);
}
/// Fields after the press before "the main menu is still up" means the press was not taken.
const MAIN_GRACE: u32 = 90;
/// Fields in a row without the slot page before it counts as gone: the state word reads 3 for a field or two while the page
/// settles [C: runs n_l / n_n, field 565 / 535: state 3 between 7s].
pub const GONE: u32 = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Want {
	Load,
	New,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
	/// Retail checks the card (our page says so).
	Wait,
	/// The slots are listed; the player picks.
	Pick,
	/// New Game on a used slot: the overwrite question (ours; retail's box is up under it).
	Ask,
	/// Loading / saving: until the front end leaves the slot page.
	Busy,
	/// Back to the main menu.
	Back,
}

/// What retail shows this field. Pure reader.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Seen {
	pub page: bool,
	pub boxed: bool,
	pub main: bool,
	pub mode: u32,
	/// [P91] The game's overwrite question is up.
	pub over: bool,
}

// PAL also settles on 8 with four occupied slots (B77, astra77_load_state).
// Require the live Load list there so unrelated front-end transitions still release the UI.
pub(crate) fn full_load_page(ram: &[u8]) -> bool {
	rd(ram, STATE_W) == Some(8) && rd(ram, MODE_W) == Some(mode_of(Want::Load))
		&& (0..N as u32).all(|i| {
			let item = ITEMS + i * 8;
			rd(ram, item) == Some(1) && rd(ram, item + 4) == Some(0x3b_6cc8)
		})
}

pub fn seen(ram: &[u8]) -> Seen {
	let at_slots = if crate::pause_root::draw::enabled() {
		crate::pause_root::draw::front_record(ram, 0x1da188)
	} else { rd(ram, STATE_W) == Some(SLOT_PAGE) || full_load_page(ram) };
	let page = at_slots
		&& rd(ram, ITEMS) == Some(1) && rd(ram, CUR).is_some_and(|c| (c as usize) < N);
	let boxed = matches!(rd(ram, BOX), Some(2 | 3)); // [P91] 3 too: the box handler runs in both, and the other card readers know both
	Seen { page, boxed, main: is_up(ram), mode: rd(ram, MODE_W).unwrap_or(0), over: boxed && rd(ram, nat::MSG_W) == Some(nat::MSG_OVERWRITE) }
}

/// The mode word of a want.
pub fn mode_of(w: Want) -> u32 {
	match w {
		Want::Load => 1,
		Want::New => 2,
	}
}

/// The phase after this field; None = the slot pages are over (Some(Back) reaching the main menu also ends: `Done`). Pure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
	Stay(Phase),
	/// The main menu is up again: the title page takes over.
	Main,
	/// Let go: retail is shown (the level loads, or something we do not know).
	Release,
}

pub fn next(phase: Phase, want: Want, s: Seen, age: u32) -> Next {
	match phase {
		Phase::Wait if s.page && !s.boxed && s.mode == mode_of(want) => Next::Stay(Phase::Pick),
		Phase::Wait if s.main && age > MAIN_GRACE => Next::Main,
		Phase::Wait if age > WAIT_CAP => Next::Release,
		Phase::Pick | Phase::Ask if s.main => Next::Main,
		Phase::Pick | Phase::Ask if !s.page => Next::Release,
		Phase::Busy if s.main => Next::Main,
		// [P91] Never let go of a question that would erase a save: it is put to the player (again).
		Phase::Busy if s.over && s.page && want == Want::New && age > BUSY_CAP => Next::Stay(Phase::Ask),
		Phase::Busy if !s.page || age > BUSY_CAP => Next::Release,
		Phase::Back if s.main => Next::Main,
		Phase::Back if age > WAIT_CAP => Next::Release,
		p => Next::Stay(p),
	}
}

/// The slot page as the phases see it: once listed, a short gap (state word 3 for a field) does not end it. Pure.
pub fn steady(page: bool, phase: Phase, miss: u32) -> bool {
	page || (phase != Phase::Wait && miss < GONE)
}

/// The page the window draws.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
	pub want: Want,
	pub phase: Phase,
	pub cur: usize,
	pub slots: Vec<Slot>,
	/// [P91] The number of the question in `Ask`.
	pub quest: u32,
}

impl View {
	/// The card page facts of P1b's builder (modern2_save_page.rs `cards` / `box_for`).
	pub fn facts(&self) -> sv::Facts {
		let mode = match self.phase {
			Phase::Ask => sv::Mode::Ask,
			Phase::Busy => sv::Mode::Busy,
			_ => sv::Mode::None,
		};
		sv::Facts { kind: if self.want == Want::Load { sv::Kind::Load } else { sv::Kind::Save }, cur: self.cur, slots: self.slots.clone(), mode }
	}
}

/// A player request on the slot page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
	Row(usize, bool),
	Up,
	Down,
	Confirm,
	Back,
	Answer(bool),
}

pub struct Slots {
	pub want: Want,
	pub phase: Phase,
	pub cur: usize,
	age: u32,
	blk: u32,
	slots: Vec<Slot>,
	/// Fields in a row without the slot page; the last state word (log).
	miss: u32,
	last: u32,
	/// [b34 NM2] New Game on a used slot, Yes: the game's New Game function is queued; once it ran, the card box's own Yes
	/// (nm1_native.rs `box_hand`, message 33) answers retail's overwrite question: the player is asked once (ours).
	over: bool,
	interrupted: bool,
	/// [P91] The game's own overwrite question is up and nobody asked the player: `Ask` is about that one.
	theirs: bool,
	/// This choice's overwrite question has been put to the player.
	asked: bool,
	/// Fields the game's question has stood (its message word may be an old one for a moment while another box opens).
	stood: u32,
	/// [P91] The question's number, the fields it has been on the screen, Cross and Circle seen up since then; both held now (the caller's).
	quest: u32,
	shown: u32,
	free: bool,
	/// `AWAY` as it was seen last.
	away: u32,
	pub held: bool,
	/// Fields without a readable list; fields since a No to the game's question that is still up (0 = none).
	blind: u32,
	closing: u32,
}

impl Slots {
	pub fn new(want: Want) -> Slots {
		Slots { want, phase: Phase::Wait, cur: 0, age: 0, blk: 0, slots: Vec::new(), miss: 0, last: u32::MAX, over: false, interrupted:false, theirs: false, asked: false, stood: 0, quest: 0, shown: 0, free: false, away: 0, held: false, blind: 0, closing: 0 }
	}

	pub fn interrupted(&mut self) {
		self.interrupted = true;
		(self.over, self.theirs, self.asked, self.free) = (false, false, false, false);
		(self.stood, self.shown, self.closing, self.age, self.blind) = (0, 0, 0, 0, 0);
		if self.phase == Phase::Ask {
			self.phase = Phase::Pick;
		}
	}

	/// [P91] Puts the overwrite question to the player: `theirs` = the game's own one is up already.
	fn question(&mut self, theirs: bool) {
		self.quest = QUEST.fetch_add(1, Ordering::Relaxed).wrapping_add(1).max(1);
		(self.phase, self.theirs, self.shown, self.free, self.closing, self.age) = (Phase::Ask, theirs, 0, false, 0, 0);
	}

	/// A Yes counts: this question has been on the screen, and the buttons were up since.
	fn ripe(&self) -> bool {
		self.free && self.shown >= if self.theirs { SEEN } else if safe_new_game() { READ } else { 8 }
	}

	pub fn view(&self) -> View {
		View { want: self.want, phase: self.phase, cur: self.cur, slots: self.slots.clone(), quest: if self.phase == Phase::Ask { self.quest } else { 0 } }
	}

	fn read(&mut self, ram: &[u8]) {
		if self.blk == 0 || sv::slots_at(ram, self.blk).is_none() {
			self.blk = sv::find_slots(ram, TEXTS).unwrap_or(0);
		}
		match (self.blk != 0).then(|| sv::slots_at(ram, self.blk)).flatten() {
			Some(s) => (self.slots, self.blind) = (s, 0),
			None => {
				self.blind += 1;
				if self.blind >= GONE {
					self.slots.clear(); // [P91] an old list proves nothing about the card
				}
			}
		}
	}

	/// One field with the player's request: `Next::Stay` while the slot pages run, else how they ended.
	pub fn field(&mut self, ram: &[u8], ask: Option<Ask>) -> Next {
		self.age += 1;
		let mut s = seen(ram);
		if self.interrupted {
			// A failed operation may return to the same slots. Re-enable
			// the picker only after the actual question and progress close.
			if s.boxed && self.age<=BUSY_CAP { return Next::Stay(self.phase); }
			self.interrupted = false;
			if s.main { return Next::Main; }
			if s.page && !s.boxed && s.mode==mode_of(self.want) {
				self.phase = Phase::Pick;
				self.read(ram);
				return Next::Stay(self.phase);
			}
		}
		let w = rd(ram, STATE_W).unwrap_or(0);
		if w != self.last && log_on() {
			eprintln!("rac3: nm1: front-end state {w} (box {}, cursor {:?}) in {:?}", s.boxed, rd(ram, CUR), self.phase);
		}
		self.last = w;
		self.miss = if s.page { 0 } else { self.miss + 1 };
		s.page = steady(s.page, self.phase, self.miss);
		let n = next(self.phase, self.want, s, self.age);
		match n {
			Next::Stay(p) if p != self.phase => {
				if log_on() {
					eprintln!("rac3: nm1: slots {:?} {:?} -> {p:?} after {} fields", self.want, self.phase, self.age);
				}
				if p == Phase::Ask {
					eprintln!("rac3: new game: the game still asks about slot {}: the player is asked again", self.cur);
					nat::drop_pending();
					self.over = false;
					self.question(true);
				}
				self.phase = p;
				self.age = 0;
				self.blind = 0; // counted from the page on, not while the card is checked
			}
			Next::Stay(_) => {}
			other => {
				if log_on() {
					eprintln!("rac3: nm1: slots {:?} {:?} ends: {other:?}", self.want, self.phase);
				}
				nat::forget();
				return other;
			}
		}
		// [P91] The slot looked empty or was not read yet, but the game knows better and asks (hidden under our page, which takes no key then:
		// a stand of 36 s, after which a click could answer Yes). Ours asks for it; the answer goes to the game's question.
		let asks = self.phase == Phase::Busy && self.want == Want::New && !self.asked && s.over;
		self.stood = if asks { self.stood + 1 } else { 0 };
		if self.stood >= STOOD {
			eprintln!("rac3: new game: the game asks about slot {}, which looked empty: the player is asked", self.cur);
			self.asked = true;
			self.question(true);
		}
		let away = AWAY.load(Ordering::Acquire);
		if std::mem::replace(&mut self.away, away) != away {
			(self.shown, self.free) = (0, false);
		}
		if self.phase == Phase::Ask && ON_SCREEN.load(Ordering::Acquire) == self.quest {
			self.shown += 1;
			self.free |= !self.held;
		}
		// [P91] A No to the game's question: nothing else until its box is gone; one nobody took is asked again, never left standing.
		if self.closing > 0 {
			self.closing += 1;
			if !s.over {
				nat::drop_pending();
				self.closing = 0;
			} else if self.closing > CLOSE_CAP {
				eprintln!("rac3: new game: the No was not taken: the player is asked again");
				nat::drop_pending();
				self.question(true);
			}
			return Next::Stay(self.phase);
		}
		if self.phase == Phase::Pick || self.phase == Phase::Wait || self.theirs {
			self.read(ram);
		}
		if self.over && !nat::pending() {
			self.over = false;
			// [P91] Only after the game's function really ran for this slot; refused = back to the list, nothing is answered.
			if nat::outcome(Act::Slot(self.cur as u32)) == Some(true) {
				nat::queue(Act::Answer(true, self.cur as u32)); // retail's overwrite question, answered by its own Yes (box hand)
				if log_on() {
					eprintln!("rac3: nm1: slots New: the game's overwrite question gets our Yes (no second question)");
				}
			} else {
				hush::bank::refused();
				(self.phase, self.asked, self.age) = (Phase::Pick, false, 0);
			}
		}
		// [P91] A list that cannot be read ends by itself: back to the main menu.
		if self.phase == Phase::Pick && self.blind > READ_CAP && !nat::pending() {
			eprintln!("rac3: the four slots cannot be read: back to the main menu");
			self.act(Ask::Back);
			return Next::Stay(self.phase);
		}
		if let Some(a) = ask.filter(|_| !nat::pending()) {
			self.act(a);
		}
		Next::Stay(self.phase)
	}

	fn used(&self, i: usize) -> bool {
		self.slots.get(i).is_some_and(|s| !s.empty)
	}

	fn act(&mut self, a: Ask) {
		match (self.phase, a) {
			// [P91] Before the four slots are read nobody knows which one is used: a new game would go over a save without our question.
			(Phase::Pick, Ask::Confirm | Ask::Row(_, true)) if self.slots.len() < N || self.blind > 0 => {}
			(Phase::Pick, Ask::Up) => self.go(self.cur.checked_sub(1).unwrap_or(N - 1)),
			(Phase::Pick, Ask::Down) => self.go((self.cur + 1) % N),
			(Phase::Pick, Ask::Row(i, false)) => self.go(i.min(N - 1)),
			(Phase::Pick, Ask::Row(i, true)) => {
				self.go(i.min(N - 1));
				self.confirm();
			}
			(Phase::Pick, Ask::Confirm) => self.confirm(),
			(Phase::Pick, Ask::Back) => {
				hush::tick(UiSound::Back);
				nat::queue(Act::Back);
				self.phase = Phase::Back;
				self.age = 0;
			}
			(Phase::Ask, Ask::Answer(true)) if !self.ripe() => {
				if safe_new_game() { self.free = false; }
			}
			(Phase::Ask, Ask::Answer(yes)) => {
				hush::tick(if yes { UiSound::Select } else { UiSound::Back });
				if std::mem::take(&mut self.theirs) {
					nat::queue(Act::Answer(yes, self.cur as u32));
					self.phase = if yes { Phase::Busy } else { Phase::Pick };
					self.closing = u32::from(!yes);
				} else if yes {
					// retail's card task asks again over a used slot (card message 33): our page stays up (Busy) and the box hand
					// gives it the game's own Yes once the New Game function ran (`over`).
					nat::queue(Act::Slot(self.cur as u32));
					(self.over, self.asked) = (true, true);
					self.phase = Phase::Busy;
				} else {
					self.phase = Phase::Pick;
				}
				self.age = 0;
			}
			(Phase::Ask, Ask::Back) => self.act(Ask::Answer(false)),
			_ => {}
		}
	}

	fn go(&mut self, i: usize) {
		if i != self.cur {
			self.cur = i;
			hush::tick(UiSound::Move);
		}
	}

	fn confirm(&mut self) {
		let used = self.used(self.cur);
		if self.want == Want::Load && !used {
			hush::bank::refused(); // retail's empty slot only buzzes: refused here, retail never sees it
			return;
		}
		hush::tick(UiSound::Select);
		if self.want == Want::New && used {
			self.question(false); // ours first; the game's function runs only on Yes
		} else {
			self.asked = false;
			nat::queue(Act::Slot(self.cur as u32)); // the game's own slot callback (nm1_native.rs)
			self.phase = Phase::Busy;
		}
		self.age = 0;
	}
}

fn log_on() -> bool {
	static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*ON.get_or_init(|| std::env::var_os("RAC3_LOG").is_some())
}

#[cfg(test)]
#[path = "nm1_slots_tests.rs"]
mod tests;
