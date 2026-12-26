//! [PC] [P88] The end of the program, at any moment (no retail counterpart). Taking the renderer and the libraries apart is where drivers and
//! NVIDIA's DLSS / telemetry threads hang (laptop: the process was still there a minute after the window's close, and with it the
//! next start was blocked). So: what must be kept is written, then the process ends without any clean-up of its own or of a library.
//! - `begin`: a close was asked. A thread watches that the normal way gets to `end`; it ends the program itself when that takes too long.
//! - `end`: our own shader cache, the shaders under way and the driver's files of them, then `TerminateProcess`.
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// After the game's own work is done (card, saves) the normal way has this long.
const NORMAL: Duration = Duration::from_secs(3);
/// The longest wait for that work.
const WORK: Duration = Duration::from_secs(20);
/// A shader the driver is compiling when the window closes may be finished until then; one can take minutes on a laptop and is given up.
const SHADER: Duration = Duration::from_secs(4);
/// The driver writes a finished shader within 0.1 s: its files stand still this long = done.
const QUIET: Duration = Duration::from_millis(600);
/// The longest wait for its files while they still grow.
const WRITE: Duration = Duration::from_secs(10);

static WATCHED: AtomicBool = AtomicBool::new(false);
static ENDING: AtomicBool = AtomicBool::new(false);
/// When the close was asked.
static BEGUN: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();

/// The program was started again and waits for this one's end.
static HANDED_OVER: AtomicBool = AtomicBool::new(false);

/// A new process of this game waits for our end (quick load): the driver's shader files get a short time only.
pub fn hand_over() {
	HANDED_OVER.store(true, Ordering::Release);
}

/// `saved`: the game thread is over and no save is being written. Once per program; a second call does nothing.
pub fn begin(saved: impl Fn() -> bool + Send + 'static) {
	if WATCHED.swap(true, Ordering::AcqRel) {
		return;
	}
	let _ = BEGUN.set(Instant::now());
	crate::game_lock::closing(); // a new start waits for us from now on instead of asking the player
	crate::viewer::registry::stop_later();
	crate::gsfine::choice::close();
	let _ = std::thread::Builder::new().name("closing".into()).spawn(move || {
		let t = Instant::now();
		while !saved() && t.elapsed() < WORK {
			std::thread::sleep(Duration::from_millis(50));
		}
		let work = t.elapsed();
		// Closed while the start still makes shaders: the renderer stands still and cannot come to its end (registry.rs `halt`).
		let normal = if crate::viewer::registry::ready() { NORMAL } else { Duration::from_millis(300) };
		let t = Instant::now();
		while !ENDING.load(Ordering::Acquire) && t.elapsed() < normal {
			std::thread::sleep(Duration::from_millis(50));
		}
		// `end` may be at work already (it waits for the driver's shader files): then that is the normal way.
		if !ENDING.load(Ordering::Acquire) {
			eprintln!("closing: the normal way did not end the program (game's own work {:.1} s, saved: {}), ending it", work.as_secs_f32(), saved());
		}
		drop(crate::achievements::flush_now());
		end(0);
	});
}

/// RAC_TUNE=close_fast=0: background sets are built to their end and the driver gets ten quiet seconds, as before 25 December 2026.
pub(crate) fn fast() -> bool {
	crate::devtune::f32("close_fast", 1.) >= 0.5
}

/// The shaders being built right now, then the driver's files of them: it writes on threads of its own. Nothing new is begun (`stop_later`).
fn wait_for_driver() {
	crate::viewer::registry::stop_later(); // also when the program ends without a close (an error)
	let (first, begun) = (Instant::now(), *BEGUN.get_or_init(Instant::now));
	while crate::viewer::registry::busy() && begun.elapsed() < SHADER {
		std::thread::sleep(Duration::from_millis(20));
	}
	let given_up = crate::viewer::registry::busy();
	let shaders = first.elapsed().as_secs_f32();
	let Some(ago) = crate::viewer::registry::built_ago() else { return };
	if ago > Duration::from_secs(60) || std::env::var_os("__GL_SHADER_DISK_CACHE_PATH").is_none() {
		return;
	}
	let (first, mut since, mut size) = (Instant::now(), Instant::now(), crate::driver_store::bytes());
	let quiet = if fast() { QUIET } else { Duration::from_secs(10) };
	let longest = if HANDED_OVER.load(Ordering::Acquire) { WRITE / 3 } else { WRITE };
	while since.elapsed() < quiet && first.elapsed() < longest {
		std::thread::sleep(Duration::from_millis(50));
		let now = crate::driver_store::bytes();
		if now != size {
			(since, size) = (Instant::now(), now);
		}
	}
	eprintln!("closing: waited {shaders:.1} s for shaders under way{}, {:.1} s for the driver's files, {size} bytes", if given_up { " (one given up)" } else { "" }, first.elapsed().as_secs_f32());
}

/// Ends the program now. Never returns; a second caller waits for the first one's end.
pub fn end(code: u32) -> ! {
	if ENDING.swap(true, Ordering::AcqRel) {
		loop {
			std::thread::sleep(Duration::from_secs(1));
		}
	}
	crate::gscap_guard::quit();
	crate::viewer::compile_progress::closing(false);
	crate::viewer::compile_progress::closing(true);
	wait_for_driver();
	eprintln!("closing: end, code {code}");
	hard(code)
}

/// The process ends here and now: no `atexit`, no library is told.
pub fn hard(code: u32) -> ! {
	use std::io::Write;
	let _ = std::io::stdout().flush();
	let _ = std::io::stderr().flush();
	#[cfg(windows)]
	{
		#[link(name = "kernel32")]
		unsafe extern "system" {
			fn GetCurrentProcess() -> isize;
			fn TerminateProcess(process: isize, code: u32) -> i32;
		}
		// SAFETY: plain calls on this process's own pseudo handle.
		unsafe { TerminateProcess(GetCurrentProcess(), code) };
	}
	std::process::exit(code as i32)
}
