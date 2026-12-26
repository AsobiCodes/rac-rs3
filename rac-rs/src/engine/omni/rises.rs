//! Which rise of an item's version, as a mod says it (`hud_items.rs`, `Own`), is a level-up the player is to see: each real one once, and nothing
//! else. A pure machine over what the mod says from field to field. A pause, a list that is gone for a while, a load of any save are no rise.
//!
//! A mod that counts its rises (`Own::rise`) decides alone. For one that does not (a line of five numbers) they are counted here: its version is the
//! real one also while the game rests, so it only rises with a level-up or a load. A load is known by experience that went down or by many items
//! whose experience changed in one field; then, and after the first line, `SETTLE` fields set the start.

use super::hud_items::{Own, Rise};
use std::collections::VecDeque;

/// Fields after a load in which a mod without a count of its own may still say what the save holds.
pub const SETTLE: u32 = 100;
/// So many items do not earn experience in one field of play.
const LOAD: usize = 3;

#[derive(Clone, Copy, Default)]
struct Item {
	/// The count that was last taken up, and the version then.
	seen: Option<(Rise, u8)>,
	/// For a mod without a count: the highest version since the load and the count made here.
	version: u8,
	count: Rise,
}

/// A level-up to show: item, first and last version.
pub type Shown = (usize, [u8; 2]);

pub struct Rises<const N: usize> {
	items: [Item; N],
	/// The game's own experience of each item in the last field.
	xp: Option<[u32; N]>,
	/// Rises with every load that was seen here, and the fields since then.
	epoch: u32,
	since: u32,
	/// Not taken yet, each with its load.
	owed: VecDeque<(Shown, u32)>,
}

impl Default for Rise {
	fn default() -> Rise {
		Rise { epoch: 0, rises: 0, from: 1 }
	}
}

impl<const N: usize> Rises<N> {
	pub const fn new() -> Self {
		let item = Item { seen: None, version: 0, count: Rise { epoch: 0, rises: 0, from: 1 } };
		Rises { items: [item; N], xp: None, epoch: 0, since: 0, owed: VecDeque::new() }
	}

	/// One field: what the mod says of each item, and the game's own experience of each.
	pub fn field(&mut self, now: &[Option<Own>; N], xp: &[u32; N]) {
		if let Some(was) = self.xp.replace(*xp) {
			let other = was.iter().zip(xp).filter(|(a, b)| a != b).count();
			if other >= LOAD || was.iter().zip(xp).any(|(a, b)| b < a) {
				(self.epoch, self.since) = (self.epoch.wrapping_add(1), 0);
			}
		}
		if now.iter().any(Option::is_some) {
			self.since = self.since.saturating_add(1);
		}
		for (i, own) in now.iter().enumerate() {
			let Some(own) = own else { continue };
			let (settled, epoch) = (self.since > SETTLE, self.epoch);
			let item = &mut self.items[i];
			let rise = own.rise.unwrap_or_else(|| {
				if item.count.epoch != epoch || !settled {
					(item.count, item.version) = (Rise { epoch, rises: 0, from: own.version }, own.version);
				} else if own.version > item.version {
					if item.version > 0 {
						item.count = Rise { epoch, rises: item.count.rises + 1, from: item.version };
					}
					item.version = own.version;
				}
				item.count
			});
			let first = match item.seen.replace((rise, own.version)) {
				Some((was, _)) if was.epoch != rise.epoch || rise.rises < was.rises => {
					self.owed.retain(|o| o.1 == rise.epoch); // the others are of a game that is no more
					continue;
				}
				Some((was, _)) if rise.rises == was.rises => continue,
				Some((was, _)) if rise.rises == was.rises + 1 => rise.from,
				Some((_, version)) => version.min(rise.from),
				None => continue,
			};
			if first >= own.version {
				continue;
			}
			match self.owed.iter_mut().map(|o| &mut o.0).find(|o| o.0 == i) {
				Some(o) => o.1[1] = own.version,
				None => self.owed.push_back(((i, [first, own.version]), rise.epoch)),
			}
		}
	}

	/// The item has a level-up that was not taken yet.
	pub fn owes(&self, item: usize) -> bool {
		self.owed.iter().any(|o| o.0.0 == item)
	}

	/// The next level-up to show, once.
	pub fn next(&mut self) -> Option<Shown> {
		Some(self.owed.pop_front()?.0)
	}

	/// Nobody shows any now: they are over.
	pub fn drop_all(&mut self) {
		self.owed.clear();
	}

	/// The game itself showed a rise of `item`: what the mod says next is the start.
	pub fn shown(&mut self, item: usize) {
		if let Some(i) = self.items.get_mut(item) {
			(i.seen, i.version) = (None, 0);
		}
		self.owed.retain(|o| o.0.0 != item);
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	/// Three items and more; the first one is watched.
	struct Play {
		r: Rises<4>,
		xp: [u32; 4],
		own: [Option<Own>; 4],
	}

	fn own(version: u8, rise: Option<(u32, u32, u8)>) -> Option<Own> {
		let rise = rise.map(|(epoch, rises, from)| Rise { epoch, rises, from });
		Some(Own { version, factor: 1., have: 0, span: 1, max: 1, more: 0, hit: rise.map(|_| 1.), rise })
	}

	impl Play {
		fn new(first: Option<Own>) -> Play {
			Play { r: Rises::new(), xp: [100; 4], own: [first, None, None, None] }
		}

		/// `n` fields; what is to be shown in them.
		fn run(&mut self, n: u32) -> Vec<Shown> {
			let mut out = Vec::new();
			for _ in 0..n {
				self.r.field(&self.own, &self.xp);
				out.extend(std::iter::from_fn(|| self.r.next()));
			}
			out
		}

		fn say(&mut self, o: Option<Own>, n: u32) -> Vec<Shown> {
			self.own[0] = o;
			self.run(n)
		}
	}

	#[test]
	fn a_real_rise_is_shown_once_also_in_the_first_fields() {
		let mut p = Play::new(own(3, Some((1, 0, 3))));
		assert!(p.run(5).is_empty(), "what stands at the start is no rise");
		p.xp[0] += 40;
		assert_eq!(p.say(own(4, Some((1, 1, 3))), 300), [(0, [3, 4])]);
		// The very next field after the menu, and the next version at once.
		assert_eq!(p.say(own(5, Some((1, 2, 4))), 300), [(0, [4, 5])]);
	}

	#[test]
	fn pause_and_alt_tab_show_nothing_and_lose_nothing() {
		for count in [Some((1, 0, 4)), None] {
			let mut p = Play::new(own(4, count));
			assert!(p.run(200).is_empty());
			// The page is up: the mod says the same, or for some fields nothing at all (a film, its page made anew, the window away).
			for _ in 0..5 {
				assert!(p.say(None, 40).is_empty());
				assert!(p.say(own(4, count), 1).is_empty());
			}
			p.xp[0] += 40;
			let next = count.map(|_| (1, 1, 4));
			assert_eq!(p.say(own(5, next), 200), [(0, [4, 5])], "a rise right after it");
			// The rise falls into the time without a list.
			assert!(p.say(None, 40).is_empty());
			assert_eq!(p.say(own(6, count.map(|_| (1, 2, 5))), 200), [(0, [5, 6])]);
		}
	}

	#[test]
	fn loads_show_nothing_and_the_next_rise_counts() {
		// An older save, the same save, a further one: a new epoch each.
		let mut p = Play::new(own(4, Some((1, 2, 3))));
		p.run(200);
		for (epoch, version) in [(2, 2), (3, 2), (4, 8)] {
			p.xp = [u32::from(version) * 10; 4];
			assert!(p.say(own(version, Some((epoch, 0, version))), 50).is_empty());
		}
		p.xp[0] += 1;
		assert_eq!(p.say(own(8, Some((4, 0, 8))), 1), []);
		p.say(own(2, Some((5, 0, 2))), 1);
		assert_eq!(p.say(own(3, Some((5, 1, 2))), 9), [(0, [2, 3])], "the second field after a load");
		// A rise that was not shown yet is gone with its game.
		p.own[0] = own(4, Some((5, 2, 3)));
		p.r.field(&p.own, &p.xp);
		assert!(p.r.owes(0));
		assert!(p.say(own(1, Some((6, 0, 1))), 5).is_empty() && !p.r.owes(0));
	}

	#[test]
	fn loads_with_a_mod_that_does_not_count() {
		let mut p = Play::new(own(4, None));
		p.run(200);
		p.xp = [10, 20, 30, 40]; // an older save; the mod reads its own part some fields later
		assert!(p.run(30).is_empty());
		assert!(p.say(own(2, None), 200).is_empty());
		assert!(p.run(100).is_empty(), "the same save again");
		p.xp = [900; 4]; // a further one
		assert!(p.run(30).is_empty());
		assert!(p.say(own(7, None), 200).is_empty());
		p.xp[0] += 40;
		assert_eq!(p.say(own(8, None), 200), [(0, [7, 8])]);
	}

	#[test]
	fn two_versions_at_once_and_two_items_at_once() {
		let mut p = Play::new(own(2, Some((1, 0, 2))));
		p.own[1] = own(1, Some((1, 0, 1)));
		p.run(5);
		p.own = [own(4, Some((1, 1, 2))), own(2, Some((1, 1, 1))), None, None];
		assert_eq!(p.run(100), [(0, [2, 4]), (1, [1, 2])]);
		// Two rises between two looks.
		assert_eq!(p.say(own(6, Some((1, 3, 5))), 9), [(0, [4, 6])]);
		// Nobody has taken the first when the second comes: one scene, first to last.
		p.own[0] = own(7, Some((1, 4, 6)));
		p.r.field(&p.own, &p.xp);
		p.own[0] = own(8, Some((1, 5, 7)));
		p.r.field(&p.own, &p.xp);
		assert_eq!((p.r.next(), p.r.next()), (Some((0, [6, 8])), None));
	}

	#[test]
	fn a_mod_goes_off_and_on() {
		let mut p = Play::new(own(4, Some((1, 1, 3))));
		p.run(200);
		assert!(p.say(None, 500).is_empty());
		// Meanwhile the game itself showed the next one.
		p.r.shown(0);
		assert!(p.say(own(5, Some((1, 2, 4))), 100).is_empty());
		assert_eq!(p.say(own(6, Some((1, 3, 5))), 100), [(0, [5, 6])]);
		// A version given back (a purchase undone) is no rise, and neither is its return without a count.
		assert!(p.say(own(5, Some((1, 3, 5))), 100).is_empty());
		assert!(p.say(own(6, Some((1, 3, 5))), 100).is_empty());
		let mut p = Play::new(own(5, None));
		p.run(200);
		assert!(p.say(own(4, None), 100).is_empty() && p.say(own(5, None), 100).is_empty());
	}
}
