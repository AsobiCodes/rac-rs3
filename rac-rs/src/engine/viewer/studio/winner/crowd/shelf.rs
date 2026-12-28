//! The picture places of live bodies (one 512 layer each, `CAST_LAYERS`) are used again.
//! Now the pictures nobody has shown for longest make room. A picture is in use as
//! long as a body that was handed over has it: that list is what the picture, the shadows and the reflections are drawn from.
//! RAC_TUNE cast_reuse=0: as before. cast_layers=N: fewer places, to try it (read when a map loads).
use super::{CAST_LAYERS, Crowd, paged};
use std::collections::{HashMap, HashSet};

/// So many places are kept free between two pictures.
const SPARE: usize = 24;
/// Pictures drawn since the last use: between two pictures, and when a place is needed at once. Never the one before or the one under way.
const OLD: u32 = 240;
const LEAST: u32 = 8;
/// Pictures of effects are never given back; they get no more than this share of the places (more of them stay in the old draw, as they did with all places taken).
const EFFECTS: u32 = 3;

pub(super) fn places() -> u32 {
	(crate::devtune::f32("cast_layers", CAST_LAYERS as f32) as u32).clamp(8, CAST_LAYERS)
}
fn on() -> bool {
	crate::devtune::f32("cast_reuse", 1.) > 0.5
}

#[derive(Default)]
pub(super) struct Shelf {
	/// Number of the picture under way.
	pub round: u32,
	next_look: u32,
	/// Texture key -> the picture it was last asked for in.
	asked: HashMap<u32, u32>,
	pub(super) layers: Vec<u32>,
	/// Places given away for the first time. A place that no name stands for any more (a plain picture that got a companion) stays counted.
	pub(super) high: u32,
	pub(super) pages: Vec<u32>,
	told: u32,
}

/// The keys to give away: longest unused first, none used after `before`, none of `held`.
fn choose(used: &HashMap<u32, u32>, held: &HashSet<u32>, before: u32, places: impl Fn(u32) -> usize, want: usize) -> HashSet<u32> {
	let mut old: Vec<(u32, u32)> = used.iter().filter(|(k, at)| **at <= before && !held.contains(k)).map(|(&k, &at)| (at, k)).collect();
	old.sort_unstable();
	let mut n = 0;
	old.into_iter()
		.take_while(|&(_, k)| {
			let go = n < want;
			n += places(k);
			go
		})
		.map(|(_, k)| k)
		.collect()
}

impl Crowd {
	pub(super) fn forget_shelf(&mut self) {
		self.shelf = Shelf::default();
	}
	/// A picture begins.
	pub(super) fn next_round(&mut self) {
		let s = &mut self.shelf;
		s.round = s.round.wrapping_add(1);
		if s.round >= s.next_look && self.free_layers() < SPARE {
			self.shelf.next_look = self.shelf.round + 30;
			self.make_room(SPARE, OLD);
		}
	}
	pub(super) fn ask(&mut self, key: u32) {
		self.shelf.asked.insert(key, self.shelf.round);
	}
	fn free_layers(&self) -> usize {
		self.max_tex.saturating_sub(self.shelf.high) as usize + self.shelf.layers.len()
	}
	/// The place a new picture would get, for the log.
	pub(super) fn next_layer(&self) -> u32 {
		self.shelf.layers.last().copied().unwrap_or(self.first_layer + self.shelf.high)
	}
	/// A free place; the caller enters it into `layers` or `fx`, or gives it back.
	pub(super) fn take_layer(&mut self) -> Option<u32> {
		if self.free_layers() == 0 {
			self.make_room(SPARE / 2, LEAST);
		}
		if let Some(i) = self.shelf.layers.iter().rposition(|&n| !self.private.armed || !self.reserved(n, false)) {
			return Some(self.shelf.layers.swap_remove(i));
		}
		if self.shelf.high >= self.max_tex { return None }
		let at = self.first_layer + self.shelf.high;
		self.shelf.high += 1;
		Some(at)
	}
	pub(super) fn give_layer(&mut self, layer: u32) {
		self.shelf.layers.push(layer);
	}
	pub(super) fn effects_full(&self) -> bool {
		on() && self.fx.len() as u32 >= self.max_tex / EFFECTS
	}
	/// A page record that was given back. `far`: the reserve behind the pivot is open to it (style 39).
	pub(super) fn old_page(&mut self, far: bool) -> Option<u32> {
		let end = self.first_page + self.page_slots;
		let at = self.shelf.pages.iter().position(|&p| (p < end || far) && (!self.private.armed || !self.reserved(p, true)))?;
		// Given back pages count as extra ones, so that the numbers behind them stay as they are.
		self.extra_descriptors -= 1;
		Some(self.shelf.pages.swap_remove(at))
	}
	pub(super) fn give_page(&mut self, page: u32) {
		self.extra_descriptors += 1;
		self.shelf.pages.push(page);
	}
	fn make_room(&mut self, want: usize, age: u32) {
		let Some(before) = self.shelf.round.checked_sub(age).filter(|_| on()) else { return };
		let of: HashMap<u32, u32> = self.pages.iter().map(|(&(key, _), &page)| (page, key)).collect();
		let mut used: HashMap<u32, u32> = self.layers.keys().filter(|k| **k & paged::DATA == 0).map(|&k| (k, self.shelf.asked.get(&k).copied().unwrap_or(0))).collect();
		let mut held = HashSet::new();
		for e in self.slots.values() {
			for key in e.used.iter().filter_map(|p| of.get(p)) {
				if let Some(at) = used.get_mut(key) {
					*at = (*at).max(e.seen);
				}
			}
			// The four records of a moving picture are private to the body.
			held.extend(e.picture.map(|p| p.key));
		}
		let have = self.free_layers();
		let gone = choose(&used, &held, before, |k| 1 + usize::from(self.layers.contains_key(&(k | paged::DATA))), want.saturating_sub(have));
		if gone.is_empty() {
			return;
		}
		self.known.retire(&gone);
		let bodies = self.slots.len();
		self.slots.retain(|_, e| !e.used.iter().any(|p| of.get(p).is_some_and(|k| gone.contains(k))));
		for key in &gone {
			for k in [*key, *key | paged::DATA] {
				if let Some(layer) = self.layers.remove(&k) {
					self.shelf.layers.push(layer);
				}
			}
			self.shelf.asked.remove(key);
		}
		let pages: Vec<_> = self.pages.iter().filter(|((k, _), _)| gone.contains(k)).map(|(k, p)| (*k, *p)).collect();
		for (k, page) in pages {
			self.pages.remove(&k);
			self.give_page(page);
		}
		self.shelf.told += 1;
		if self.shelf.told <= 20 {
			eprintln!("winner: {} pictures of {} bodies not seen for {age} pictures make room, {} of {} places free", gone.len(), bodies - self.slots.len(), self.free_layers(), self.max_tex);
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_longest_unused_goes_and_nothing_in_use() {
		let used = HashMap::from([(1, 5), (2, 90), (3, 7), (4, 1), (5, 6)]);
		let held = HashSet::from([4]);
		assert_eq!(choose(&used, &held, 50, |_| 1, 2), HashSet::from([1, 5]));
		assert_eq!(choose(&used, &held, 50, |_| 1, 9), HashSet::from([1, 3, 5]));
		assert_eq!(choose(&used, &held, 50, |_| 2, 2), HashSet::from([1]));
		assert!(choose(&used, &held, 50, |_| 1, 0).is_empty());
	}
}
