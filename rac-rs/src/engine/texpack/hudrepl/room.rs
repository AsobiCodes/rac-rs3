//! [SK ROOM] Room for the next decoded picture. The registry keeps every picture it decoded, and only R&C1 empties it at a level load: after a few
//! planets its 512 MB were full, every further page was refused for good and a figure kept the game's small picture on the new body
//! (Skidd's talk on the ocean planet). Now the pictures nobody has asked for the longest go first; asked for again they are decoded again.
use super::{Shared, Slot, State};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::Instant;

/// A picture nobody has taken yet stays this long: its asker looks once a field.
const WAIT_MS: u64 = 30_000;

fn now() -> u64 {
	static START: OnceLock<Instant> = OnceLock::new();
	START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// When a slot's picture was last asked for, and whether anybody has taken it.
#[derive(Default)]
pub(super) struct Use {
	seen: AtomicU64,
	taken: AtomicBool,
}

impl Use {
	pub(super) fn decoded(&self) {
		self.taken.store(false, Relaxed);
		self.seen.store(now(), Relaxed);
	}

	pub(super) fn take(&self) {
		self.taken.store(true, Relaxed);
		self.seen.store(now(), Relaxed);
	}
}

/// Bytes of decoded pictures `sh` may hold (`RAC_TUNE pages_mb`: a smaller store, to see what happens when it is full).
pub(super) fn budget(sh: &Shared) -> usize {
	let mb = crate::devtune::f32("pages_mb", 0.);
	if mb > 0. { sh.budget.min((mb * 1048576.) as usize) } else { sh.budget }
}

/// Is there room for `bytes` more? Drops the pictures not asked for the longest until there is. A picture larger than the whole store drops nothing.
pub(super) fn make(sh: &Shared, bytes: usize) -> bool {
	let budget = budget(sh);
	let full = || sh.used.load(Relaxed).saturating_add(bytes) > budget;
	if !full() {
		return true;
	}
	if bytes > budget || crate::devtune::f32("pages_rotate", 1.) <= 0.5 {
		return false;
	}
	let old: Vec<(u64, Arc<Slot>)> = {
		let mut kept = sh.kept.lock().unwrap_or_else(|e| e.into_inner());
		kept.retain(|w| w.upgrade().is_some_and(|s| s.state() == State::Ready));
		kept.iter().filter_map(Weak::upgrade).map(|s| (s.used.seen.load(Relaxed), s)).collect()
	};
	let n = old.len();
	let room = drop_oldest(old, now(), full);
	static SAID: AtomicU64 = AtomicU64::new(0);
	if SAID.fetch_add(1, Relaxed) < 20 {
		eprintln!("texpack store: full with {n} pages, the oldest go: {} of {} MB now, room {room}", sh.used.load(Relaxed) >> 20, budget >> 20);
	}
	room
}

/// The old level is left: its pictures go, so the store does not grow from planet to planet. What the next one asks for is decoded again.
pub(super) fn level_left(sh: &Shared) {
	if crate::devtune::f32("pages_rotate", 1.) <= 0.5 {
		return;
	}
	let before = sh.used.load(Relaxed);
	let old: Vec<(u64, Arc<Slot>)> = {
		let mut kept = sh.kept.lock().unwrap_or_else(|e| e.into_inner());
		kept.retain(|w| w.upgrade().is_some_and(|s| s.state() == State::Ready));
		kept.iter().filter_map(Weak::upgrade).map(|s| (s.used.seen.load(Relaxed), s)).collect()
	};
	drop_oldest(old, now(), || true);
	eprintln!("texpack store: level left, {} of {} MB stay", sh.used.load(Relaxed) >> 20, before >> 20);
}

/// [once per file, 60 at most] A page the store has no room for: the body keeps the game's small picture.
pub(super) fn refused(sh: &Shared, path: &std::path::Path, bytes: usize) {
	static SAID: Mutex<Vec<std::path::PathBuf>> = Mutex::new(Vec::new());
	let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
	if said.len() < 60 && !said.iter().any(|p| p == path) {
		said.push(path.to_path_buf());
		eprintln!("texpack store: FULL ({} of {} MB), the page {} ({} MB) is refused, the game's small one stays", sh.used.load(Relaxed) >> 20, budget(sh) >> 20, path.display(), bytes >> 20);
	}
}

fn drop_oldest(mut old: Vec<(u64, Arc<Slot>)>, now: u64, full: impl Fn() -> bool) -> bool {
	old.retain(|(seen, s)| s.used.taken.load(Relaxed) || now.saturating_sub(*seen) > WAIT_MS);
	old.sort_by_key(|x| x.0);
	for (_, s) in old {
		s.discard();
		if !full() {
			return true;
		}
	}
	false
}

/// The slot holds a picture now.
pub(super) fn keep(sh: &Shared, slot: &Arc<Slot>) {
	sh.kept.lock().unwrap_or_else(|e| e.into_inner()).push(Arc::downgrade(slot));
}

#[cfg(test)]
mod tests {
	use super::*;
	use std::cell::Cell;

	#[test]
	fn the_oldest_taken_picture_goes_first_and_a_new_one_stays() {
		let slot = |taken: bool| {
			let s = Arc::new(Slot::new(State::Ready, None));
			*s.img.lock().unwrap() = Some(Arc::new(super::super::HudImg { w: 1, h: 1, rgba: vec![0; 4] }));
			s.used.taken.store(taken, Relaxed);
			s
		};
		let (a, b, c) = (slot(true), slot(true), slot(false));
		let asked = Cell::new(0);
		let list = vec![(20, b.clone()), (10, a.clone()), (5, c.clone())];
		assert!(drop_oldest(list, 1000, || { asked.set(asked.get() + 1); asked.get() < 1 }));
		assert_eq!((a.state(), b.state(), c.state()), (State::Dropped, State::Ready, State::Ready));
		assert!(!drop_oldest(vec![(5, c.clone())], 1000, || true), "nobody has taken it yet: it stays");
		assert!(!drop_oldest(vec![(5, c.clone())], WAIT_MS + 6, || true));
		assert_eq!(c.state(), State::Dropped, "nobody came for it");
	}
}
