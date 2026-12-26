//! [PC] TEST ONLY: the test server. One hidden game stays open and takes orders one after another from its own folder, so a picture does not cost
//! a new start (renderer, shaders, libraries). `RAC_SERVE=DIR` turns it on, and only in a hidden test window (`RAC_TEST_WINDOW=hidden`): a
//! player's game never looks at a folder. Without it every function here answers as if it were not there (base 0, generation 0).
//! - An order is a text file `DIR\next.order` (written whole, then renamed there by fix\our own tool), one `KEY=VALUE` a line:
//!   `save=FILE` (a quick save, only read) or `keep=1` (go on from where the game stands), `out=DIR`, `fields=N`, `capture=60,64-66`, `limit=S`,
//!   `OPT.x=y` (a line of the player's options for this order, read as an edit of the file while the game runs) and the switches of `SWITCHES` below. `quit=1` ends the program.
//! - The answer is on the log: `serve: begin NAME`, `serve: end NAME ok|failed: ...`.
//! - Field numbers: the running count never goes back (rings and memories of the last picture are kept by field number), each run of a save starts
//!   at the next multiple of `STEP`. `first` / `rel` give the number since the run's / the order's start.
//! - A switch that is read once and kept lives in a `PerOrder` in place of a `OnceLock`: it is read again with the next order.
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

/// What an order may set beside its own words; everything else belongs into the server's start line and is refused.
pub const SWITCHES: &[&str] = &["RAC3_PAD", "RAC3_KEYS", "RAC3_FREECAM", "RAC3_EMU_FIELDS", "RAC_TUNE", "RAC_WGSL_DIR", "RAC_PICK", "RAC_TEST_SIZE", "RAC_WATER_LOG", "RAC3_WATERLOG", "RAC_VEG_LOG", "RAC_HEAP_LOG"];
const WORDS: &[&str] = &["name", "save", "keep", "out", "fields", "capture", "limit", "quit"];
/// A run's first field is a multiple of this: what repeats every 6000, 250, 64 or 8 fields then stands as in a fresh start.
const STEP: u64 = 48_000;

fn dir() -> Option<&'static PathBuf> {
	static D: OnceLock<Option<PathBuf>> = OnceLock::new();
	D.get_or_init(|| {
		let hidden = std::env::var_os("RAC_TEST_WINDOW").is_some_and(|v| v == "hidden");
		std::env::var_os("RAC_SERVE").filter(|d| hidden && !d.is_empty()).map(PathBuf::from)
	})
	.as_ref()
}

/// This process is the test server.
pub fn on() -> bool {
	dir().is_some()
}

static RUN: AtomicU64 = AtomicU64::new(0);
static ORDER: AtomicU64 = AtomicU64::new(0);
static GEN: AtomicU64 = AtomicU64::new(0);

/// The first field of the running save.
pub fn run_base() -> u64 {
	RUN.load(Ordering::Acquire)
}

/// `field` counted from the start of the running save (without the server: `field`).
pub fn first(field: u64) -> u64 {
	field.saturating_sub(RUN.load(Ordering::Acquire))
}

/// `field` counted from the start of the order (without the server: `field`): scripts and picture names count so.
pub fn rel(field: u64) -> u64 {
	field.saturating_sub(ORDER.load(Ordering::Acquire))
}

/// True once a program: libraries opened for the first save stay for all.
pub fn first_game() -> bool {
	static DONE: AtomicBool = AtomicBool::new(false);
	!DONE.swap(true, Ordering::AcqRel)
}

pub fn generation() -> u64 {
	GEN.load(Ordering::Acquire)
}

/// A new run of a save after field `last`.
pub fn new_run(last: u64) -> u64 {
	let b = if last == 0 { 0 } else { (last / STEP + 1) * STEP };
	RUN.store(b, Ordering::Release);
	ORDER.store(b, Ordering::Release);
	b
}

/// The game goes on at field `now` with a new order.
pub fn go_on(now: u64) {
	ORDER.store(now, Ordering::Release);
}

/// A value read once an order (without the server: once a program, as a `OnceLock`). The old value is not freed: somebody may still hold it.
pub struct PerOrder<T: 'static>(AtomicPtr<(u64, T)>, Mutex<()>);

impl<T: Send + Sync> PerOrder<T> {
	pub const fn new() -> Self {
		Self(AtomicPtr::new(std::ptr::null_mut()), Mutex::new(()))
	}

	fn now(&self) -> Option<&'static T> {
		// SAFETY: a stored pointer comes from `Box::leak` and is never freed or written again.
		let v = unsafe { self.0.load(Ordering::Acquire).as_ref() }?;
		(v.0 == generation()).then_some(&v.1)
	}

	pub fn get_or_init(&'static self, f: impl FnOnce() -> T) -> &'static T {
		if let Some(v) = self.now() {
			return v;
		}
		let _one = self.1.lock().unwrap_or_else(|e| e.into_inner());
		if let Some(v) = self.now() {
			return v;
		}
		let g = generation();
		let v = f();
		let p: &'static mut (u64, T) = Box::leak(Box::new((g, v)));
		let p: *mut (u64, T) = p;
		self.0.store(p, Ordering::Release);
		// SAFETY: as above.
		unsafe { &(*p).1 }
	}
}

/// One order, its words read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Order {
	pub name: String,
	pub save: String,
	pub keep: bool,
	pub quit: bool,
	pub out: String,
	pub fields: u64,
	pub capture: String,
	pub limit: u64,
	pub switches: Vec<(String, String)>,
	/// Lines of pc_options.txt for this order.
	pub options: Vec<(String, String)>,
}

impl Order {
	pub fn switch(&self, name: &str) -> Option<&str> {
		self.switches.iter().find(|s| s.0 == name).map(|s| s.1.as_str())
	}
}

pub fn parse(text: &str) -> Result<Order, String> {
	let mut o = Order { limit: 240, ..Default::default() };
	for l in text.trim_start_matches('\u{feff}').lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
		let (k, v) = l.split_once('=').ok_or_else(|| format!("line {l:?} is not NAME=VALUE"))?;
		let (k, v) = (k.trim(), v.trim());
		let num = || v.parse::<u64>().map_err(|_| format!("{k}={v:?} is not a number"));
		match k {
			"name" => o.name = v.into(),
			"save" => o.save = v.into(),
			"out" => o.out = v.into(),
			"capture" => o.capture = v.into(),
			"keep" => o.keep = v == "1",
			"quit" => o.quit = v == "1",
			"fields" => o.fields = num()?,
			"limit" => o.limit = num()?.clamp(5, 1800),
			// The p30 rows go into the start line of the program, not into a running game.
			_ if k.starts_with("OPT.") && !k.starts_with("OPT.p30") => o.options.push((k[4..].into(), v.into())),
			_ if SWITCHES.contains(&k) => o.switches.push((k.into(), v.into())),
			_ => return Err(format!("{k} cannot be changed in the open game: it belongs into the server's start line (own start), or it is no word of an order. An order knows {} {}", WORDS.join(" "), SWITCHES.join(" "))),
		}
	}
	if o.quit {
		return Ok(o);
	}
	if o.keep == !o.save.is_empty() {
		return Err("an order wants save=FILE or keep=1 (one of them)".into());
	}
	if o.fields == 0 || o.out.is_empty() {
		return Err("an order wants fields=N and out=FOLDER".into());
	}
	Ok(o)
}

/// The start values of the switches: what an order does not name goes back to them.
fn started_with() -> &'static Vec<Option<std::ffi::OsString>> {
	static V: OnceLock<Vec<Option<std::ffi::OsString>>> = OnceLock::new();
	V.get_or_init(|| SWITCHES.iter().map(std::env::var_os).collect())
}

/// Every switch as `o` wants it, all others as at the start; then everything read once is read again.
pub fn set_switches(o: &Order) {
	for (k, start) in SWITCHES.iter().zip(started_with()) {
		let v = o.switches.iter().find(|s| s.0 == *k).map(|s| std::ffi::OsString::from(&s.1)).or_else(|| start.clone());
		// `RAC_TUNE=,a=1` adds to the start's values.
		let v = match (v, start) {
			(Some(v), Some(s)) if v.to_str().is_some_and(|t| t.starts_with(',')) => {
				let mut all = s.clone();
				all.push(v);
				Some(all)
			}
			(v, _) => v,
		};
		// SAFETY: test server only, on Windows, where the environment is guarded by the system itself.
		unsafe {
			match v {
				Some(v) => std::env::set_var(k, v),
				None => std::env::remove_var(k),
			}
		}
	}
	GEN.fetch_add(1, Ordering::AcqRel);
	crate::devcam::forget();
}

/// The next order, if one lies there: taken away before it is read, so a broken one cannot come twice. Err: (its name, why it is refused).
pub fn poll() -> Option<Result<Order, (String, String)>> {
	started_with();
	let d = dir()?;
	let (next, taken) = (d.join("next.order"), d.join("taken.order"));
	std::fs::rename(&next, &taken).ok()?;
	let text = std::fs::read_to_string(&taken).unwrap_or_default();
	let name = text.lines().find_map(|l| l.trim().strip_prefix("name=")).unwrap_or("?").trim().to_string();
	Some(parse(&text).map_err(|e| (name, e)))
}

/// Between two orders nothing is painted.
static IDLE: AtomicBool = AtomicBool::new(false);
pub fn set_idle(v: bool) {
	IDLE.store(v, Ordering::Release);
}
pub fn idle() -> bool {
	IDLE.load(Ordering::Acquire)
}

pub mod folder;
pub mod names;

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn orders_are_read_or_refused_with_a_reason() {
		let o = parse("name=a\nsave=E:\\x.r3s\nout=E:\\o\nfields=70\ncapture=60,64\nRAC_TUNE=,a=1\n").unwrap();
		assert_eq!((o.fields, o.switches.len(), o.keep), (70, 1, false));
		assert_eq!(parse("save=a\nout=b\nfields=3\nOPT.upscaler=dlss").unwrap().options.len(), 1);
		assert!(parse("save=a\nout=b\nfields=3\nRAC_GLOW=1").unwrap_err().contains("start line"));
		assert!(parse("out=b\nfields=3").is_err());
		assert!(parse("save=a\nkeep=1\nout=b\nfields=3").is_err());
		assert!(parse("quit=1").unwrap().quit);
	}

	#[test]
	fn without_the_server_nothing_is_shifted() {
		assert!(!on());
		assert_eq!((first(7), rel(7), generation()), (7, 7, 0));
		static V: PerOrder<u32> = PerOrder::new();
		assert_eq!((*V.get_or_init(|| 3), *V.get_or_init(|| 4)), (3, 3));
	}
}
