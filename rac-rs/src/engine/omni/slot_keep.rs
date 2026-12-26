//! [PC] The mods' progress of a save slot (`omni/slotN.json`, written by the loader DLL) is never wiped by accident (no retail counterpart).
//! A quick save made without the mod holds nothing for it: after it the mod stands at zero, and the next save on the card wrote that zero over the
//! slot's file. From such a load on (`Doubt`) a slot that holds progress is left alone until the mods have really earned something since; then their
//! state goes into the slot like the game's own save, and what the slot held stays for good as `slotN_before_<date>.json`. A loaded save or a new
//! game ends it. The player is told each step (`told`; the pack has the words). Beside that the file before each save stays as `slotN.json.bak`,
//! and a file that cannot be read is replaced by it before the loader calls it "empty".
use super::json::{self, Json};
use crate::card_safe::{create_free, stamp};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

/// Since a quick save without the mods' data was loaded.
struct Doubt {
	/// The mods' data as it stood soon after the load, before anything was earned. None: not looked at yet.
	start: Option<Json>,
	/// Fields played until that look.
	fields: u32,
	/// The mods hold more than that now.
	earned: bool,
	/// A slot that is being saved into: it counts when the loader has written it (`saved`).
	asked: Option<i32>,
	/// The slots saved into since: they hold this game's progress.
	slots: Vec<i32>,
	/// The player heard that a slot was left alone.
	said: bool,
}
impl Doubt {
	fn new() -> Doubt {
		Doubt { start: None, fields: 0, earned: false, asked: None, slots: Vec::new(), said: false }
	}
}
static DOUBT: Mutex<Option<Doubt>> = Mutex::new(None);
/// The mods get this many fields to set themselves up after a load.
const SETTLE: u32 = 100;

/// What the player has to know.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Told {
	/// The quick save holds no progress of the mods; a save slot does.
	NoData,
	/// Saved, but the slot's older progress was left alone: nothing was earned since.
	LeftAlone,
	/// Saved with the new progress; the older one lies beside it.
	Stored,
	/// The older progress could not be copied, so the new one is NOT stored.
	NotStored,
	/// A quick save was made without the mods' data.
	Bare,
	/// A save was loaded, but its file of mod progress is locked.
	Unread,
}
static TOLD: Mutex<Option<Told>> = Mutex::new(None);

pub fn tell(t: Told) {
	*TOLD.lock().unwrap_or_else(|e| e.into_inner()) = Some(t);
}

/// The newest thing to say, once.
pub fn told() -> Option<Told> {
	TOLD.lock().unwrap_or_else(|e| e.into_inner()).take()
}

fn doubt() -> std::sync::MutexGuard<'static, Option<Doubt>> {
	DOUBT.lock().unwrap_or_else(|e| e.into_inner())
}

/// The `mods` part of a slot file or of a quick save's data.
fn mods(b: &[u8]) -> Option<Json> {
	json::parse(std::str::from_utf8(b).ok()?.trim_start_matches('\u{feff}')).ok()?.get("mods").cloned()
}

/// The word a mod gives for its own progress (`data.omni_progress`): it changes only when the player gained or spent something.
const WORD: &str = "omni_progress";

/// Did the player earn anything between `a` and `b`? A mod that gives its word is asked for nothing else: numbers it sets up by itself after a
/// load (a weapon seen for the first time) are no progress. Of the others every change counts.
fn differs(a: &Json, b: &Json) -> bool {
	let word = |m: &Json| m.get("data").and_then(|d| d.get(WORD)).cloned();
	a.entries().len() != b.entries().len()
		|| b.entries().iter().any(|(name, now)| {
			let Some(was) = a.get(name) else { return true };
			match (word(was), word(now)) {
				(Some(x), Some(y)) => x != y,
				_ => was != now,
			}
		})
}

/// Every mod in there gives its word.
fn all_words(m: &Json) -> bool {
	!m.entries().is_empty() && m.entries().iter().all(|(_, m)| m.get("data").is_some_and(|d| d.get(WORD).is_some()))
}

fn file(dir: &Path, slot: i32) -> PathBuf {
	dir.join(format!("slot{slot}.json"))
}

fn bak(dir: &Path, slot: i32) -> PathBuf {
	dir.join(format!("slot{slot}.json.bak"))
}

/// Some(true): progress of a mod is in there. None: not a file of the loader (cut, zeros).
fn holds(b: &[u8]) -> Option<bool> {
	let j = json::parse(std::str::from_utf8(b).ok()?.trim_start_matches('\u{feff}')).ok()?;
	j.get("format")?;
	Some(j.get("mods").is_some_and(|m| !m.entries().is_empty()))
}

/// Ok(None): no such file. A file that is locked for a moment is waited for.
fn look(p: &Path) -> std::io::Result<Option<Vec<u8>>> {
	let mut n = 0;
	loop {
		match std::fs::read(p) {
			Ok(b) => return Ok(Some(b)),
			Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
			Err(e) if n >= 20 => return Err(e),
			Err(_) => std::thread::sleep(Duration::from_millis(25)),
		}
		n += 1;
	}
}

fn put(p: &Path, b: &[u8]) -> std::io::Result<()> {
	let tmp = p.with_extension("keep.tmp");
	let mut f = std::fs::File::create(&tmp)?;
	f.write_all(b).and_then(|_| f.sync_all())?;
	drop(f);
	std::fs::rename(&tmp, p)
}

/// The slot's file as it is, under a name nothing writes again. The same contents are kept once.
fn keep_for_good(dir: &Path, slot: i32, b: &[u8]) -> std::io::Result<()> {
	let head = format!("slot{slot}_before_");
	let there = std::fs::read_dir(dir)?.flatten().any(|e| e.file_name().to_string_lossy().starts_with(&head) && std::fs::read(e.path()).is_ok_and(|o| o == b));
	if !there {
		let p = create_free(dir, &format!("{head}{}", stamp(SystemTime::now())), "json", b)?;
		eprintln!("omni: slot {slot}: the progress it held is kept as {}", p.display());
	}
	Ok(())
}

/// Before the mods and the loader hear "saving": false = this slot is left as it is. `now` asks the mods for their data (None: they gave none).
pub fn may_save(dir: &Path, slot: i32, now: impl FnOnce() -> Option<Vec<u8>>) -> bool {
	let disk = look(&file(dir, slot));
	let full = match &disk {
		Ok(Some(b)) => holds(b),
		Ok(None) => Some(false),
		Err(_) => None,
	};
	if let Some(d) = doubt().as_mut().filter(|d| !d.slots.contains(&slot)) {
		// An empty slot can lose nothing.
		if full != Some(false) {
			if !d.earned {
				match (now().as_deref().and_then(mods), &d.start) {
					// The mods could not say what they hold: an error is no progress, the slot keeps what it has.
					(None, _) => {
						tell(Told::NotStored);
						return false;
					}
					(Some(m), None) => d.start = Some(m),
					(Some(m), Some(s)) => d.earned = differs(s, &m),
				}
			}
			if !d.earned {
				if !std::mem::replace(&mut d.said, true) {
					tell(Told::LeftAlone);
				}
				return false;
			}
			let kept = match &disk {
				Ok(Some(b)) => keep_for_good(dir, slot, b),
				Ok(None) => Ok(()),
				Err(e) => Err(e.kind().into()),
			};
			if let Err(e) = kept {
				eprintln!("omni: slot {slot}: the progress it holds cannot be copied ({e}), the new one is NOT stored");
				tell(Told::NotStored);
				return false;
			}
		}
		d.asked = Some(slot);
	}
	if let (Ok(Some(b)), Some(true)) = (&disk, full)
		&& let Err(e) = put(&bak(dir, slot), b)
	{
		eprintln!("omni: slot {slot}: the mod data before this save could not be kept: {e}");
	}
	true
}

/// After the loader heard "saving": only a file that is there and holds the mods' data counts as stored.
pub fn saved(dir: &Path, slot: i32, ok: bool) {
	let there = look(&file(dir, slot)).ok().flatten().is_some_and(|b| holds(&b).is_some());
	let mut d = doubt();
	let asked = d.as_mut().is_some_and(|d| d.asked.take() == Some(slot));
	if !ok {
		eprintln!("omni: slot {slot}: the mod data was NOT stored");
		tell(Told::NotStored);
	} else if asked && there && let Some(d) = d.as_mut() {
		if d.earned {
			tell(Told::Stored);
		}
		d.slots.push(slot);
	}
}

/// Once a field: true = time to ask the mods what they hold (`start`), before the player can have earned anything worth a word.
pub fn wants_start(in_level: bool) -> bool {
	let mut d = doubt();
	let Some(d) = d.as_mut().filter(|d| in_level && d.start.is_none()) else { return false };
	d.fields += 1;
	d.fields % SETTLE == 0
}

/// Right after the load, before the first tick: good for mods that give their word, the others are asked when they have set themselves up.
pub fn first(data: Option<Vec<u8>>) {
	if let Some(m) = data.as_deref().and_then(mods).filter(all_words)
		&& let Some(d) = doubt().as_mut()
	{
		d.start = Some(m);
	}
}

pub fn start(data: Option<Vec<u8>>) {
	if let Some(d) = doubt().as_mut() {
		d.start = data.as_deref().and_then(mods);
	}
}

/// A save is loaded: the mods' state is that game's from now on. Before the loader reads the slot, a file it cannot use gives way to the one before
/// it. A file that stays locked would be "empty" for the loader: then the slot is guarded as after a quick save without data.
pub fn before_load(dir: &Path, slot: i32) {
	known();
	let p = file(dir, slot);
	let b = match look(&p) {
		Ok(Some(b)) => b,
		Ok(None) => return,
		Err(e) => {
			eprintln!("omni: slot {slot}: the mod data cannot be read ({e})");
			*doubt() = Some(Doubt::new());
			tell(Told::Unread);
			return;
		}
	};
	if holds(&b).is_some() {
		return;
	}
	let Some(old) = look(&bak(dir, slot)).ok().flatten().filter(|b| holds(b) == Some(true)) else { return };
	let r = std::fs::rename(&p, dir.join(format!("slot{slot}.json.broken"))).and_then(|_| put(&p, &old));
	eprintln!("omni: slot {slot}: the mod data was damaged, the data of the save before is used: {r:?}");
}

/// A new game began (or a save was loaded): the mods' state is that game's.
pub fn known() {
	*doubt() = None;
}

/// A quick save without mod data was loaded. True: there is progress in a slot that waits for a load now (the player is told).
pub fn without_data(dir: &Path) -> bool {
	let any = std::fs::read_dir(dir).into_iter().flatten().flatten().any(|e| {
		let n = e.file_name().to_string_lossy().into_owned();
		n.strip_prefix("slot").and_then(|n| n.strip_suffix(".json")).is_some_and(|n| n.parse::<u16>().is_ok_and(|n| n < 1000))
			&& look(&e.path()).ok().flatten().is_some_and(|b| holds(&b) != Some(false))
	});
	*doubt() = any.then(Doubt::new);
	if any {
		tell(Told::NoData);
	}
	any
}

/// A quick save made in that state says so (`"unsure": "earned 0 2"`: the slots saved into since), or the next F9 would take its zero for real
/// progress.
pub fn note(mut data: Vec<u8>) -> Vec<u8> {
	if let Some(d) = doubt().as_mut()
		&& let Some(at) = data.iter().position(|&b| b == b'{')
	{
		let now = mods(&data);
		if d.start.is_none() {
			d.start = now;
		} else {
			d.earned |= matches!((&d.start, &now), (Some(s), Some(n)) if differs(s, n));
		}
		let slots: String = d.slots.iter().map(|s| format!(" {s}")).collect();
		let mark = format!("\"unsure\": \"{}{slots}\",", if d.earned { "earned" } else { "start" });
		data.splice(at + 1..at + 1, mark.bytes());
	}
	data
}

/// The mod data of a quick save was given to the mods.
pub fn with_data(data: &[u8]) {
	let j = std::str::from_utf8(data).ok().and_then(|t| json::parse(t.trim_start_matches('\u{feff}')).ok());
	*doubt() = j.as_ref().and_then(|j| j.get("unsure")).map(|u| {
		let mut words = u.str().unwrap_or("start").split(' ');
		Doubt { earned: words.next() == Some("earned"), slots: words.filter_map(|w| w.parse().ok()).collect(), start: mods(data), fields: 0, asked: None, said: false }
	});
}

#[cfg(test)]
mod tests {
	use super::*;

	const FULL: &str = "{\"format\": 1, \"slot\": 1, \"mods\": {\"mastery\": {\"version\": \"1\", \"data\": {\"xp\": 900}}}}";
	const EMPTY: &str = "{\"format\": 1, \"slot\": 1, \"mods\": {}}";
	fn folder(name: &str) -> PathBuf {
		let base = std::env::temp_dir();
		let d = base.join(format!("slot_keep_{name}_{}", std::process::id()));
		let _ = std::fs::remove_dir_all(&d);
		std::fs::create_dir_all(&d).unwrap();
		d
	}

	/// DOUBT is one for the process.
	static ONE: Mutex<()> = Mutex::new(());
	const ZERO: &str = "{\"format\": 1, \"written\": \"08:00\", \"mods\": {\"mastery\": {\"version\": \"1\", \"data\": {\"xp\": 0}}}}";
	const LATER: &str = "{\"format\": 1, \"written\": \"09:00\", \"mods\": {\"mastery\": {\"version\": \"1\", \"data\": {\"xp\": 0}}}}";
	const NEW: &str = "{\"format\": 1, \"written\": \"10:00\", \"mods\": {\"mastery\": {\"version\": \"1\", \"data\": {\"xp\": 40}}}}";
	fn asked(s: &str) -> impl FnOnce() -> Option<Vec<u8>> {
		let s = s.as_bytes().to_vec();
		move || Some(s)
	}
	fn never() -> Option<Vec<u8>> {
		panic!("the mods are not asked in ordinary play")
	}
	fn read(p: PathBuf) -> String {
		std::fs::read_to_string(p).unwrap()
	}
	fn for_good(d: &Path, slot: i32) -> Vec<String> {
		let head = format!("slot{slot}_before_");
		let mut v: Vec<_> = std::fs::read_dir(d).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with(&head)).map(|e| read(e.path())).collect();
		v.sort();
		v
	}
	/// The loader's part.
	fn save(d: &Path, slot: i32, s: &str) -> bool {
		let go = may_save(d, slot, asked(s));
		if go {
			std::fs::write(file(d, slot), s).unwrap();
			saved(d, slot, true);
		}
		go
	}

	#[test]
	fn what_is_earned_after_a_quick_save_without_mod_data_is_stored() {
		let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
		let d = folder("earned");
		known();
		told();
		std::fs::write(file(&d, 1), FULL).unwrap();
		std::fs::write(file(&d, 2), EMPTY).unwrap();
		// normal play: saved, the old one kept
		assert!(may_save(&d, 1, never) && told().is_none());
		assert_eq!(read(bak(&d, 1)), FULL);
		// F9 without a block; the mods are looked at once they are set up
		assert!(without_data(&d));
		assert_eq!(told(), Some(Told::NoData));
		assert!(!wants_start(false) && (1..SETTLE).all(|_| !wants_start(true)) && wants_start(true));
		start(Some(ZERO.into()));
		assert!(!wants_start(true));
		// nothing earned: the 900 xp stay, said once
		assert!(!save(&d, 1, LATER));
		assert_eq!(told(), Some(Told::LeftAlone));
		assert!(!save(&d, 1, LATER) && told().is_none());
		// an empty slot loses nothing, and that does not open the full one
		assert!(save(&d, 2, LATER) && !save(&d, 1, LATER));
		// earned: stored, the old one kept twice
		assert!(save(&d, 1, NEW));
		assert_eq!(told(), Some(Told::Stored));
		assert_eq!(read(file(&d, 1)), NEW);
		assert_eq!(read(bak(&d, 1)), FULL);
		assert_eq!(for_good(&d, 1), [FULL]);
		// from now on ordinary saves; the dated copy is never touched
		for _ in 0..3 {
			assert!(may_save(&d, 1, never) && told().is_none());
		}
		assert_eq!(read(bak(&d, 1)), NEW);
		assert_eq!(for_good(&d, 1), [FULL]);
		// a third slot with progress of its own is kept as well
		std::fs::write(file(&d, 3), FULL).unwrap();
		assert!(save(&d, 3, NEW) && for_good(&d, 3) == [FULL]);
		known();
		let _ = std::fs::remove_dir_all(&d);
	}

	#[test]
	fn a_chain_of_quick_saves_carries_it_on() {
		let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
		let d = folder("chain");
		known();
		told();
		std::fs::write(file(&d, 1), FULL).unwrap();
		assert!(without_data(&d));
		start(Some(ZERO.into()));
		// F5 before anything was earned, F9: still nothing
		let q = note(LATER.into());
		assert_eq!(holds(&q), Some(true), "still a file of the loader");
		known();
		with_data(&q);
		assert!(!save(&d, 1, ZERO));
		// F5 with something earned, F9: the next save stores it, though nothing more came
		let q = note(NEW.into());
		known();
		with_data(&q);
		assert!(save(&d, 1, NEW));
		assert_eq!(for_good(&d, 1), [FULL]);
		// F5, F9 again: that slot is this game's, no more copies
		let q = note(NEW.into());
		known();
		with_data(&q);
		assert!(may_save(&d, 1, never) && for_good(&d, 1).len() == 1);
		with_data(ZERO.replacen('{', "{\"unsure\": true,", 1).as_bytes());
		std::fs::write(file(&d, 1), FULL).unwrap();
		assert!(!save(&d, 1, LATER));
		with_data(FULL.as_bytes());
		assert!(may_save(&d, 1, never));
		assert_eq!(note(FULL.into()), FULL.as_bytes());
		// a save so early that the mods were not looked at yet; an error of the mods is no progress
		assert!(without_data(&d));
		assert!(!save(&d, 1, ZERO) && save(&d, 1, NEW));
		std::fs::write(file(&d, 1), FULL).unwrap();
		assert!(without_data(&d));
		assert!(!may_save(&d, 1, || None) && told() == Some(Told::NotStored));
		// the loader could not write: nothing counts as stored, the next save asks again
		assert!(!save(&d, 1, ZERO) && may_save(&d, 1, asked(NEW)));
		saved(&d, 1, false);
		assert!(told() == Some(Told::NotStored) && doubt().as_ref().unwrap().slots.is_empty());
		// no slot holds anything: nothing to say
		std::fs::write(file(&d, 1), EMPTY).unwrap();
		told();
		assert!(!without_data(&d) && told().is_none() && may_save(&d, 1, never));
		let _ = std::fs::remove_dir_all(&d);
	}

	/// The old progress cannot be copied: it is not overwritten, and the player hears it at every save.
	#[cfg(windows)]
	#[test]
	fn no_copy_no_overwriting() {
		use std::os::windows::fs::OpenOptionsExt;
		let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
		let d = folder("nocopy");
		known();
		told();
		std::fs::write(file(&d, 1), FULL).unwrap();
		assert!(without_data(&d));
		start(Some(ZERO.into()));
		let lock = || std::fs::OpenOptions::new().read(true).share_mode(0).open(file(&d, 1)).unwrap();
		let hold = lock();
		for _ in 0..2 {
			told();
			assert!(!save(&d, 1, NEW));
			assert_eq!(told(), Some(Told::NotStored));
		}
		drop(hold);
		assert!(save(&d, 1, NEW) && told() == Some(Told::Stored));
		assert_eq!(for_good(&d, 1), [FULL]);
		// locked while the save is loaded: the loader starts empty, the slot is guarded; read again, all is as before
		std::fs::write(file(&d, 1), FULL).unwrap();
		let hold = lock();
		before_load(&d, 1);
		assert_eq!(told(), Some(Told::Unread));
		drop(hold);
		assert!(!save(&d, 1, ZERO));
		assert_eq!(read(file(&d, 1)), FULL);
		before_load(&d, 1);
		assert!(may_save(&d, 1, never));
		known();
		let _ = std::fs::remove_dir_all(&d);
	}

	#[test]
	fn a_damaged_slot_goes_back_to_the_save_before() {
		let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
		let d = folder("damaged");
		std::fs::write(file(&d, 3), [0u8; 300]).unwrap();
		before_load(&d, 3);
		assert_eq!(std::fs::read(file(&d, 3)).unwrap(), [0u8; 300], "nothing better is there");
		std::fs::write(bak(&d, 3), FULL).unwrap();
		before_load(&d, 3);
		assert_eq!(std::fs::read_to_string(file(&d, 3)).unwrap(), FULL);
		std::fs::write(file(&d, 3), EMPTY).unwrap();
		before_load(&d, 3);
		assert_eq!(std::fs::read_to_string(file(&d, 3)).unwrap(), EMPTY, "a good file stays");
		let _ = std::fs::remove_dir_all(&d);
	}

	/// A mod that gives its word: a weapon seen for the first time is no progress, one Shard is.
	#[test]
	fn a_mods_own_word_counts_before_its_other_numbers() {
		let m = |xp: u32, word: &str| mods(format!("{{\"format\": 1, \"mods\": {{\"m\": {{\"data\": {{\"xp\": {xp}, \"omni_progress\": \"{word}\"}}}}}}}}").as_bytes()).unwrap();
		assert!(!differs(&m(0, "0 0 0"), &m(900, "0 0 0")) && differs(&m(0, "0 0 0"), &m(0, "1.5 0 0")));
		assert!(all_words(&m(0, "0")) && !all_words(&mods(FULL.as_bytes()).unwrap()));
	}
}
