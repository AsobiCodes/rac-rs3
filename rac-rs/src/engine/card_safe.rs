//! [PC] The memory card file of the player is never lost to a second writer, a locked or a damaged file (no retail counterpart).
//! The card server (ee-oracle, mc.rs) holds the whole card in memory and writes all of it after every save. Here is what happens around that:
//! `read` waits for a file that is locked and never goes on with an older or an empty card in its place; a damaged file is put aside and the last
//! good one takes its place at once; `before` keeps what somebody else wrote since our last look as `card_other_<date>.mcd`; `keep` = a copy of
//! the card for each start in `backup`, the newest five; `at_start` = the last card this program wrote or read is compared with the one that is
//! there now: an older version of the game knows nothing of all this. Everything by path, so the tests work on folders of their own.
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Copies kept in `backup`.
const COPIES: usize = 5;
const FOLDER: &str = "backup";

/// The card file as we last read or wrote it.
static KNOWN: Mutex<Option<(PathBuf, Vec<u8>)>> = Mutex::new(None);

/// This game has written its card (what it only read is on the disk for the other one too).
static WROTE: AtomicBool = AtomicBool::new(false);
/// A copy of another game's card was made and the player has not heard of it.
static OTHER: AtomicBool = AtomicBool::new(false);
/// In `backup`: the card as this program last wrote it, or read it at its last start.
const LAST: &str = "last_card.mcd";
/// `lost(ours, now)`: a save slot of `ours` is gone or older in `now` (a game fact). A card that is only another one is none: the player may go on
/// with another version of the game in the same folder.
pub type Lost = fn(&[u8], &[u8]) -> bool;
/// In `backup`: the names of the `card_other_*` files the player was told about.
const HEARD: &str = "card_other_told.txt";

/// True, once: there is a new `card_other_*.mcd`.
pub fn other_card() -> bool {
	OTHER.swap(false, Relaxed)
}

/// At a start: copies made when the last game ended, or by it unseen, are told now. Each file once.
pub fn tell_others(path: &Path) {
	let dir = path.parent().unwrap_or(Path::new("."));
	let list = dir.join(FOLDER).join(HEARD);
	let old = std::fs::read_to_string(&list).unwrap_or_default();
	let new: Vec<String> = named(dir, "card_other_").iter().filter_map(|p| Some(p.file_name()?.to_string_lossy().into_owned())).filter(|n| !old.lines().any(|l| l == n)).collect();
	if new.is_empty() {
		return;
	}
	let _ = std::fs::create_dir_all(dir.join(FOLDER)).and_then(|_| std::fs::write(&list, old + &new.join("\n") + "\n"));
	OTHER.store(true, Relaxed);
}

fn know(path: &Path, bytes: Option<&[u8]>) {
	*KNOWN.lock().unwrap_or_else(|e| e.into_inner()) = bytes.map(|b| (path.to_path_buf(), b.to_vec()));
}

/// `20261225_041530_250`, UTC with the thousandths.
pub(crate) fn stamp(t: SystemTime) -> String {
	let ms = t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis()) as u64;
	let s = ms / 1000;
	let (days, rem) = ((s / 86_400) as i64, s % 86_400);
	// Civil date from days since 1970 (Howard Hinnant's algorithm).
	let z = days + 719_468;
	let (era, doe) = (z.div_euclid(146_097), z.rem_euclid(146_097));
	let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
	let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
	let mp = (5 * doy + 2) / 153;
	let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
	format!("{:04}{m:02}{d:02}_{:02}{:02}{:02}_{:03}", yoe + era * 400 + i64::from(m <= 2), rem / 3600, rem % 3600 / 60, rem % 60, ms % 1000)
}

/// A new file with these contents, on the disk; one that exists is never touched.
fn create(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
	let mut f = std::fs::File::create_new(path)?;
	let r = f.write_all(bytes).and_then(|_| f.sync_all());
	drop(f);
	if r.is_err() {
		let _ = std::fs::remove_file(path);
	}
	r
}

/// `<stem>.<ext>` or `<stem>_2.<ext>` ...: the first name that is free takes the contents.
pub(crate) fn create_free(dir: &Path, stem: &str, ext: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
	for n in 1..1000 {
		let p = dir.join(if n == 1 { format!("{stem}.{ext}") } else { format!("{stem}_{n}.{ext}") });
		match create(&p, bytes) {
			Ok(()) => return Ok(p),
			Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
			Err(e) => return Err(e),
		}
	}
	Err(ErrorKind::AlreadyExists.into())
}

/// There is no card but a good `.bak`: the player deleted it to start over, or it was lost. The game starts a new one (as always), and the last
/// save stays in `backup` as `old_card_<date>.mcd`, which nothing removes.
fn keep_bak(path: &Path, whole: fn(&[u8]) -> bool) {
	let Some(b) = std::fs::read(format!("{}.bak", path.display())).ok().filter(|b| whole(b)) else { return };
	let dir = path.parent().unwrap_or(Path::new(".")).join(FOLDER);
	if named(&dir, "old_card_").iter().any(|p| std::fs::read(p).is_ok_and(|o| o == b)) {
		return;
	}
	let r = std::fs::create_dir_all(&dir).and_then(|_| create_free(&dir, &format!("old_card_{}", stamp(SystemTime::now())), "mcd", &b));
	eprintln!("memory card: {} is missing, a new one is made; the save before it is kept: {r:?}", path.display());
}

/// Files of `dir` named `<head>...mcd`, by name (= by date).
fn named(dir: &Path, head: &str) -> Vec<PathBuf> {
	let mut v: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path())
		.filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(head) && n.ends_with(".mcd"))).collect();
	v.sort();
	v
}

/// None: no such file. Err: it is there and could not be read within `wait` (a scanner, a cloud copy, another program).
fn patient(path: &Path, wait: Duration) -> Result<Option<Vec<u8>>, String> {
	let t = Instant::now();
	let mut told = false;
	loop {
		match std::fs::read(path) {
			Ok(b) => return Ok(Some(b)),
			Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
			Err(e) => {
				if !std::mem::replace(&mut told, true) {
					eprintln!("memory card: {} cannot be read ({e}), waiting for it", path.display());
				}
				if t.elapsed() >= wait {
					return Err(e.to_string());
				}
				std::thread::sleep(Duration::from_millis(50));
			}
		}
	}
}

/// The card in the file; `whole` = these bytes are a complete card. Ok(None): there is none, a new player's (or nothing of it can be saved).
/// Err: the file is there and stays locked: do not go on, whatever is written later would replace it.
pub fn read(path: &Path, whole: fn(&[u8]) -> bool, wait: Duration) -> Result<Option<Vec<u8>>, String> {
	let r = match patient(path, wait)? {
		Some(b) if whole(&b) => Some(b),
		Some(b) => repair(path, &b, whole, wait)?,
		None => {
			keep_bak(path, whole);
			None
		}
	};
	know(path, r.as_deref());
	Ok(r)
}

/// The file is damaged: the save before it, else the newest whole copy of `backup`, takes its place now, not only in memory.
fn repair(path: &Path, broken: &[u8], whole: fn(&[u8]) -> bool, wait: Duration) -> Result<Option<Vec<u8>>, String> {
	eprintln!("memory card: {} is damaged ({} bytes)", path.display(), broken.len());
	let bak = PathBuf::from(format!("{}.bak", path.display()));
	let dir = path.parent().unwrap_or(Path::new("."));
	let mut good = patient(&bak, wait)?.filter(|b| whole(b)).map(|b| (bak, b));
	for p in named(&dir.join(FOLDER), "card_").into_iter().rev() {
		if good.is_some() { break; }
		good = std::fs::read(&p).ok().filter(|b| whole(b)).map(|b| (p, b));
	}
	// The good one is written beside first: on a full disk the damaged file and the `.bak` stay where they are, and the game goes on with the good
	// one in memory (its first save says what is wrong).
	let beside = PathBuf::from(format!("{}.{}.good", path.display(), std::process::id()));
	if let Some((from, bytes)) = &good
		&& let Err(e) = create(&beside, bytes)
	{
		eprintln!("memory card: {} is used, but it cannot be written in its place ({e})", from.display());
		return Ok(good.map(|g| g.1));
	}
	let name = path.file_name().map_or_else(|| "card.mcd".into(), |n| n.to_string_lossy().into_owned());
	let aside = (1..10_000).map(|n| dir.join(format!("{name}.broken-{n}"))).find(|p| !p.exists()).ok_or("no free name for the damaged card")?;
	if let Err(e) = std::fs::rename(path, &aside) {
		let _ = std::fs::remove_file(&beside);
		return Err(e.to_string());
	}
	eprintln!("memory card: the damaged file is kept as {}", aside.display());
	let Some((from, bytes)) = good else {
		eprintln!("memory card: no older save to go back to, it starts empty");
		return Ok(None);
	};
	match std::fs::rename(&beside, path) {
		Ok(()) => eprintln!("memory card: {} takes its place", from.display()),
		Err(e) => {
			// Never a folder without a card while a good one is known: the next start would begin empty.
			let back = std::fs::rename(&aside, path);
			let _ = std::fs::remove_file(&beside);
			eprintln!("memory card: {} is used, but it cannot be put in its place ({e}; the damaged file is back: {back:?})", from.display());
		}
	}
	Ok(Some(bytes))
}

/// Before the card server writes `new`: true = go on. What is in the file and did not come from us stays as `card_other_<date>.mcd`; when that cannot
/// be done the save waits (the server tries again and tells the player).
pub fn before(path: &Path, new: &[u8]) -> bool {
	let disk = match std::fs::read(path) {
		Ok(b) => b,
		Err(e) if e.kind() == ErrorKind::NotFound => return true,
		Err(e) => {
			eprintln!("memory card: cannot look at {} before writing ({e}), the save waits", path.display());
			return false;
		}
	};
	let ours = KNOWN.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|(p, b)| p == path && *b == disk);
	if ours || disk == new {
		return true;
	}
	match keep_other(path, &disk) {
		Ok(Some(p)) => {
			eprintln!("memory card: another program wrote {} since our last look; its card is kept as {}", path.display(), p.display());
			tell_others(path);
			true
		}
		Ok(None) => true,
		Err(e) => {
			eprintln!("memory card: the card another program wrote cannot be kept ({e}), the save waits");
			false
		}
	}
}

/// `card_other_<date>.mcd` with these contents; None: there is one already.
fn keep_other(path: &Path, bytes: &[u8]) -> std::io::Result<Option<PathBuf>> {
	let dir = path.parent().unwrap_or(Path::new("."));
	if named(dir, "card_other_").iter().any(|p| std::fs::read(p).is_ok_and(|b| b == bytes)) {
		return Ok(None);
	}
	create_free(dir, &format!("card_other_{}", stamp(SystemTime::now())), "mcd", bytes).map(Some)
}

fn write_last(path: &Path, bytes: &[u8]) {
	let dir = path.parent().unwrap_or(Path::new(".")).join(FOLDER);
	let new = dir.join(format!("{LAST}.new"));
	let r = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&new, bytes)).and_then(|_| std::fs::rename(&new, dir.join(LAST)));
	if let Err(e) = r {
		eprintln!("memory card: no copy of the last save in {} ({e})", dir.display());
	}
}

/// Once per start, `now` = the card that is there: a copy of it, before that one of our last card when it is another one. When a slot of ours is
/// lost in `now`, ours also stays as `card_other_<date>.mcd`, and the player is told (`tell_others`).
pub fn at_start(path: &Path, now: &[u8], whole: fn(&[u8]) -> bool, lost: Lost) {
	let last = path.parent().unwrap_or(Path::new(".")).join(FOLDER).join(LAST);
	let ours = std::fs::read(&last).ok().filter(|b| whole(b));
	if let Some(ours) = ours.as_deref().filter(|b| *b != now) {
		keep(path, ours);
		if lost(ours, now) {
			eprintln!("memory card: a save of our last card is gone or older in {}; ours is kept: {:?}", path.display(), keep_other(path, ours));
		}
	}
	keep(path, now);
	if ours.as_deref() != Some(now) {
		write_last(path, now);
	}
}

/// The game ends and has written all it has: when another game wrote over our last save since and one of our slots is lost by it, ours stays
/// beside its card. The next start tells it.
pub fn at_end(path: &Path, lost: Lost) {
	if !WROTE.load(Relaxed) {
		return;
	}
	let Some(ours) = KNOWN.lock().unwrap_or_else(|e| e.into_inner()).as_ref().filter(|(p, _)| p == path).map(|(_, b)| b.clone()) else { return };
	// A file that cannot be read is being written by somebody: ours is kept then too.
	if patient(path, Duration::from_secs(1)).is_ok_and(|d| d.is_none_or(|d| d == ours || !lost(&ours, &d))) {
		return;
	}
	eprintln!("memory card: another program wrote {} over our last save; ours is kept: {:?}", path.display(), keep_other(path, &ours));
}

/// `new` is on the disk.
pub fn after(path: &Path, new: &[u8]) {
	know(path, Some(new));
	WROTE.store(true, Relaxed);
	write_last(path, new);
}

/// A copy of the card as it is at this start, when it differs from the newest one.
pub fn keep(path: &Path, bytes: &[u8]) {
	let dir = path.parent().unwrap_or(Path::new(".")).join(FOLDER);
	let old = named(&dir, "card_");
	if old.last().is_some_and(|p| std::fs::read(p).is_ok_and(|b| b == bytes)) {
		return;
	}
	match std::fs::create_dir_all(&dir).and_then(|_| create_free(&dir, &format!("card_{}", stamp(SystemTime::now())), "mcd", bytes)) {
		Ok(p) => {
			eprintln!("memory card: copy of this start {}", p.display());
			let all = named(&dir, "card_");
			for p in &all[..all.len().saturating_sub(COPIES)] {
				let _ = std::fs::remove_file(p);
			}
		}
		Err(e) => eprintln!("memory card: no copy in {} ({e})", dir.display()),
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	/// KNOWN is one for the process.
	static ONE: Mutex<()> = Mutex::new(());
	fn whole(b: &[u8]) -> bool {
		b.starts_with(b"CARD") && b.ends_with(b"!")
	}
	fn folder(name: &str) -> PathBuf {
		let base = std::env::temp_dir();
		let d = base.join(format!("card_safe_{name}_{}", std::process::id()));
		let _ = std::fs::remove_dir_all(&d);
		std::fs::create_dir_all(&d).unwrap();
		d
	}
	const SOON: Duration = Duration::from_millis(200);

	#[test]
	fn two_writers_lose_nothing() {
		let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
		let d = folder("two");
		let f = d.join("card.mcd");
		std::fs::write(&f, b"CARD one!").unwrap();
		assert_eq!(read(&f, whole, SOON).unwrap().unwrap(), b"CARD one!");
		// our own saves: no copies
		for n in [&b"CARD two!"[..], b"CARD three!"] {
			assert!(before(&f, n));
			std::fs::write(&f, n).unwrap();
			after(&f, n);
		}
		assert!(named(&d, "card_other_").is_empty());
		// the other game saves, then ours
		std::fs::write(&f, b"CARD of the other game!").unwrap();
		assert!(before(&f, b"CARD four!"));
		std::fs::write(&f, b"CARD four!").unwrap();
		after(&f, b"CARD four!");
		let kept = named(&d, "card_other_");
		assert_eq!(kept.len(), 1);
		assert_eq!(std::fs::read(&kept[0]).unwrap(), b"CARD of the other game!");
		// the same again is kept already, a third one is not
		std::fs::write(&f, b"CARD of the other game!").unwrap();
		assert!(before(&f, b"CARD five!"));
		assert_eq!(named(&d, "card_other_").len(), 1);
		std::fs::write(&f, b"CARD of the other game, later!").unwrap();
		assert!(before(&f, b"CARD five!"));
		assert_eq!(named(&d, "card_other_").len(), 2);
		let _ = std::fs::remove_dir_all(&d);
	}

	/// The other game saves over ours and we write nothing more.
	#[test]
	fn the_last_save_is_kept_when_the_other_game_wrote_last() {
		let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
		let d = folder("end");
		let f = d.join("card.mcd");
		WROTE.store(false, Relaxed);
		std::fs::write(&f, b"CARD one!").unwrap();
		read(&f, whole, SOON).unwrap();
		// only read, never saved: nothing of ours can be lost
		std::fs::write(&f, b"CARD of the other game!").unwrap();
		at_end(&f, |_, _| true);
		assert!(named(&d, "card_other_").is_empty());
		// our save is the last one: nothing to keep
		std::fs::write(&f, b"CARD ours!").unwrap();
		after(&f, b"CARD ours!");
		at_end(&f, |_, _| true);
		assert!(named(&d, "card_other_").is_empty());
		// the other one's autosave over it
		std::fs::write(&f, b"CARD of the other game!").unwrap();
		at_end(&f, |_, _| false);
		assert!(named(&d, "card_other_").is_empty(), "no slot of ours is lost: its copy in `backup` is enough");
		at_end(&f, |_, _| true);
		at_end(&f, |_, _| true);
		let kept = named(&d, "card_other_");
		assert_eq!(kept.len(), 1);
		assert_eq!(std::fs::read(&kept[0]).unwrap(), b"CARD ours!");
		assert_eq!(std::fs::read(&f).unwrap(), b"CARD of the other game!", "the card itself stays");
		// told at the next start, once
		OTHER.store(false, Relaxed);
		tell_others(&f);
		assert!(other_card() && !other_card());
		tell_others(&f);
		assert!(!other_card());
		let _ = std::fs::remove_dir_all(&d);
	}

	/// `CARD <slot 1> <slot 2>!`, a digit = the play time.
	fn older(ours: &[u8], now: &[u8]) -> bool {
		[5, 7].iter().any(|&i| now[i] < ours[i])
	}
	/// Our game: starts, saves these cards, ends.
	fn session(f: &Path, saves: &[&[u8]]) {
		WROTE.store(false, Relaxed);
		OTHER.store(false, Relaxed);
		let b = read(f, whole, SOON).unwrap().unwrap();
		at_start(f, &b, whole, older);
		tell_others(f);
		for s in saves {
			assert!(before(f, s));
			std::fs::write(f, s).unwrap();
			after(f, s);
		}
		at_end(f, older);
	}
	fn copies(d: &Path) -> Vec<Vec<u8>> {
		named(&d.join(FOLDER), "card_").iter().map(|p| std::fs::read(p).unwrap()).collect()
	}

	/// One after the other on one folder: allowed, nothing is said, our last card is among the copies.
	#[test]
	fn another_version_that_goes_on_from_our_save_is_no_loss() {
		let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
		let d = folder("turns");
		let f = d.join("card.mcd");
		std::fs::write(&f, b"CARD 1 1!").unwrap();
		session(&f, &[b"CARD 2 1!", b"CARD 3 1!"]);
		std::thread::sleep(Duration::from_millis(3));
		std::fs::write(&f, b"CARD 4 1!").unwrap();
		session(&f, &[]);
		assert!(!other_card() && named(&d, "card_other_").is_empty());
		assert_eq!(copies(&d), [b"CARD 1 1!", b"CARD 3 1!", b"CARD 4 1!"]);
		// and once more without a save of ours between
		std::thread::sleep(Duration::from_millis(3));
		std::fs::write(&f, b"CARD 4 2!").unwrap();
		session(&f, &[]);
		assert!(!other_card() && named(&d, "card_other_").is_empty());
		let _ = std::fs::remove_dir_all(&d);
	}

	/// Both open, ours ends first, the other one then writes the card it read before our save.
	#[test]
	fn a_slot_lost_after_our_end_is_told_at_the_next_start() {
		let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
		let d = folder("stale");
		let f = d.join("card.mcd");
		std::fs::write(&f, b"CARD 1 1!").unwrap();
		session(&f, &[b"CARD 3 1!"]);
		assert!(!other_card());
		std::fs::write(&f, b"CARD 1 2!").unwrap();
		session(&f, &[]);
		assert!(other_card());
		let kept = named(&d, "card_other_");
		assert_eq!(kept.len(), 1);
		assert_eq!(std::fs::read(&kept[0]).unwrap(), b"CARD 3 1!");
		assert!(copies(&d).contains(&b"CARD 3 1!".to_vec()));
		// told once, also when the player took the file away
		std::fs::remove_file(&kept[0]).unwrap();
		session(&f, &[]);
		assert!(!other_card() && named(&d, "card_other_").is_empty());
		// a copy that was cut off says nothing
		std::fs::write(d.join(FOLDER).join(LAST), b"CARD 9").unwrap();
		session(&f, &[]);
		assert!(!other_card());
		let _ = std::fs::remove_dir_all(&d);
	}

	#[cfg(windows)]
	#[test]
	fn a_locked_card_is_waited_for_and_never_replaced() {
		use std::os::windows::fs::OpenOptionsExt;
		let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
		let d = folder("locked");
		let f = d.join("card.mcd");
		std::fs::write(&f, b"CARD good!").unwrap();
		std::fs::write(d.join("card.mcd.bak"), b"CARD older!").unwrap();
		let hold = std::fs::OpenOptions::new().read(true).share_mode(0).open(&f).unwrap();
		assert!(read(&f, whole, SOON).is_err(), "neither the .bak nor an empty card");
		assert!(!before(&f, b"CARD new!"), "no write over what we cannot see");
		let let_go = std::thread::spawn(move || {
			std::thread::sleep(Duration::from_millis(300));
			drop(hold);
		});
		assert_eq!(read(&f, whole, Duration::from_secs(10)).unwrap().unwrap(), b"CARD good!");
		let_go.join().unwrap();
		assert_eq!(std::fs::read(&f).unwrap(), b"CARD good!");
		let _ = std::fs::remove_dir_all(&d);
	}

	#[test]
	fn a_damaged_card_goes_back_to_the_last_good_one_on_the_disk() {
		let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
		let d = folder("damaged");
		let f = d.join("card.mcd");
		assert_eq!(read(&f, whole, SOON), Ok(None), "a new player");
		std::fs::write(&f, b"CARD cut o").unwrap();
		std::fs::write(d.join("card.mcd.bak"), b"CARD older!").unwrap();
		assert_eq!(read(&f, whole, SOON).unwrap().unwrap(), b"CARD older!");
		assert_eq!(std::fs::read(&f).unwrap(), b"CARD older!", "at once, for a game that ends now");
		assert_eq!(std::fs::read(d.join("card.mcd.broken-1")).unwrap(), b"CARD cut o");
		// no good .bak either: the newest whole copy of the starts
		keep(&f, b"CARD of a start!");
		std::fs::write(&f, b"").unwrap();
		std::fs::write(d.join("card.mcd.bak"), b"junk").unwrap();
		assert_eq!(read(&f, whole, SOON).unwrap().unwrap(), b"CARD of a start!");
		let _ = std::fs::remove_dir_all(&d);
	}

	#[test]
	fn a_missing_card_leaves_the_bak_and_a_copy_of_it() {
		let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
		let d = folder("missing");
		let f = d.join("card.mcd");
		std::fs::write(d.join("card.mcd.bak"), b"CARD of last week!").unwrap();
		for _ in 0..3 {
			assert_eq!(read(&f, whole, SOON), Ok(None), "deleted on purpose: a new game");
		}
		// Later starts: the five copies change, this one stays.
		for n in 0..8 {
			keep(&f, format!("CARD {n}!").as_bytes());
		}
		let old = named(&d.join(FOLDER), "old_card_");
		assert_eq!(old.len(), 1);
		assert_eq!(std::fs::read(&old[0]).unwrap(), b"CARD of last week!");
		assert_eq!(std::fs::read(d.join("card.mcd.bak")).unwrap(), b"CARD of last week!");
		let _ = std::fs::remove_dir_all(&d);
	}

	/// No room for the good one (here: its name is taken by a folder): nothing on the disk changes, the game has the good card.
	#[test]
	fn a_full_disk_while_a_damaged_card_is_repaired() {
		let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
		let d = folder("full");
		let f = d.join("card.mcd");
		std::fs::write(&f, b"CARD cut o").unwrap();
		std::fs::write(d.join("card.mcd.bak"), b"CARD older!").unwrap();
		let block = PathBuf::from(format!("{}.{}.good", f.display(), std::process::id()));
		std::fs::create_dir(&block).unwrap();
		assert_eq!(read(&f, whole, SOON).unwrap().unwrap(), b"CARD older!");
		assert_eq!(std::fs::read(&f).unwrap(), b"CARD cut o", "never a folder without a card");
		assert_eq!(std::fs::read(d.join("card.mcd.bak")).unwrap(), b"CARD older!");
		std::fs::remove_dir(&block).unwrap();
		assert_eq!(read(&f, whole, SOON).unwrap().unwrap(), b"CARD older!");
		assert_eq!(std::fs::read(&f).unwrap(), b"CARD older!", "there is room again");
		let _ = std::fs::remove_dir_all(&d);
	}

	#[test]
	fn five_copies_of_the_starts() {
		let d = folder("copies");
		let f = d.join("card.mcd");
		for n in 0..8 {
			keep(&f, format!("CARD {n}!").as_bytes());
			std::thread::sleep(Duration::from_millis(3));
			keep(&f, format!("CARD {n}!").as_bytes());
		}
		let mut all: Vec<_> = named(&d.join(FOLDER), "card_").iter().map(|p| std::fs::read(p).unwrap()).collect();
		all.sort();
		assert_eq!(all, (3..8).map(|n| format!("CARD {n}!").into_bytes()).collect::<Vec<_>>());
		assert_eq!(stamp(UNIX_EPOCH + Duration::from_secs(1_782_218_096)), "20260623_123456_000");
		let _ = std::fs::remove_dir_all(&d);
	}
}
