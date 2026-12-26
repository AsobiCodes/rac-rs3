//! [PC] [062] One way for every weapon pick (wheel, number keys, mouse wheel, pad): the picked item is remembered, the last one wins, and it
//! is handed to the game with the game's own request word until Ratchet really holds it. Behind `RAC_TUNE wheel_fast` (quick_pick.rs `on`).
//!
//! Retail [C, disassembly of map 8, saves 0067; hero record 0x1a4be0, the same on maps 1, 30, 33, 36]:
//! - The ring (0x401474) and the Triangle tap (0x4e3444) only write the item into the request word +0x25f8. The hand routine (0x4cd958, called
//!   every field from 0x4ce4e0) takes it: next item +0x2614 and the word "in hand" 0x1d4c40 change at once, the weapon itself (+0x1200 body,
//!   +0x1228 item, +0x1224 2 = out, 3 = being put away) follows, after its model is loaded (+0x2668 waits for it).
//! - It LOSES a request in two cases: the weapon's lock +0x1219 runs (set to 2 in every field of the first part of a shot, throw or swing) or
//!   +0x121c is 2. The next item and "in hand" are changed then, the weapon is not, and the same item asked again is thrown away as "already
//!   next" (0x4ce000). Ratchet keeps the old weapon until fire is pressed anew (0x4cdc54) or another item is picked.
//! - It waits by itself, request kept: hands not free (+0x25ed, +0x25e8), a weapon being put away.
//! - The tap refuses in the hero states 0x13 0x14 0x15 0x37 0x88. No hero runs at all at health +0x2850 = 0.
//! - Items 0x16 and 0x1e are used on the spot and never held.
use crate::arsenal::same;
use std::sync::atomic::{AtomicU32, Ordering};

const HERO: usize = 0x1a_4be0;
const BODY: usize = HERO + 0x1200;
const LOCK: usize = HERO + 0x1219;
const KEEPS: usize = HERO + 0x121c;
const STAGE: usize = HERO + 0x1224;
const HELD: usize = HERO + 0x1228;
const STATE: usize = HERO + 0x25c4;
const TAKEN: [usize; 2] = [HERO + 0x25e8, HERO + 0x25ed];
const REQUEST: usize = HERO + 0x25f8;
const NEXT: usize = HERO + 0x2614;
const LOADS: usize = HERO + 0x2668;
const HEALTH: usize = HERO + 0x2850;
/// The weapons held last, newest first (the tap goes through them); ammo per item.
const RECENT: usize = 0x14_2670;
const AMMO: usize = 0x14_27f0;

/// Fields a pick waits in a state that takes none (dead, on a ladder, a scene, a menu), and at most for the end of an attack.
const REFUSED: u32 = 50;
const ATTACK: u32 = 500;
/// The ring writes its own slot up to 8 fields after Triangle went up.
const RING: u32 = 10;

fn rd(ram: &[u8], a: usize) -> u32 {
	ram.get(a..a + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn wr(ram: &mut [u8], a: usize, v: u32) {
	if let Some(b) = ram.get_mut(a..a + 4) {
		b.copy_from_slice(&v.to_le_bytes());
	}
}

fn byte(ram: &[u8], a: usize) -> u8 {
	ram.get(a).copied().unwrap_or(0)
}

/// What is asked for since the last field: 0 nothing, `NONE` = forget the pick that waits.
static ASKED: AtomicU32 = AtomicU32::new(0);
const NONE: u32 = u32::MAX;

pub fn ask(item: u32) {
	ASKED.store(item, Ordering::Relaxed);
}

/// The game's own tap follows: it counts, not the pick before it.
pub fn forget() {
	ASKED.store(NONE, Ordering::Relaxed);
}

fn at_once(item: u32) -> bool {
	matches!(item, 0x16 | 0x1e)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Gate {
	Free,
	/// An attack: it ends by itself.
	Attack,
	Refused,
}

fn gate(ram: &[u8]) -> Gate {
	let state = rd(ram, STATE);
	if rd(ram, HEALTH) as i32 <= 0 || !crate::camera_mode::walk(ram) || TAKEN.iter().any(|&a| byte(ram, a) != 0) || matches!(state, 0x13 | 0x14 | 0x15 | 0x37 | 0x88) {
		Gate::Refused
	} else if byte(ram, LOCK) != 0 || byte(ram, KEEPS) == 2 {
		Gate::Attack
	} else {
		Gate::Free
	}
}

#[derive(Clone, Copy, Debug)]
struct Want {
	item: u32,
	/// Fields: all, those that count against `REFUSED`.
	all: u32,
	lost: u32,
	noted: bool,
}

#[derive(Default)]
pub struct Hands {
	want: Option<Want>,
	/// Fields the game shows one weapon and holds another without doing anything about it.
	split: u32,
	seen: (u32, u32),
}

impl Hands {
	/// The item a next step counts from: the pick that waits.
	pub fn waiting(&self) -> Option<u32> {
		self.want.map(|w| w.item)
	}

	/// Once a field before the game runs. `play` = Ratchet on foot; `ring` = the game's ring is up or on its way out.
	pub fn field(&mut self, ram: &mut [u8], field: u64, play: bool, frozen: bool, ring: bool) {
		self.log(ram, field);
		match ASKED.swap(0, Ordering::Relaxed) {
			0 => {}
			NONE => self.want = None,
			item => self.want = Some(Want { item, all: 0, lost: 0, noted: false }),
		}
		if !play {
			(self.want, self.split) = (None, 0);
			return;
		}
		if self.want.is_none() {
			self.mend(ram, frozen);
		}
		let Some(mut w) = self.want else { return };
		w.all += 1;
		if w.all > RING && !ring && settled(ram, w.item) {
			if log_on() {
				eprintln!("rac3: weapon pick: {:#x} held after {} fields (field {})", w.item, w.all, rac_engine::serve::rel(field));
			}
			self.want = None;
			return;
		}
		let now = gate(ram);
		if now == Gate::Refused || frozen && !ring {
			w.lost += 1;
		} else if now == Gate::Free && !settled(ram, w.item) {
			if !std::mem::replace(&mut w.noted, true) {
				recent(ram, w.item);
			}
			if at_once(w.item) {
				wr(ram, REQUEST, w.item);
				self.want = None;
				return;
			}
			w.lost += u32::from(hand_over(ram, w.item) && !frozen);
		}
		self.want = (w.lost <= REFUSED && (w.all <= ATTACK || ring)).then_some(w);
		if self.want.is_none() {
			eprintln!("rac3: weapon pick: {:#x} given up after {} fields: {now:?} {}", w.item, w.all, words(ram));
		}
	}

	/// The same loss after the game's own tap: what it shows as in hand is what Ratchet gets.
	fn mend(&mut self, ram: &[u8], frozen: bool) {
		let next = rd(ram, NEXT);
		let split = !frozen && next != 0 && next != rd(ram, HELD) && next == rd(ram, crate::weapon_keys::IN_HAND) && !at_once(next) && idle(ram) && gate(ram) == Gate::Free;
		self.split = if split { self.split + 1 } else { 0 };
		if self.split > 2 {
			self.split = 0;
			self.want = Some(Want { item: next, all: 0, lost: 0, noted: true });
		}
	}

	fn log(&mut self, ram: &[u8], field: u64) {
		let now = (rd(ram, crate::weapon_keys::IN_HAND), rd(ram, HELD));
		if log_on() && now != self.seen {
			eprintln!("rac3: weapon wheel: field {}: in hand {:#x} -> {:#x}, held {:#x} -> {:#x}", rac_engine::serve::rel(field), self.seen.0, now.0, self.seen.1, now.1);
		}
		self.seen = now;
	}
}

pub fn log_on() -> bool {
	rac_engine::devtune::f32("wheel_log", 0.0) > 0.5
}

/// A weapon is out and nothing about it is on its way.
fn idle(ram: &[u8]) -> bool {
	rd(ram, BODY) != 0 && rd(ram, STAGE) == 2 && rd(ram, LOADS) == 0 && rd(ram, REQUEST) == 0
}

fn settled(ram: &[u8], item: u32) -> bool {
	let held = rd(ram, HELD);
	// "next" is 0 after a level start.
	same(held, item) && [0, held].contains(&rd(ram, NEXT)) && idle(ram)
}

/// The request, unless the game is already at it. True = written.
fn hand_over(ram: &mut [u8], item: u32) -> bool {
	if rd(ram, NEXT) == item {
		if rd(ram, BODY) == 0 || rd(ram, STAGE) != 2 || rd(ram, LOADS) == item {
			return false;
		}
		// A lost request: "next" back to what he holds, else the game throws the new one away.
		let held = rd(ram, HELD);
		wr(ram, NEXT, if held == item { 0 } else { held });
		wr(ram, LOADS, 0);
	}
	wr(ram, REQUEST, item);
	true
}

/// The game's list of the weapons held last (0x4e3488): `item` to the front. Of the first three one without ammo leaves for a new weapon.
fn recent(ram: &mut [u8], item: u32) {
	if matches!(item, 9 | 0x16 | 0x1e | 0x23) {
		return;
	}
	let mut l: Vec<u32> = (0..8).map(|i| rd(ram, RECENT + 4 * i)).collect();
	let at = l.iter().position(|&x| x == item);
	if at == Some(0) {
		return;
	}
	if at.is_none_or(|p| p >= 3) {
		if let Some(p) = (0..3).rev().find(|&p| crate::arsenal::record(l[p]).is_some() && rd(ram, AMMO + 4 * l[p] as usize) == 0 && l[p] != 0x7f) {
			l.remove(p);
		}
	}
	l.retain(|&x| x != item);
	l.insert(0, item);
	l.resize(8, 0);
	for (i, x) in l.into_iter().enumerate() {
		wr(ram, RECENT + 4 * i, x);
	}
}

fn words(ram: &[u8]) -> String {
	format!(
		"held {:#x} next {:#x} request {:#x} loads {:#x} stage {} body {:#x} lock {} keeps {} hands {:?} state {:#x} health {}",
		rd(ram, HELD), rd(ram, NEXT), rd(ram, REQUEST), rd(ram, LOADS), rd(ram, STAGE), rd(ram, BODY), byte(ram, LOCK), byte(ram, KEEPS),
		TAKEN.map(|a| byte(ram, a)), rd(ram, STATE), rd(ram, HEALTH) as i32
	)
}

#[cfg(test)]
#[path = "pick_item_tests.rs"]
mod tests;
