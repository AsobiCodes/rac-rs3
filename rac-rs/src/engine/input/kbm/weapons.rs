//! [b159 CONTROLS2] Weapon keys (from R&C3's `weapon_keys.rs`, now for every game): keys 1..8 pick the cells of the weapon ring, the mouse
//! wheel the next / previous usable cell, one key the weapon held before (PC ids `pc::WEAPON0` .. `pc::W_LAST`).
//!
//! The games open the ring while Triangle is held, take the cell from the left stick (cell 0 up, clockwise) and equip it when Triangle is let
//! go. A weapon key plays that hand on the pad; nothing is written to the game. The game pack reads its ring (`Ring`) and knows how
//! long its ring needs (`Timing`): with a word that says "the ring takes the stick now" (`open`) the push starts then, else after
//! `first` fields. A pick the hand does not show `settle` fields later is played once more. Notches add up while a pick runs. No pick
//! starts while the game offers an interaction (Triangle would take it) or the player holds Triangle himself; such a press is dropped.
use super::live;
use super::opts;
use super::sit::{self, Offer};
use super::types::*;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

const TRIANGLE: u16 = 0x10;

/// The weapon ring as the game holds it now.
#[derive(Clone, Copy, Debug)]
pub struct Ring {
	/// Item ids, 0 = empty.
	pub cells: [u32; 8],
	/// The item in hand.
	pub hand: u32,
	/// The weapon before, when the game keeps it (None = the engine remembers the last change of `hand`).
	pub last: Option<u32>,
	/// Bit per cell: owned, and it has ammo or needs none (the option Skip empty weapons).
	pub usable: u8,
	/// A pick may start.
	pub play: bool,
	/// The ring is up and takes the stick (None = the game has no such word).
	pub open: Option<bool>,
}

/// Fields.
#[derive(Clone, Copy, Debug)]
pub struct Timing {
	/// Triangle down before the first push (with `open`: the most it waits).
	pub first: u32,
	/// One push through the cell, the pause between two, how many.
	pub push: u32,
	pub gap: u32,
	pub pulses: u32,
	/// Triangle still down after the last push.
	pub tail: u32,
	/// Triangle up after a pick.
	pub rest: u32,
	/// Then the wait for the hand to show the pick, and how often a missed pick is played again.
	pub settle: u32,
	pub retries: u8,
}

impl Timing {
	/// For a field without a ring.
	pub const ZERO: Timing = Timing { first: 0, push: 0, gap: 0, pulses: 0, tail: 0, rest: 0, settle: 0, retries: 0 };
}

/// The native "last weapon" of the games: Triangle tapped twice (fields down, up, down).
const TAPS: u32 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Req {
	#[default]
	None,
	Cell(u8),
	/// Usable cells on (+) or back (-) from the weapon in hand.
	Step(i32),
	Last,
}

impl Req {
	/// Adds a press of PC action `id`: steps add up, a cell or Last replaces what waits.
	pub fn add(self, id: u8) -> Req {
		match (self, id) {
			(Req::Step(n), pc::W_NEXT) => Req::Step(n + 1),
			(Req::Step(n), pc::W_PREV) => Req::Step(n - 1),
			(_, pc::W_NEXT) => Req::Step(1),
			(_, pc::W_PREV) => Req::Step(-1),
			(_, pc::W_LAST) => Req::Last,
			(_, c) if (pc::WEAPON0..pc::WEAPON0 + 8).contains(&c) => Req::Cell(c - pc::WEAPON0),
			(r, _) => r,
		}
	}
}

static WAITING: Mutex<Req> = Mutex::new(Req::None);
static PREV: AtomicU32 = AtomicU32::new(0);

/// A press of weapon action `id`.
pub fn press(id: u8) {
	if let Ok(mut w) = WAITING.lock() {
		*w = w.add(id);
	}
}

/// Window, every poll: the PC bits held (`Out::pc`); the rising edges of the weapon bits are presses. A wheel notch is never in them (`eval.rs`),
/// it comes through `notch`.
pub fn keys(bits: u32) {
	let bits = bits & pc::W_BITS;
	let fresh = bits & !PREV.swap(bits, Ordering::Relaxed);
	(0..32u8).filter(|i| fresh & (1 << i) != 0).for_each(press);
}

/// Window: one wheel notch; it presses the weapon action it is bound to, once per notch. True = it was bound to one.
pub fn notch(up: bool) -> bool {
	let w = Input::Wheel(if up { Wheel::Up } else { Wheel::Down });
	let ids: Vec<u8> = live::binds().pc_actions(live::table(), w).filter(|id| pc::W_BITS & (1 << id) != 0).collect();
	ids.iter().for_each(|&id| press(id));
	!ids.is_empty()
}

fn take() -> Req {
	WAITING.lock().map(|mut w| std::mem::take(&mut *w)).unwrap_or_default()
}

/// The full push `(lx, ly)` through cell `c`.
pub fn cell_stick(c: u8) -> (u8, u8) {
	[(0x80, 0x00), (0xff, 0x00), (0xff, 0x80), (0xff, 0xff), (0x80, 0xff), (0x00, 0xff), (0x00, 0x80), (0x00, 0x00)][(c & 7) as usize]
}

type Same = fn(u32, u32) -> bool;

/// The cell a request picks (None: nothing to do). `usable` counts for Next / Previous only: a number key takes any filled cell.
pub fn target(r: Req, g: &Ring, hand: u32, last: Option<u32>, same: Same) -> Option<u8> {
	let cur = (0..8).find(|&c| g.cells[c] != 0 && same(hand, g.cells[c]));
	let pick = match r {
		Req::None | Req::Step(0) => return None,
		Req::Cell(c) => c as usize & 7,
		Req::Last => (0..8).find(|&c| g.cells[c] != 0 && last.is_some_and(|l| same(l, g.cells[c])))?,
		Req::Step(n) => {
			let ok = |c: &usize| g.cells[*c] != 0 && (g.usable >> *c & 1 != 0 || cur == Some(*c));
			let v: Vec<usize> = (0..8).filter(ok).collect();
			if v.is_empty() {
				return None;
			}
			let len = v.len() as i32;
			// From the hand's cell; with no weapon of the ring in hand, one step on is the first cell (one back the last).
			let at = match cur.and_then(|c| v.iter().position(|&f| f == c)) {
				Some(p) => p as i32,
				None if n > 0 => -1,
				None => len,
			};
			v[(at + n).rem_euclid(len) as usize]
		}
	};
	(g.cells[pick] != 0 && cur != Some(pick)).then_some(pick as u8)
}

#[derive(Clone, Copy, Debug)]
struct Run {
	cell: u8,
	/// Fields since Triangle went down, fields since the pushes began (None = not yet).
	t: u32,
	push: Option<u32>,
}

/// The game thread's side, before the pad goes to the game.
#[derive(Default)]
pub struct WeaponKeys {
	run: Option<Run>,
	rest: u32,
	hand: u32,
	last: Option<u32>,
	/// The cell of the last pick until the hand shows it: (cell, fields left, retries done).
	check: Option<(u8, u32, u8)>,
	/// The pick that started last is a retry (for a log).
	pub retry: bool,
	/// The game itself goes back to the last weapon on a double tap of Triangle: the Last weapon key plays that, no ring shows.
	pub tap_last: bool,
	taps: Option<u32>,
}

impl WeaponKeys {
	/// For a game that goes back to the last weapon itself on a double tap of Triangle (`tap_last`).
	pub fn with_tap_last() -> Self {
		WeaponKeys { tap_last: true, ..Default::default() }
	}

	/// A pick runs: Triangle and the left stick are the weapon key's.
	pub fn busy(&self) -> bool {
		self.run.is_some() || self.rest > 0 || self.taps.is_some()
	}

	/// One field; `pb` / `ps` = the pad the game is about to get (`[rx, ry, lx, ly]`), `same(hand, cell)` = the hand is this cell's weapon.
	/// `frozen` = a menu, scene or load: a running pick ends, presses are dropped. Returns the cell when a pick starts.
	pub fn field(&mut self, g: &Ring, tm: &Timing, same: Same, frozen: bool, pb: &mut u16, ps: &mut [u8; 4]) -> Option<u8> {
		if g.hand != self.hand {
			if self.hand != 0 {
				self.last = Some(self.hand);
			}
			self.hand = g.hand;
		}
		if frozen {
			(self.run, self.rest, self.check, self.taps) = (None, 0, None, None);
			let _ = take();
			return None;
		}
		if let Some(t) = self.taps {
			if t / TAPS % 2 == 0 {
				*pb |= TRIANGLE;
			} else {
				*pb &= !TRIANGLE;
			}
			self.taps = (t + 1 < 3 * TAPS).then_some(t + 1);
			self.rest = if self.taps.is_none() { tm.rest } else { 0 };
			return None;
		}
		if let Some(mut r) = self.run {
			if self.play(&mut r, g, tm, pb, ps) {
				self.run = Some(r);
				return None;
			}
			self.run = None;
			self.rest = tm.rest;
			let tries = self.check.map_or(0, |c| c.2);
			self.check = Some((r.cell, tm.settle, tries));
		}
		if self.rest > 0 {
			self.rest -= 1;
			*pb &= !TRIANGLE;
			return None;
		}
		let play = g.play && *pb & TRIANGLE == 0 && !matches!(sit::play().offer, Offer::Button(_));
		// A pick the hand does not show yet is where the next step starts from.
		let mut from = g.hand;
		if let Some((cell, left, tries)) = self.check {
			let id = g.cells[cell as usize & 7];
			if same(g.hand, id) || !play {
				self.check = None;
			} else if left > 0 {
				self.check = Some((cell, left - 1, tries));
				from = id;
			} else {
				self.check = None;
				if tries < tm.retries && WAITING.lock().map_or(true, |w| *w == Req::None) {
					return Some(self.start(cell, tries + 1, tm, pb, ps));
				}
			}
		}
		let r = take();
		if r == Req::None || !play {
			return None;
		}
		if r == Req::Last && self.tap_last {
			self.check = None;
			self.taps = Some(1);
			*pb |= TRIANGLE;
			return None;
		}
		let mut g = *g;
		if !opts::skip_empty() {
			g.usable = 0xff;
		}
		let cell = target(r, &g, from, g.last.filter(|&l| l != 0).or(self.last), same)?;
		Some(self.start(cell, 0, tm, pb, ps))
	}

	/// For a game that takes the item itself (no hand on the pad): the cell the presses since the last field ask for. `from` = what a step counts
	/// from (a pick that is not through yet). A number key gives its cell even when that weapon is in hand: it replaces a pick that waits.
	pub fn ask(&mut self, g: &Ring, from: u32, same: Same, frozen: bool) -> Option<u8> {
		if g.hand != self.hand {
			if self.hand != 0 {
				self.last = Some(self.hand);
			}
			self.hand = g.hand;
		}
		let r = take();
		if frozen || !g.play {
			return None;
		}
		if let Req::Cell(c) = r {
			return (g.cells[c as usize & 7] != 0).then_some(c & 7);
		}
		let mut g = *g;
		if !opts::skip_empty() {
			g.usable = 0xff;
		}
		target(r, &g, from, g.last.filter(|&l| l != 0).or(self.last), same)
	}

	/// One field of the running pick; false = it is over (Triangle is let go in this field).
	fn play(&mut self, r: &mut Run, g: &Ring, tm: &Timing, pb: &mut u16, ps: &mut [u8; 4]) -> bool {
		let ready = g.open.unwrap_or(false) || r.t >= tm.first;
		if r.push.is_none() && ready {
			r.push = Some(0);
		}
		let every = tm.push + tm.gap;
		let mut on = false;
		if let Some(p) = r.push {
			let end = every * tm.pulses.saturating_sub(1) + tm.push + tm.tail;
			if p >= end {
				return false;
			}
			on = p / every < tm.pulses && p % every < tm.push;
			r.push = Some(p + 1);
		}
		r.t += 1;
		*pb |= TRIANGLE;
		(ps[2], ps[3]) = if on { cell_stick(r.cell) } else { (0x80, 0x80) };
		true
	}

	fn start(&mut self, cell: u8, tries: u8, tm: &Timing, pb: &mut u16, ps: &mut [u8; 4]) -> u8 {
		self.run = Some(Run { cell, t: 1, push: None });
		self.check = Some((cell, tm.settle, tries));
		self.retry = tries > 0;
		*pb |= TRIANGLE;
		(ps[2], ps[3]) = (0x80, 0x80);
		cell
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	const R: [u32; 8] = [0x27, 0x77, 0x2f, 0, 0x37, 0x3f, 0, 0x4f];
	const T: Timing = Timing { first: 11, push: 5, gap: 5, pulses: 3, tail: 1, rest: 3, settle: 25, retries: 1 };

	fn same(a: u32, b: u32) -> bool {
		a == b
	}

	fn ring(hand: u32, usable: u8) -> Ring {
		Ring { cells: R, hand, last: None, usable, play: true, open: None }
	}

	#[test]
	fn requests_and_targets() {
		assert_eq!(Req::None.add(pc::W_NEXT).add(pc::W_NEXT).add(pc::W_PREV), Req::Step(1));
		assert_eq!(Req::Step(3).add(pc::WEAPON0 + 4), Req::Cell(4));
		let g = ring(9, 0xff);
		assert_eq!(target(Req::Cell(2), &g, 9, None, same), Some(2));
		assert_eq!(target(Req::Cell(3), &g, 9, None, same), None, "empty");
		assert_eq!(target(Req::Cell(2), &g, 0x2f, None, same), None, "in hand");
		assert_eq!(target(Req::Step(1), &g, 9, None, same), Some(0));
		assert_eq!(target(Req::Step(-1), &g, 9, None, same), Some(7));
		assert_eq!(target(Req::Step(1), &g, 0x4f, None, same), Some(0), "wraps");
		assert_eq!(target(Req::Last, &g, 0x27, Some(0x3f), same), Some(5));
		let dry = ring(0x27, 0b1111_1001);
		assert_eq!(target(Req::Step(1), &dry, 0x27, None, same), Some(4), "cells 1 and 2 are empty weapons");
		assert_eq!(target(Req::Cell(1), &dry, 0x27, None, same), Some(1), "a number key still takes it");
	}

	#[test]
	fn a_pick_is_triangle_with_the_stick_through_the_cell() {
		let _g = super::super::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
		sit::set_play(sit::Play { offer: Offer::Nothing, ..Default::default() });
		let _ = take();
		press(pc::WEAPON0 + 2);
		let mut k = WeaponKeys::default();
		let mut seen = Vec::new();
		for f in 0..40 {
			let (mut b, mut s) = (0u16, [0x80, 0x80, 0x80, 0x00]);
			let started = k.field(&ring(9, 0xff), &T, same, false, &mut b, &mut s);
			assert_eq!(started.is_some(), f == 0);
			seen.push((b != 0, (s[2], s[3])));
		}
		assert_eq!(seen[1].1, (0x80, 0x80), "the run key does not pick a cell");
		assert_eq!(seen.iter().take_while(|s| s.0).count(), 37, "11 + 3 pushes + 1 (R&C3's T_FIELDS)");
		assert_eq!(seen.iter().enumerate().filter(|(_, s)| s.1 == (0xff, 0x80)).map(|(i, _)| i).collect::<Vec<_>>(), [11, 12, 13, 14, 15, 21, 22, 23, 24, 25, 31, 32, 33, 34, 35]);
		// With the ring's own word the push starts at once.
		let mut k = WeaponKeys::default();
		press(pc::WEAPON0 + 2);
		let mut g = ring(9, 0xff);
		for f in 0..4 {
			g.open = Some(f >= 2);
			let (mut b, mut s) = (0u16, [0x80; 4]);
			k.field(&g, &T, same, false, &mut b, &mut s);
			assert_eq!((s[2], s[3]) == (0xff, 0x80), f >= 2);
		}
		// The game's own double tap.
		let mut k = WeaponKeys { tap_last: true, ..Default::default() };
		press(pc::W_LAST);
		let taps: String = (0..12).map(|_| { let mut b = 0; k.field(&ring(9, 0xff), &T, same, false, &mut b, &mut [0x80; 4]); if b == 0 { '0' } else { '1' } }).collect();
		assert_eq!(taps, "111000111000");
		// An offer: Triangle would take it.
		sit::set_play(sit::Play { offer: Offer::Button(0x10), ..Default::default() });
		let mut k = WeaponKeys::default();
		press(pc::WEAPON0 + 2);
		let mut b = 0;
		assert_eq!(k.field(&ring(9, 0xff), &T, same, false, &mut b, &mut [0x80; 4]), None);
		assert_eq!(b, 0);
		sit::set_play(sit::Play::default());
	}
}
