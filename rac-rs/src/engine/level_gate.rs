//! [PC] Playing while the rest is still being downloaded and made. The folder `RAC_READY_DIR` (an installed game: `<data>/ready`) holds an empty
//! file `NN` for every map whose files are complete; the launcher writes it last and takes the folder away when the whole game is there. The pack
//! stops the game before the code of a map without its marker runs (`need`, `hold`); the window shows `viewer/wait_card.rs` meanwhile. No folder:
//! nothing ever waits. File forms: `our notes` section 6.
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

/// An older progress file means that the launcher is gone.
const STALE: Duration = Duration::from_secs(30);
const POLL: Duration = Duration::from_millis(250);
/// A wait shorter than this shows no page.
const QUIET: Duration = Duration::from_millis(400);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
	Nothing,
	/// The map's files came after the program had read its lists: read them again.
	Refresh,
	/// The marker is missing.
	Wait,
}

/// The launcher's `progress.txt`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Progress {
	pub paused: bool,
	pub percent: u32,
	pub line: String,
}

impl Progress {
	/// Nobody writes: the launcher is not running.
	fn none() -> Progress {
		Progress { paused: true, percent: 0, line: String::new() }
	}
}

struct Gate {
	dir: PathBuf,
	/// The folder was there at the start, and these markers with it.
	armed: bool,
	known: HashSet<u32>,
}

fn marker(dir: &Path, map: u32) -> PathBuf {
	dir.join(format!("{map:02}"))
}

impl Gate {
	fn new(dir: PathBuf) -> Gate {
		let armed = dir.is_dir();
		let known = std::fs::read_dir(&dir).into_iter().flatten().flatten().filter_map(|e| e.file_name().to_str()?.parse().ok()).collect();
		Gate { dir, armed, known }
	}

	/// The folder is looked at last: it goes away only when every map is complete.
	fn ready(&self, map: u32) -> bool {
		marker(&self.dir, map).exists() || !self.dir.is_dir()
	}

	fn need(&self, map: u32) -> Need {
		if !self.ready(map) {
			Need::Wait
		} else if self.armed && !self.known.contains(&map) {
			Need::Refresh
		} else {
			Need::Nothing
		}
	}
}

fn write_wanted(dir: &Path, map: u32) -> bool {
	let tmp = dir.join("wanted.tmp");
	std::fs::write(&tmp, format!("{map:02}")).and_then(|()| std::fs::rename(&tmp, dir.join("wanted.txt"))).is_ok()
}

fn parse(text: &str, age: Duration) -> Progress {
	let mut l = text.trim_start_matches('\u{feff}').lines().map(str::trim);
	let running = l.next() == Some("running");
	let percent = l.next().and_then(|v| v.trim_end_matches('%').trim().parse::<u32>().ok()).unwrap_or(0).min(100);
	let line = l.next().unwrap_or("").chars().filter(|c| !c.is_control()).take(160).collect();
	Progress { paused: !running || age > STALE, percent, line }
}

/// None: the file cannot be read now (it is just being replaced, or nobody has written it yet).
fn read_progress(dir: &Path) -> Option<Progress> {
	let p = dir.join("progress.txt");
	// A clock that was set back gives no age: then the file counts as new.
	let age = SystemTime::now().duration_since(std::fs::metadata(&p).ok()?.modified().ok()?).unwrap_or_default();
	Some(parse(&String::from_utf8_lossy(&std::fs::read(&p).ok()?), age))
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
	m.lock().unwrap_or_else(|e| e.into_inner())
}

static GATE: Mutex<Option<Gate>> = Mutex::new(None);

/// At the start, before any list of files is read.
pub fn start() {
	let Some(dir) = std::env::var_os("RAC_READY_DIR").map(PathBuf::from) else { return };
	let g = Gate::new(dir);
	if g.armed {
		eprintln!("gate: {} maps are complete, the others wait for their files ({})", g.known.len(), g.dir.display());
	}
	*lock(&GATE) = Some(g);
}

pub fn need(map: u32) -> Need {
	lock(&GATE).as_ref().map_or(Need::Nothing, |g| g.need(map))
}

fn dir() -> Option<PathBuf> {
	lock(&GATE).as_ref().map(|g| g.dir.clone())
}

/// Tells the launcher which map to take next. False: not written, try again.
pub fn want(map: u32) -> bool {
	dir().is_none_or(|d| write_wanted(&d, map))
}

/// The launcher's state now (for a question before the game goes to a map).
pub fn progress() -> Progress {
	dir().and_then(|d| read_progress(&d)).unwrap_or_else(Progress::none)
}

/// What the page shows.
#[derive(Clone, Debug)]
pub struct Held {
	pub map: u32,
	since: Instant,
	/// The files are there and are being read.
	pub reading: bool,
	pub progress: Progress,
}

static HELD: Mutex<Option<Held>> = Mutex::new(None);
static LEAVE: AtomicBool = AtomicBool::new(false);
static PAINTED: AtomicU64 = AtomicU64::new(0);

/// The page to draw now.
pub fn held() -> Option<Held> {
	lock(&HELD).clone().filter(|h| h.reading || h.since.elapsed() >= QUIET)
}

/// Whether the game is held (also before the page is up).
pub fn shown() -> bool {
	lock(&HELD).is_some()
}

/// The window drew the page.
pub fn painted() {
	PAINTED.fetch_add(1, Ordering::Release);
}

/// The player wants to go back to the title.
pub fn leave() {
	LEAVE.store(true, Ordering::Relaxed);
}

/// Takes the page away however `hold` ends.
struct Down;
impl Drop for Down {
	fn drop(&mut self) {
		*lock(&HELD) = None;
	}
}

/// Holds the calling thread until the map's files are there, then reads them (`open`). The game must not run meanwhile, and the caller must not
/// be the window's thread. False: the player quits (`quit`) or goes back to the title (`title` did what that needs; its false = it could not).
pub fn hold(map: u32, quit: impl Fn() -> bool, title: impl Fn() -> bool, open: impl FnOnce()) -> bool {
	let Some(dir) = dir() else { return true };
	let t0 = Instant::now();
	LEAVE.store(false, Ordering::Relaxed);
	*lock(&HELD) = Some(Held { map, since: t0, reading: false, progress: read_progress(&dir).unwrap_or_else(Progress::none) });
	let _down = Down;
	if !await_marker(map, &dir, &quit, &title) {
		return false;
	}
	if let Some(h) = lock(&HELD).as_mut() {
		h.reading = true;
	}
	if !await_page(&quit) {
		return false;
	}
	let t1 = Instant::now();
	open();
	if let Some(g) = lock(&GATE).as_mut() {
		g.known.insert(map);
	}
	eprintln!("gate: map {map:02} opened after {:.1} s of waiting, its files read in {} ms", (t1 - t0).as_secs_f32(), t1.elapsed().as_millis());
	true
}

fn await_marker(map: u32, dir: &Path, quit: &impl Fn() -> bool, title: &impl Fn() -> bool) -> bool {
	let (mut asked, mut told, mut seen) = (false, false, Instant::now());
	while lock(&GATE).as_ref().is_some_and(|g| !g.ready(map)) {
		if !told {
			told = true;
			eprintln!("gate: map {map:02} is not complete yet, the game waits");
		}
		asked = asked || write_wanted(dir, map);
		let now = read_progress(dir);
		if let Some(h) = lock(&HELD).as_mut() {
			match now {
				Some(p) => (h.progress, seen) = (p, Instant::now()),
				None if seen.elapsed() > STALE => h.progress.paused = true,
				None => (),
			}
		}
		let next = Instant::now() + POLL;
		while Instant::now() < next {
			if quit() || (LEAVE.swap(false, Ordering::Relaxed) && title()) {
				return false;
			}
			std::thread::sleep(Duration::from_millis(20));
		}
	}
	true
}

/// The window must have finished every picture of the old map before the lists are read again: two pages drawn since now. A minimized window draws
/// nothing, so it is not waited for without end. False: quit.
fn await_page(quit: &impl Fn() -> bool) -> bool {
	let (n, t) = (PAINTED.load(Ordering::Acquire), Instant::now());
	while PAINTED.load(Ordering::Acquire) < n + 2 && t.elapsed() < Duration::from_secs(3) {
		if quit() {
			return false;
		}
		std::thread::sleep(Duration::from_millis(5));
	}
	true
}

#[cfg(test)]
mod tests {
	use super::*;

	fn folder(name: &str) -> PathBuf {
		let d = std::env::temp_dir().join(format!("rac_gate_{name}_{}", std::process::id()));
		let _ = std::fs::remove_dir_all(&d);
		d
	}

	#[test]
	fn a_map_waits_only_while_the_folder_is_there_without_its_marker() {
		let d = folder("need");
		assert_eq!(Gate::new(d.clone()).need(2), Need::Nothing, "no folder");
		std::fs::create_dir_all(&d).unwrap();
		std::fs::write(d.join("01"), "").unwrap();
		let g = Gate::new(d.clone());
		assert_eq!((g.need(1), g.need(2)), (Need::Nothing, Need::Wait));
		std::fs::write(d.join("02"), "").unwrap();
		assert_eq!(g.need(2), Need::Refresh, "its files came later");
		std::fs::remove_dir_all(&d).unwrap();
		assert_eq!((g.need(1), g.need(3)), (Need::Nothing, Need::Refresh), "everything is there now");
	}

	#[test]
	fn the_wanted_map_replaces_an_older_one() {
		let d = folder("want");
		std::fs::create_dir_all(&d).unwrap();
		assert!(write_wanted(&d, 12) && write_wanted(&d, 5));
		assert_eq!(std::fs::read_to_string(d.join("wanted.txt")).unwrap(), "05");
		assert!(!d.join("wanted.tmp").exists());
		std::fs::remove_dir_all(&d).unwrap();
	}

	#[test]
	fn reads_the_progress_file() {
		let new = Duration::from_secs(1);
		assert_eq!(parse("running\r\n37\r\nPlanet 4 of 27\r\n", new), Progress { paused: false, percent: 37, line: "Planet 4 of 27".into() });
		assert!(parse("running\n37\nx", Duration::from_secs(31)).paused, "the launcher was killed");
		assert!(parse("paused\n37\nx", new).paused);
		assert_eq!(parse("", new), Progress::none());
		assert_eq!(parse("running\n250\n", new).percent, 100);
	}

	/// One test for everything that uses the statics.
	#[test]
	fn holds_until_the_marker_comes_and_lets_the_player_go() {
		let d = folder("hold");
		std::fs::create_dir_all(&d).unwrap();
		*lock(&GATE) = Some(Gate::new(d.clone()));
		assert!(!hold(7, || true, || true, || panic!("quit opens nothing")));
		assert!(!shown());
		let (d2, painting) = (d.clone(), AtomicBool::new(true));
		std::thread::scope(|s| {
			s.spawn(|| {
				while painting.load(Ordering::Relaxed) {
					painted();
					std::thread::sleep(Duration::from_millis(2));
				}
			});
			s.spawn(move || {
				std::thread::sleep(Duration::from_millis(700));
				let seen = held().is_some_and(|h| h.map == 7 && !h.reading);
				std::fs::write(d2.join("07"), "").unwrap();
				assert!(seen, "the page is up");
			});
			let mut opened = false;
			assert!(hold(7, || false, || true, || opened = true));
			assert!(opened && !shown());
			painting.store(false, Ordering::Relaxed);
		});
		assert_eq!(need(7), Need::Nothing);
		assert_eq!(std::fs::read_to_string(d.join("wanted.txt")).unwrap(), "07");
		std::thread::scope(|s| {
			s.spawn(|| {
				std::thread::sleep(Duration::from_millis(300));
				leave();
			});
			assert!(!hold(8, || false, || true, || panic!("the title opens nothing")));
		});
		*lock(&GATE) = None;
		std::fs::remove_dir_all(&d).unwrap();
	}
}
