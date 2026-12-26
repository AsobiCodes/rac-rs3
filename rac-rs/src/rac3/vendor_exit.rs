//! [P91] Back always leaves the shop (R3-B77-VENDOR-HANG; cause not found). While our shop page is up the game's pad is empty and only our hand
//! at the entry of the shop's input handler (vendor_native.rs) acts for the player. In the player's save of the frozen moment (q0339) the
//! game's own shop was ready: step +0x84 = 0, lock word 0x1e0360 = 1, no question, so its Triangle (handler +0x4a8) would have closed it [C].
//!
//! Is the hand alive? It notes every run (`ran`), whether or not there is a request. The shop calls its handler at each of its updates while it
//! is open (+0 = 1), also under a question and on the armor page. `DRY` fields of the GAME in a row with an open shop and no run = the hand does
//! not run. Fields of the game, so a slow PC changes nothing; opening, closing, loads, retail's own popups and PC pages count as "not asked".
//! Only then, and only for a Back, the game gets one press of Triangle: never Cross, never the cursor. The picture stays our page.
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

const DRY: u32 = 25;
/// Fields a Back waits for the shop (it opens, or its hand does not run).
const KEEP: u64 = 50;
/// The press that opens the shop is Triangle too: a double tap of it is no Back.
const OPENING: u64 = 8;
/// Fields the game's Triangle is held: an update may take two.
const HOLD: u32 = 3;

static RUNS: AtomicU32 = AtomicU32::new(0);

/// The hand's first act at each entry of the handler.
pub fn ran() {
	RUNS.fetch_add(1, Relaxed);
}
pub fn runs() -> u32 {
	RUNS.load(Relaxed)
}

/// Test switch: the hand stands still, as if it was never installed.
pub fn dead() -> bool {
	static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*ON.get_or_init(|| std::env::var("RAC3_VENDOR_DEAD").is_ok_and(|v| v == "1"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Do {
	Nothing,
	/// A Back for our hand.
	Ask,
	/// The game's own Triangle (true: the first field of it).
	Triangle(bool),
}

#[derive(Default)]
pub struct Exit {
	opened: Option<u64>,
	/// The field of a Back that is not done yet, and the question it answers (0 = none: the shop itself).
	back: Option<(u64, u64)>,
	runs: u32,
	dry: u32,
	/// Fields of the game's Triangle still to come, and the question they are for.
	hold: u32,
	whose: u64,
	keys: u32,
	told: bool,
	/// The longest `dry` of the visit (log: in normal play far below `DRY`).
	pub most: u32,
}

impl Exit {
	/// No shop: nothing of this visit is left for the next one.
	pub fn closed(&mut self) {
		*self = Self::default();
	}

	/// The shop is up, but nobody asks its handler now (a popup of the game's, a PC page).
	pub fn aside(&mut self) {
		(self.back, self.dry, self.hold) = (None, 0, 0);
	}

	/// The shop closed or took the No.
	pub fn taken(&mut self) {
		self.back = None;
	}

	/// True once a visit: a key went down (`keys`: the window's count) or a button (`edge`) while somebody else holds the shop's input.
	pub fn past(&mut self, field: u64, keys: u32, edge: bool, shut: bool) -> bool {
		let new = edge || self.opened.is_some() && keys != self.keys;
		self.opened.get_or_insert(field); // also when somebody held it from the first field on
		self.keys = keys;
		let tell = shut && new && !self.told;
		self.told |= tell;
		tell
	}

	/// One field of an open shop. `ready`: it takes input (+0 = 1); `ask`: the question that is up (0 = none); `back`: a new Back and the
	/// question it was given to. One for another question than the one that is up counts for nothing.
	pub fn step(&mut self, field: u64, runs: u32, ready: bool, ask: u64, back: Option<u64>) -> Do {
		let opened = *self.opened.get_or_insert(field);
		self.dry = if ready && runs == self.runs { self.dry.saturating_add(1) } else { 0 };
		self.runs = runs;
		self.most = self.most.max(self.dry);
		if self.hold > 0 {
			self.hold -= 1;
			if ready && self.whose == ask {
				return Do::Triangle(false);
			}
			self.hold = 0; // the shop answered: a longer press would answer what comes next
		}
		if back == Some(ask) && (ready || field.saturating_sub(opened) >= OPENING) {
			self.back = Some((field, ask));
		}
		self.back = self.back.filter(|&(at, q)| q == ask && field.saturating_sub(at) <= KEEP);
		if self.back.is_none() || !ready {
			return Do::Nothing;
		}
		if self.dry < DRY {
			return Do::Ask;
		}
		(self.back, self.hold, self.whose) = (None, HOLD - 1, ask);
		Do::Triangle(true)
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	/// The handler runs at every second field: a Back asks until it is taken, never the game's Triangle.
	#[test]
	fn a_live_hand_gets_the_back() {
		let mut e = Exit::default();
		for f in 0..200 {
			let d = e.step(f, (f / 2) as u32, true, 0, (f == 100).then_some(0));
			assert_eq!(d, if (100..=150).contains(&f) { Do::Ask } else { Do::Nothing }, "field {f}");
		}
	}

	#[test]
	fn a_dead_hand_gives_the_game_one_triangle() {
		let mut e = Exit::default();
		let n: Vec<u64> = (0..200).filter(|&f| matches!(e.step(f, 7, true, 0, (f == 5).then_some(0)), Do::Triangle(_))).collect();
		assert_eq!(n, [25, 26, 27]);
	}

	#[test]
	fn a_back_while_the_shop_opens_waits_but_not_for_the_next_visit() {
		let mut e = Exit::default();
		assert!((0..20).all(|f| e.step(f, 0, false, 0, (f == 3).then_some(0)) == Do::Nothing), "the double tap that opened it");
		assert_eq!(e.step(20, 1, true, 0, None), Do::Nothing);
		let mut e = Exit::default();
		assert!((0..20).all(|f| e.step(f, 0, false, 0, (f == 12).then_some(0)) == Do::Nothing));
		assert_eq!(e.step(20, 1, true, 0, None), Do::Ask);
		e.closed();
		assert_eq!(e.step(21, 2, true, 0, None), Do::Nothing);
	}

	#[test]
	fn a_press_that_somebody_else_holds_is_told_once_a_visit() {
		let mut e = Exit::default();
		assert!(!e.past(0, 5, false, true), "the press that opened the shop");
		assert!(e.past(1, 6, false, true) && !e.past(2, 7, false, true));
		e.closed();
		assert!(!e.past(9, 7, false, true) && !e.past(10, 8, false, false) && e.past(11, 9, false, true));
	}

	#[test]
	fn a_back_to_a_question_ends_with_it() {
		let mut e = Exit::default();
		assert_eq!(e.step(9, 1, true, 3, Some(3)), Do::Ask);
		assert_eq!(e.step(10, 2, true, 0, None), Do::Nothing);
		// A click on No drawn with a question that is gone (or with another item's) closes nothing.
		assert_eq!(e.step(11, 3, true, 0, Some(3)), Do::Nothing);
		assert_eq!(e.step(12, 4, true, 4, Some(3)), Do::Nothing);
	}

	/// The hand runs, but the shop is between two steps: the Back is asked for until it is done.
	#[test]
	fn a_back_that_was_not_done_is_asked_again() {
		let mut e = Exit::default();
		assert_eq!(e.step(20, 1, true, 0, Some(0)), Do::Ask);
		assert_eq!(e.step(21, 2, true, 0, None), Do::Ask);
		e.taken();
		assert_eq!(e.step(22, 3, true, 0, None), Do::Nothing);
	}

	/// The game's Triangle ends with the question it was for, and with the shop.
	#[test]
	fn the_game_s_triangle_never_reaches_the_next_question() {
		for (ready, ask) in [(true, 0), (false, 2)] {
			let mut e = Exit::default();
			(0..30).for_each(|f| drop(e.step(f, 7, true, 2, None)));
			assert_eq!(e.step(30, 7, true, 2, Some(2)), Do::Triangle(true));
			assert_eq!(e.step(31, 7, ready, ask, None), Do::Nothing);
			assert_eq!(e.step(32, 7, true, ask, None), Do::Nothing);
		}
	}
}
