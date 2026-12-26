//! [P89 PAINT] What becomes of a detailed body's own page when the game puts another picture under the same texture word (a paint of the ship).
//! Only decisions, no textures. `N` = the picture's name.

/// Fields without a page of the new name before the body lets its old page go: the game's texture ring shows other bytes for a moment.
const PATIENCE: u32 = 25;

/// The packs' answer.
pub enum Ask {
	Got,
	Wait,
	No,
}

#[derive(Debug, PartialEq)]
pub enum Act {
	/// What is there stays.
	Keep,
	/// The packs' page goes in.
	Take,
	/// The game's own picture goes in.
	Game,
}

#[derive(Clone, Copy)]
pub struct Turn<N> {
	/// Nothing is asked any more.
	pub done: bool,
	/// No page of that name: the PS2 body is drawn.
	pub bare: bool,
	/// The page of the packs that is in: its name.
	had: Option<Option<N>>,
	lack: u32,
	renewed: bool,
}

impl<N: Copy + PartialEq> Turn<N> {
	pub fn new(got: bool, bare: bool, name: Option<N>) -> Self {
		Turn { done: got || bare, bare, had: got.then_some(name), lack: 0, renewed: false }
	}

	/// The packs' page of the name `n` is in.
	pub fn holds(&self, n: N) -> bool {
		self.done && !self.bare && self.had == Some(Some(n))
	}

	/// The first page is still being read. A later one is not waited for: the old one is there.
	pub fn open(&self) -> bool {
		!self.done && self.had.is_none() && !self.bare
	}

	/// The game's picture changed.
	pub fn changed(&mut self, now: Option<N>) {
		self.lack = 0;
		self.done = self.had == Some(now); // the old name again: its page is still in
		self.bare &= !self.done;
		self.renewed |= !self.done;
	}

	/// One field of a page that is asked for. `own`: a body's own page, it stays in once it was there (its name often comes back: all
	/// weapons share one texture word). `watched`: a PS2 body can stand in.
	pub fn step(&mut self, a: Ask, now: Option<N>, own: bool, watched: bool) -> Act {
		match a {
			Ask::Got => {
				*self = Turn::new(true, false, now);
				Act::Take
			}
			Ask::Wait => {
				self.lack = 0;
				// Built while another body's texture lay in the slot, no own page yet: the game's texels now, not that body's, until the page is read.
				if self.renewed && self.had.is_none() {
					self.renewed = false;
					return Act::Game;
				}
				Act::Keep
			}
			Ask::No if self.had.is_some() && self.lack < PATIENCE => {
				self.lack += 1;
				Act::Keep
			}
			Ask::No if watched || own && self.had.is_some() => {
				*self = Turn { done: true, bare: watched, lack: 0, renewed: false, ..*self };
				Act::Keep
			}
			Ask::No => {
				let game = self.renewed;
				*self = Turn { done: true, bare: false, had: None, lack: 0, renewed: false };
				if game { Act::Game } else { Act::Keep }
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn another_paint_comes_without_a_gap() {
		let mut t = Turn::new(true, false, Some(0));
		t.changed(Some(1));
		assert!(!t.done && !t.bare && !t.open(), "the old page stays, nobody waits");
		for _ in 0..500 {
			assert_eq!(t.step(Ask::Wait, Some(1), true, true), Act::Keep);
		}
		assert_eq!(t.step(Ask::Got, Some(1), true, true), Act::Take);
		assert!(t.done && !t.bare);
	}

	#[test]
	fn a_weapon_built_over_another_ones_texture_shows_the_games_texels_while_it_waits() {
		let mut t = Turn::new(false, false, Some(0));
		assert_eq!(t.step(Ask::No, Some(0), true, false), Act::Keep);
		t.changed(Some(1));
		assert_eq!(t.step(Ask::Wait, Some(1), true, false), Act::Game, "not the other weapon's colours");
		assert_eq!(t.step(Ask::Wait, Some(1), true, false), Act::Keep, "once is enough");
		assert_eq!(t.step(Ask::Got, Some(1), true, false), Act::Take);
		assert!(t.done);
	}

	#[test]
	fn a_moment_of_other_bytes_changes_nothing() {
		let mut t = Turn::new(true, false, Some(0));
		t.changed(Some(9));
		for _ in 0..PATIENCE {
			assert_eq!(t.step(Ask::No, Some(9), true, true), Act::Keep);
		}
		t.changed(Some(0));
		assert!(t.done && !t.bare);
	}

	#[test]
	fn a_paint_without_a_page_ends_with_the_ps2_body_and_comes_back() {
		let mut t = Turn::new(true, false, Some(0));
		t.changed(Some(9));
		let n = (0..100).take_while(|_| t.step(Ask::No, Some(9), true, true) == Act::Keep && !t.bare).count() as u32;
		assert!(n == PATIENCE && t.done && t.bare);
		let mut back = t;
		back.changed(Some(0));
		assert!(back.done && !back.bare, "the old name: its page is still in, nothing is read");
		t.changed(Some(1));
		assert!(!t.done && t.bare, "the PS2 body until the page is there");
		assert_eq!(t.step(Ask::Wait, Some(1), true, true), Act::Keep);
		assert!(t.bare);
		assert_eq!(t.step(Ask::Got, Some(1), true, true), Act::Take);
		assert!(!t.bare);
	}

	#[test]
	fn no_page_at_the_start() {
		let mut t = Turn::new(false, true, Some(9));
		assert!(t.done && t.bare && !t.open());
		t.changed(Some(0));
		assert_eq!(t.step(Ask::Got, Some(0), true, true), Act::Take);
		// As before for a body nobody can stand in for (a weapon): a broken file leaves the game's picture, at once.
		let mut w = Turn::new(false, false, Some(0));
		assert!(w.open() && w.step(Ask::No, Some(0), true, false) == Act::Keep && w.done && !w.bare);
		w.changed(Some(1));
		assert_eq!(w.step(Ask::No, Some(1), true, false), Act::Game, "never an old picture of the game's");
	}

	#[test]
	fn a_weapon_put_away_keeps_its_page() {
		let mut w = Turn::new(true, false, Some(0));
		w.changed(Some(5));
		for _ in 0..100 {
			assert_eq!(w.step(Ask::No, Some(5), true, false), Act::Keep);
		}
		assert!(w.done && !w.bare);
		w.changed(Some(0));
		assert!(w.done, "back in the hand: nothing is read");
		// The page behind a detailed body (not its own) follows the game's picture.
		let mut u = Turn::new(true, false, Some(0));
		u.changed(Some(5));
		assert!((0..100).any(|_| u.step(Ask::No, Some(5), false, false) == Act::Game));
	}
}
