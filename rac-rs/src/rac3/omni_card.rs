//! PAL card watcher. Never infer a load from a slot thumbnail read.
use rac_engine::omni::Event;
use std::sync::Mutex;

pub(crate) const DIR: &str = "BESCES-52456RATCHET";
/// Modified time, length and a sum of the contents: the card clock counts whole seconds, so the time alone can miss a second save.
type Stamp = Option<([u8; 8], usize, u64)>;

#[derive(Default)]
struct Watch {
	tick: u64,
	open: Option<(i32, bool, bool)>,
	stamps: [Stamp; 4],
	/// The card was looked at before: only then is a difference a save.
	seen: bool,
	/// `Mc::gen` of the last look; an equal number is an equal card.
	version: Option<u64>,
	/// The tick of the last change of each save file.
	wrote: [Option<u64>; 4],
	/// The title is up, now and at that change.
	front: bool,
	wrote_front: [bool; 4],
}

/// After a save from the pause menu the game reads the file back whole. That is no load: told as one, the mods threw their progress away
/// Fields between the last change of the file and the end of such a read. A save made in a level and read whole on the title is a load
/// at any time: quit to the title and Continue can be faster than that.
const READ_BACK: u64 = 200;

fn sum(data: &[u8]) -> u64 {
	let (words, rest) = data.as_chunks::<8>();
	let step = |h: u64, w: u64| (h ^ w).wrapping_mul(0x0100_0000_01b3).rotate_left(23);
	let h = words.iter().fold(0xcbf2_9ce4_8422_2325, |h, w| step(h, u64::from_le_bytes(*w)));
	rest.iter().fold(h, |h, &b| step(h, b.into()))
}

pub(crate) fn slot(name: &str) -> Option<usize> {
	match name {
		"save0.bin" => Some(0),
		"save1.bin" => Some(1),
		"save2.bin" => Some(2),
		"save3.bin" => Some(3),
		_ => None,
	}
}

impl Watch {
	fn sample(&mut self, c: &ee_oracle::cpu::Cpu, tick: u64) -> Vec<Event> {
		if tick <= self.tick {
			*self = Self::default()
		}
		self.tick = tick;
		self.front = rac_engine::omni::events::FRONT.load(std::sync::atomic::Ordering::Relaxed);
		let Some(card) = c.mc.cards[0].as_ref() else { return vec![] };
		if self.version.replace(c.mc.r#gen) == Some(c.mc.r#gen) {
			return vec![];
		}
		let mut stamps = [None; 4];
		for file in card.root.kids.iter().filter(|e| e.name == DIR).flat_map(|dir| &dir.kids) {
			if let Some(i) = slot(&file.name) {
				stamps[i] = Some((file.modified, file.data.len(), sum(&file.data)))
			}
		}
		let current = c.mc.fds.iter().flatten().find_map(|f| {
			if f.port != 0 || f.path.len() != 2 || f.path[0] != DIR {
				return None;
			}
			Some((slot(&f.path[1])?, f.pos as usize))
		});
		self.step(stamps, current)
	}

	/// `stamps`: the save files now; `current`: the one that is open, and how far it was read or written.
	/// The game mostly opens, writes and closes a save inside ONE field, so a changed file is a save even if it was never seen open.
	fn step(&mut self, stamps: [Stamp; 4], current: Option<(usize, usize)>) -> Vec<Event> {
		let mut events = vec![];
		let old = std::mem::replace(&mut self.stamps, stamps);
		let first = !std::mem::replace(&mut self.seen, true);
		let changed = |i: usize| !first && stamps[i].is_some() && old[i] != stamps[i];
		for i in (0..4).filter(|&i| changed(i)) {
			self.wrote[i] = Some(self.tick);
			self.wrote_front[i] = self.front;
		}
		let read_back = |i: usize| self.wrote[i].is_some_and(|t| self.tick.saturating_sub(t) <= READ_BACK) && (self.wrote_front[i] || !self.front);
		let mut told = None;
		if self.open.is_some_and(|(s, _, _)| current.is_none_or(|(i, _)| i != s as usize)) {
			match self.open.take() {
				Some((s, false, true)) if !read_back(s as usize) => events.push(Event::SaveLoaded(s)),
				Some((s, true, _)) => told = Some(s as usize),
				_ => {}
			}
		}
		if let Some((i, pos)) = current {
			let (_, writing, full) = self.open.get_or_insert((i as i32, false, false));
			let n = stamps[i].map_or(0, |(_, n, _)| n);
			if !*writing && (n == 0 || changed(i)) {
				*writing = true;
				events.push(Event::Saving(i as i32));
			}
			*full |= n >= 131072 && pos == n;
			told = told.or(Some(i));
		}
		events.extend((0..4).filter(|&i| changed(i) && told != Some(i)).map(|i| Event::Saving(i as i32)));
		events
	}
}

pub fn events(c: &ee_oracle::cpu::Cpu, tick: u64) -> Vec<Event> {
	static WATCH: std::sync::OnceLock<Mutex<Watch>> = std::sync::OnceLock::new();
	WATCH.get_or_init(Default::default).lock().unwrap().sample(c, tick)
}
#[test]
fn pal_slots_only() {
	assert_eq!(slot("save3.bin"), Some(3));
	for n in ["net.bin", "save4.bin", "icon.sys", "save0.bin.bak"] {
		assert_eq!(slot(n), None)
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	const N: usize = 140_000;
	fn card(times: [u8; 4]) -> [Stamp; 4] {
		times.map(|t| (t > 0).then_some(([t; 8], N, t.into())))
	}
	fn watch(times: [u8; 4]) -> Watch {
		let mut w = Watch::default();
		assert_eq!(w.step(card(times), None), [], "the first look at a card is no save");
		w
	}

	#[test]
	fn a_save_inside_one_field_is_told_once() {
		let mut w = watch([1, 2, 0, 0]);
		assert_eq!(w.step(card([3, 2, 0, 0]), None), [Event::Saving(0)]);
		assert_eq!(w.step(card([3, 2, 0, 0]), None), []);
		assert_eq!(w.step(card([3, 2, 0, 4]), None), [Event::Saving(3)], "a new file");
	}

	#[test]
	fn a_save_over_several_fields_is_told_once() {
		let mut w = watch([1, 0, 0, 0]);
		assert_eq!(w.step(card([1, 0, 0, 0]), Some((0, 0))), []);
		assert_eq!(w.step(card([2, 0, 0, 0]), Some((0, 9))), [Event::Saving(0)]);
		assert_eq!(w.step(card([3, 0, 0, 0]), Some((0, N))), []);
		assert_eq!(w.step(card([3, 0, 0, 0]), None), []);
	}

	#[test]
	fn a_new_file_read_back_is_no_load() {
		let mut w = watch([0; 4]);
		assert_eq!(w.step(card([5, 0, 0, 0]), Some((0, N))), [Event::Saving(0)]);
		assert_eq!(w.step(card([5, 0, 0, 0]), None), []);
	}

	/// The game's own check after a manual save, then a load of the same slot some seconds later.
	#[test]
	fn a_save_read_back_is_no_load_but_a_later_load_is() {
		let mut w = watch([1, 1, 0, 0]);
		w.tick = 1000;
		assert_eq!(w.step(card([2, 1, 0, 0]), None), [Event::Saving(0)]);
		let mut read = |w: &mut Watch, from: u64, slot: usize| {
			w.tick = from;
			assert_eq!(w.step(card([2, 1, 0, 0]), Some((slot, 64))), []);
			assert_eq!(w.step(card([2, 1, 0, 0]), Some((slot, N))), []);
			w.tick = from + 3;
			w.step(card([2, 1, 0, 0]), None)
		};
		assert_eq!(read(&mut w, 1040, 0), [], "read back after the save");
		assert_eq!(read(&mut w, 1060, 1), [Event::SaveLoaded(1)], "another slot is a load at any time");
		assert_eq!(read(&mut w, 1190, 0), [], "still the same save");
		assert_eq!(read(&mut w, 1201, 0), [Event::SaveLoaded(0)], "a real load");
	}

	/// Save, quit to the title, Continue, all inside the time of a read back.
	#[test]
	fn a_load_on_the_title_is_always_told() {
		let read = |w: &mut Watch, times: [u8; 4]| {
			assert_eq!(w.step(card(times), Some((0, 64))), []);
			assert_eq!(w.step(card(times), Some((0, N))), []);
			w.step(card(times), None)
		};
		let mut w = watch([1, 0, 0, 0]);
		w.tick = 1000;
		assert_eq!(w.step(card([2, 0, 0, 0]), None), [Event::Saving(0)]);
		w.tick = 1040;
		assert_eq!(read(&mut w, [2, 0, 0, 0]), [], "still in the level: the game's own check");
		w.tick = 1100;
		w.front = true;
		assert_eq!(read(&mut w, [2, 0, 0, 0]), [Event::SaveLoaded(0)]);
		// The title itself writes the first save of a new game and checks it: no load, or the new game would get the old progress.
		assert_eq!(w.step(card([3, 0, 0, 0]), None), [Event::Saving(0)]);
		w.tick = 1130;
		assert_eq!(read(&mut w, [3, 0, 0, 0]), []);
	}

	#[test]
	fn a_whole_read_is_a_load() {
		let mut w = watch([1, 0, 0, 0]);
		assert_eq!(w.step(card([1, 0, 0, 0]), Some((0, 64))), []);
		assert_eq!(w.step(card([1, 0, 0, 0]), Some((0, N))), []);
		assert_eq!(w.step(card([1, 0, 0, 0]), None), [Event::SaveLoaded(0)]);
		assert_eq!(w.step(card([1, 0, 0, 0]), Some((0, 64))), [], "a look at the header");
		assert_eq!(w.step(card([1, 0, 0, 0]), None), []);
	}
}
