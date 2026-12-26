//! A mod's own numbers for the items on the game's HUD: per item a short label (its level) and how full its bar is. The HUD of the pack asks
//! `get(item)` for the item it shows and uses these in place of the game's; without an entry the game's own stand. Sent like a page
//! (ui/modpage.rs): one text command of the ordinary draw list that starts with `MARK`, so the loader and its interface stay as they are. A mod
//! may send it only when the pack's binding says that the HUD reads it (R&C3: `rac3.pc.hud_items`), else an older game would write it out.
//!
//! One line per item: `ITEM SHARE LABEL`: the pack's number of the item (decimal), 0..1, at most `LABEL` characters without a blank.
//! A pack whose binding says 2 also reads five more numbers behind the label for its weapon page: `VERSION FACTOR HAVE SPAN MAX` (`Own`).
//! One that says 3 reads five more behind those: `MORE HIT EPOCH RISES FROM`: the rounds that wait outside of the game's magazine, the finished
//! damage of a hit, and which rise of the version was a real one (`Rise`, read by `rises.rs`).
//! The list counts for the tick it came with: it is empty as soon as the mod sends none (switched off, stopped, unloaded). Asleep without a mod:
//! `take` runs only inside a mod's `draw_submit`, `get` is one atomic load before the first list.

use super::cabi::OmniDrawCmd;
use super::draw_quads::KIND_TEXT;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

pub const MARK: &str = "\u{1}hud1\n";
/// Characters of a label.
pub const LABEL: usize = 6;
const MAX_ITEMS: usize = 64;
/// The game's field after a tick still draws with that tick's list.
const FRESH: u64 = 2;

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
	pub item: u32,
	/// How full the bar is, 0..=1.
	pub share: f32,
	pub label: String,
	pub own: Option<Own>,
}

/// What a weapon page shows of a mod's own weapon.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Own {
	/// The version the weapon really has, from 1.
	pub version: u8,
	/// The damage of a hit as a share of the game's own for that version.
	pub factor: f32,
	/// Experience in this level and what the level needs; 0 = the last level.
	pub have: u32,
	pub span: u32,
	/// The full magazine.
	pub max: u32,
	/// Rounds that wait outside of the game's magazine: the weapon has the game's number and these.
	pub more: u32,
	/// The finished damage of a hit, in the game's own measure. None (a line of five numbers): the game's own times `factor`.
	pub hit: Option<f32>,
	pub rise: Option<Rise>,
}

/// The real rises of a version. Nothing else is a level-up: neither a pause, in which a mod gives the game its own versions back, nor a load.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rise {
	/// New with every load: what stands then is the start.
	pub epoch: u32,
	/// How many there were since then.
	pub rises: u32,
	/// The version before the last one.
	pub from: u8,
}

fn own(w: &[&str]) -> Option<Own> {
	let (&[version, factor, have, span, max], rest) = w.split_first_chunk::<5>()?;
	let versions = 1..=8;
	let (more, hit, rise) = match rest {
		[] => (0, None, None),
		&[more, hit, epoch, rises, from] => {
			let hit: f32 = hit.parse().ok().filter(|h: &f32| h.is_finite() && (0.0..1e7).contains(h))?;
			let from: u8 = from.parse().ok().filter(|v| versions.contains(v))?;
			(more.parse().ok()?, Some(hit), Some(Rise { epoch: epoch.parse().ok()?, rises: rises.parse().ok()?, from }))
		}
		_ => return None,
	};
	let (version, factor) = (version.parse().ok()?, factor.parse::<f32>().ok()?);
	let o = Own { version, factor, have: have.parse().ok()?, span: span.parse().ok()?, max: max.parse().ok()?, more, hit, rise };
	(versions.contains(&o.version) && o.factor.is_finite() && (0.0..1e5).contains(&o.factor)).then_some(o)
}

struct Now {
	tick: u64,
	text: Vec<u8>,
	items: Vec<Item>,
}

/// The list of the last tick and whether there ever was one.
pub struct Slot {
	ever: AtomicBool,
	now: Mutex<Option<Now>>,
}

fn line(l: &str) -> Option<Item> {
	let mut w = l.split(' ');
	let (item, share, label) = (w.next()?.parse().ok()?, w.next()?.parse::<f32>().ok()?, w.next()?);
	let rest: Vec<&str> = w.collect();
	let own = own(&rest);
	let fine = share.is_finite() && (1..=LABEL).contains(&label.len()) && label.bytes().all(|b| b.is_ascii_graphic()) && (rest.is_empty() || own.is_some());
	fine.then(|| Item { item, share: share.clamp(0.0, 1.0), label: label.into(), own })
}

impl Slot {
	pub const fn new() -> Slot {
		Slot { ever: AtomicBool::new(false), now: Mutex::new(None) }
	}

	fn lock(&self) -> std::sync::MutexGuard<'_, Option<Now>> {
		self.now.lock().unwrap_or_else(|e| e.into_inner())
	}

	/// Takes the list out of a mod's draw commands. `None` = there is none (the last one is over), the commands go on as they are.
	pub fn take(&self, cmds: &[OmniDrawCmd], pool: &[u8], tick: u64) -> Option<Vec<OmniDrawCmd>> {
		let text = |c: &OmniDrawCmd| {
			let a = c.text_off as usize;
			(c.kind == KIND_TEXT).then_some(())?;
			pool.get(a..a.checked_add(c.text_len as usize)?)?.strip_prefix(MARK.as_bytes())
		};
		let Some(list) = cmds.iter().rev().find_map(text) else {
			if self.ever.load(Ordering::Relaxed) {
				*self.lock() = None;
			}
			return None;
		};
		let mut now = self.lock();
		match now.as_mut().filter(|n| n.text == list) {
			Some(n) => n.tick = tick,
			None => {
				let items = std::str::from_utf8(list).unwrap_or("").lines().filter_map(line).take(MAX_ITEMS).collect();
				*now = Some(Now { tick, text: list.to_vec(), items });
				self.ever.store(true, Ordering::Release);
			}
		}
		Some(cmds.iter().filter(|c| text(c).is_none()).copied().collect())
	}

	/// What a mod says of `item` in the field after `tick`.
	pub fn get(&self, item: u32, tick: u64) -> Option<Item> {
		if !self.ever.load(Ordering::Acquire) {
			return None;
		}
		let now = self.lock();
		let n = now.as_ref().filter(|n| tick.saturating_sub(n.tick) <= FRESH)?;
		n.items.iter().find(|i| i.item == item).cloned()
	}
}

static SLOT: Slot = Slot::new();

pub fn take(cmds: &[OmniDrawCmd], pool: &[u8]) -> Option<Vec<OmniDrawCmd>> {
	SLOT.take(cmds, pool, super::tick_no())
}

pub fn get(item: u32) -> Option<Item> {
	SLOT.get(item, super::tick_no())
}

#[cfg(test)]
mod tests {
	use super::*;

	fn list(texts: &[&str]) -> (Vec<OmniDrawCmd>, Vec<u8>) {
		let mut pool = Vec::new();
		let cmds = texts
			.iter()
			.map(|t| {
				let c = OmniDrawCmd { kind: KIND_TEXT, text_off: pool.len() as u32, text_len: t.len() as u32, ..Default::default() };
				pool.extend_from_slice(t.as_bytes());
				c
			})
			.collect();
		(cmds, pool)
	}

	#[test]
	fn the_list_is_taken_out_and_read_by_item() {
		let s = Slot::new();
		assert!(s.get(39, 1).is_none());
		let (c, p) = list(&["seen", "\u{1}hud1\n39 0.2500 20\n127 1.0000 99"]);
		let rest = s.take(&c, &p, 7).expect("a list");
		assert_eq!(rest.len(), 1, "the ordinary text goes on");
		assert_eq!(s.get(39, 8), Some(Item { item: 39, share: 0.25, label: "20".into(), own: None }));
		assert_eq!(s.get(127, 8).map(|i| (i.share, i.label)), Some((1.0, "99".into())));
		assert!(s.get(47, 8).is_none(), "an item without a line keeps the game's numbers");
	}

	#[test]
	fn the_weapon_page_gets_the_mods_own_numbers() {
		let s = Slot::new();
		let (c, p) = list(&["\u{1}hud1\n47 0.5 24 5 1.2500 1200 3000 325\n39 0.5 3 9 1 0 0 1"]);
		s.take(&c, &p, 1);
		assert_eq!(s.get(47, 1).unwrap().own, Some(Own { version: 5, factor: 1.25, have: 1200, span: 3000, max: 325, more: 0, hit: None, rise: None }));
		assert!(s.get(39, 1).is_none(), "there is no ninth version");
	}

	#[test]
	fn the_long_line_says_the_rounds_the_hit_and_the_rises() {
		let s = Slot::new();
		let (c, p) = list(&["\u{1}hud1\n47 0.5 16 4 1.1200 1200 3000 325 25 3.9200 7 2 3\n39 0.5 3 1 1 0 0 1 0 1 1 0 0\n55 0.5 3 1 1 0 0 1 0 1 1"]);
		s.take(&c, &p, 1);
		let own = s.get(47, 1).unwrap().own.unwrap();
		assert_eq!((own.version, own.max, own.more, own.hit), (4, 325, 25, Some(3.92)));
		assert_eq!(own.rise, Some(Rise { epoch: 7, rises: 2, from: 3 }));
		assert!(s.get(39, 1).is_none(), "there is no version 0");
		assert!(s.get(55, 1).is_none(), "neither the short nor the long line");
	}

	#[test]
	fn it_is_over_when_the_mod_sends_none_or_no_tick_comes() {
		let s = Slot::new();
		let (c, p) = list(&["\u{1}hud1\n39 0.5 50"]);
		s.take(&c, &p, 7);
		assert!(s.get(39, 9).is_some() && s.get(39, 10).is_none());
		s.take(&c, &p, 10);
		assert!(s.get(39, 10).is_some(), "the same list keeps it alive");
		let (c, p) = list(&["other"]);
		assert!(s.take(&c, &p, 11).is_none());
		assert!(s.get(39, 11).is_none());
		let (c, p) = list(&["\u{1}hud1\n39 0.5 50"]);
		s.take(&c, &p, 12);
		assert!(s.take(&[], &[], 12).is_none());
		assert!(s.get(39, 12).is_none());
	}

	#[test]
	fn bad_lines_are_left_out_and_shares_stay_in_the_bar() {
		let s = Slot::new();
		let (c, p) = list(&["\u{1}hud1\nx 0.5 1\n1 NaN 1\n2 0.5\n3 0.5 1234567\n4 0.5 1 2\n5 1.7 5\n6 -1 6\n7 0.5 \u{e9}"]);
		s.take(&c, &p, 1);
		for i in [1, 2, 3, 4, 7] {
			assert!(s.get(i, 1).is_none(), "{i}");
		}
		assert_eq!((s.get(5, 1).unwrap().share, s.get(6, 1).unwrap().share), (1.0, 0.0));
	}
}
