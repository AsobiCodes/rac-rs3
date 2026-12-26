//! Places of detailed bodies on the card (no retail counterpart). A place is one slot of the prop pool with the vertices of one detailed body.
//! Now the places nobody needs go back, the longest idle first, as soon as one is missing.
use std::collections::HashMap;

/// Pictures a place is idle before it goes back together with the ones really needed (one new layout for many instead of one for each).
const IDLE: u32 = 900;

struct Held {
	/// Vertices of one place.
	points: usize,
	/// Per place the picture that needed it last; they are used from the front on, so the last one is idle longest.
	seen: Vec<u32>,
}

#[derive(Default)]
pub(super) struct Places {
	held: HashMap<u32, Held>,
	now: u32,
	back: Vec<(u32, usize)>,
}

/// RAC_TUNE cast_places: 0 = kept for good, as before.
fn on() -> bool {
	crate::devtune::f32("cast_places", 1.) > 0.5
}

impl Places {
	pub fn used(&self) -> usize {
		self.held.values().map(|h| h.points * h.seen.len()).sum()
	}

	/// The next picture. `points`: the size of a body now, None = nobody wears it any more.
	pub fn next(&mut self, points: impl Fn(u32) -> Option<usize>) {
		self.now = self.now.wrapping_add(1);
		for (&alias, h) in &mut self.held {
			if let Some(n) = points(alias) {
				h.points = n;
			}
		}
		if !on() {
			self.held.retain(|&alias, _| points(alias).is_some());
		}
	}

	pub fn count(&self, alias: u32) -> usize {
		self.held.get(&alias).map_or(0, |h| h.seen.len())
	}

	/// Place number `k` of this body is needed in this picture.
	pub fn touch(&mut self, alias: u32, k: usize) {
		let now = self.now;
		if let Some(t) = self.held.get_mut(&alias).and_then(|h| h.seen.get_mut(k)) {
			*t = now;
		}
	}

	/// One more place of `n` vertices. `keep`: how many places of each body stay in any case.
	pub fn take(&mut self, alias: u32, n: usize, maximum: usize, keep: &HashMap<u32, usize>) -> bool {
		let short = (self.used() + n).saturating_sub(maximum);
		if short > 0 && !(on() && n <= maximum && self.free(short, keep)) {
			return false;
		}
		let now = self.now;
		let h = self.held.entry(alias).or_insert(Held { points: n, seen: Vec::new() });
		h.seen.push(now);
		true
	}

	fn free(&mut self, short: usize, keep: &HashMap<u32, usize>) -> bool {
		let mut idle: Vec<(u32, usize, u32)> = Vec::new();
		for (&alias, h) in &self.held {
			let stays = keep.get(&alias).copied().unwrap_or(0);
			idle.extend(h.seen.iter().skip(stays).map(|&t| (self.now.wrapping_sub(t), h.points, alias)));
		}
		if idle.iter().map(|i| i.1).sum::<usize>() < short {
			return false;
		}
		idle.sort_unstable_by(|a, b| b.0.cmp(&a.0).then(a.2.cmp(&b.2)));
		let (mut freed, mut gone) = (0, HashMap::<u32, usize>::new());
		for (age, points, alias) in idle {
			if freed >= short && age < IDLE {
				break;
			}
			freed += points;
			*gone.entry(alias).or_default() += 1;
		}
		eprintln!("studio: {} places of {} bodies on the card go back, {freed} vertices for {short} missing", gone.values().sum::<usize>(), gone.len());
		for (alias, k) in gone {
			if let Some(h) = self.held.get_mut(&alias) {
				h.seen.truncate(h.seen.len().saturating_sub(k));
			}
			self.back.push((alias, k));
		}
		self.held.retain(|_, h| !h.seen.is_empty());
		true
	}

	/// What went back since the last call: (body, number of its last places).
	pub fn returned(&mut self) -> Vec<(u32, usize)> {
		std::mem::take(&mut self.back)
	}
}

/// Bodies that have a detailed model and are drawn with the PS2 one all the same.
#[derive(Default)]
pub(super) struct Old {
	seen: HashMap<(u32, u32), Row>,
}

struct Row {
	pictures: u32,
	told: u32,
	alive: bool,
	body: u64,
}

impl Old {
	pub fn note(&mut self, alias: u32, id: u32, body: u64, why: &str) {
		let r = self.seen.entry((alias, id)).or_insert(Row { pictures: 0, told: 0, alive: true, body });
		if r.body != body {
			*r = Row { pictures: 0, told: 0, alive: true, body };
		}
		r.alive = true;
		r.pictures += 1;
		// After 8 pictures, then ever more seldom.
		if r.pictures >= (r.told * 4).max(8) {
			r.told = r.pictures;
			eprintln!("studio: body {body:016x} (class {alias:x}, record {id:x}) near the camera is the PS2 one for {} pictures: {why}", r.pictures);
		}
	}

	/// The end of a picture: who was not noted is the new one now, or away.
	pub fn end(&mut self) {
		self.seen.retain(|&(alias, id), r| {
			if !r.alive && r.told > 0 {
				eprintln!("studio: body {:016x} (class {alias:x}, record {id:x}): no longer the PS2 one, after {} pictures", r.body, r.pictures);
			}
			std::mem::take(&mut r.alive)
		});
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_longest_idle_places_go_back() {
		let mut p = Places::default();
		let none = HashMap::new();
		p.next(|_| Some(10));
		assert!(p.take(1, 10, 30, &none) && p.take(1, 10, 30, &none));
		p.next(|_| Some(10));
		assert!(p.take(2, 10, 30, &none));
		p.touch(1, 0);
		p.next(|_| Some(10));
		assert!(p.take(3, 10, 30, &none));
		assert_eq!(p.returned(), vec![(1, 1)]);
		assert_eq!((p.count(1), p.count(2), p.count(3), p.used()), (1, 1, 1, 30));
		let keep = HashMap::from([(1, 1), (2, 1), (3, 1)]);
		assert!(!p.take(4, 10, 30, &keep) && p.returned().is_empty());
	}
}
