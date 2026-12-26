//! The packer and the check of the installed game's files as a program: `rac3-tidy.exe --tidy ROOT` and `--rz-sum LIST`. The installer and the launcher
//! start it under a name of its own (generated\rac3-tidy.exe, a second name of the game's exe), so that it does not count as the running game.
//! Rules: notes\our notes. No window, no graphics device.
use super::{sha256::Sha256, tidy};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};

fn say(line: std::fmt::Arguments) {
	let mut o = std::io::stdout().lock();
	let _ = writeln!(o, "{line}").and_then(|()| o.flush());
}

/// None = these arguments are not for us, else the exit code.
pub fn main(args: &[String]) -> Option<u8> {
	match args {
		[a, root] if a == "--tidy" => Some(tidy_all(Path::new(root))),
		[a, list] if a == "--rz-sum" => Some(sums(Path::new(list))),
		_ => None,
	}
}

/// The packs' working files, and `mods`: of that only the folders we deliver (OURS). A folder with a dot in front is never touched either:
/// `.download` holds what the launcher has unpacked of a download that is not finished.
const LEAVE: [&str; 3] = ["fill", "ready", "mods"];
const OURS: [&str; 2] = ["mods/rac-drawn", "mods/rac-more"];

fn tidy_all(root: &Path) -> u8 {
	let made = root.join("generated");
	let (stop, pause, done) = (made.join("tidy.stop"), made.join("tidy.pause"), made.join("tidy.done"));
	let _ = std::fs::create_dir_all(&made);
	let mut o = std::fs::OpenOptions::new();
	o.write(true).create(true).truncate(false);
	#[cfg(windows)]
	std::os::windows::fs::OpenOptionsExt::share_mode(&mut o, 0);
	let Ok(lock) = o.open(made.join("tidy.lock")) else {
		say(format_args!("the files are being packed by another program already"));
		return 1;
	};
	idle();
	// from here on there may be something left to pack, until a run went through
	let _ = std::fs::remove_file(&done);
	// left by somebody who is gone; who still wants it makes it again (tidy.stop is never ours to delete)
	let _ = std::fs::remove_file(&pause);
	let dirs: Vec<PathBuf> = std::fs::read_dir(root.join("data")).into_iter().flatten().flatten().filter(|e| {
		let n = e.file_name().to_string_lossy().to_lowercase();
		e.file_type().is_ok_and(|t| t.is_dir()) && !n.starts_with('.') && !LEAVE.contains(&n.as_str()) && !n.starts_with("ready.gone")
	}).map(|e| e.path()).chain(OURS.iter().map(|o| root.join("data").join(o))).collect();
	let halted = AtomicBool::new(false);
	let asked = || { if !halted.load(Relaxed) && (stop.exists() || pause.exists()) { halted.store(true, Relaxed) } halted.load(Relaxed) };
	let told = AtomicU64::new(u64::MAX);
	let n = std::thread::available_parallelism().map_or(2, |n| n.get());
	let r = tidy::tidy(&dirs, n.clamp(1, 16), &asked, &|d, all| {
		let p = d * 100 / all.max(1);
		if told.swap(p, Relaxed) != p { say(format_args!("@step tidy {p} {}/{} MB", d >> 20, all >> 20)) }
	});
	for (p, e) in r.failed.iter().take(20) { say(format_args!("{}: {e}", p.display())) }
	say(format_args!("@tidied {} {} {}", r.files, r.before, r.after));
	let code = if halted.load(Relaxed) { 3 } else { u8::from(!r.failed.is_empty()) };
	// while the lock is still held: who waited for it and brings new files deletes this one, and it must not come back after that
	if code == 0 { let _ = std::fs::write(done, format!("{} {} {}\n", r.files, r.before, r.after)); }
	drop(lock);
	let _ = std::fs::remove_file(made.join("tidy.lock"));
	code
}

/// Everything else on this PC goes first.
fn idle() {
	#[cfg(windows)]
	{
		#[link(name = "kernel32")]
		unsafe extern "system" {
			fn GetCurrentProcess() -> *mut std::ffi::c_void;
			fn SetPriorityClass(p: *mut std::ffi::c_void, class: u32) -> i32;
		}
		// SAFETY: two calls about this process, no memory changes hands. 0x40 = IDLE_PRIORITY_CLASS.
		unsafe { SetPriorityClass(GetCurrentProcess(), 0x40) };
	}
}

/// LIST: one path of a NAME per line; LIST.out gets `<sha256> <size> <path>` per line, `- 0 <path>` for what is missing or damaged.
fn sums(list: &Path) -> u8 {
	let Ok(t) = std::fs::read_to_string(list) else { return 1 };
	let names: Vec<&str> = t.trim_start_matches('\u{feff}').lines().filter(|l| !l.trim().is_empty()).collect();
	let out: Vec<Mutex<Option<String>>> = names.iter().map(|_| Mutex::default()).collect();
	let next = AtomicUsize::new(0);
	// what is being read at the same time stays below 1.5 GB (a larger file waits until it is alone)
	const MOST: u64 = 3 << 29;
	let (used, less) = (Mutex::new(0u64), Condvar::new());
	struct Back<'a>(u64, &'a Mutex<u64>, &'a Condvar);
	impl Drop for Back<'_> { fn drop(&mut self) { *self.1.lock().unwrap() -= self.0; self.2.notify_all() } }
	let one = |p: &str| {
		let n = super::size(p).ok()?;
		{ let mut u = less.wait_while(used.lock().unwrap(), |u| *u > 0 && *u + n > MOST).unwrap(); *u += n; }
		let _back = Back(n, &used, &less);
		let d = super::read(p).ok()?;
		let mut h = Sha256::default();
		h.update(&d);
		Some(format!("{} {} {p}", h.end().map(|b| format!("{b:02x}")).concat(), d.len()))
	};
	std::thread::scope(|s| for _ in 0..std::thread::available_parallelism().map_or(2, |n| n.get().div_ceil(2)).min(6) {
		s.spawn(|| loop { let i = next.fetch_add(1, Relaxed); let Some(p) = names.get(i) else { break }; *out[i].lock().unwrap() = one(p) });
	});
	let mut bad = false;
	let lines: String = out.into_iter().zip(&names).map(|(l, n)| l.into_inner().unwrap().unwrap_or_else(|| { bad = true; format!("- 0 {n}") }) + "\n").collect();
	let mut to = list.as_os_str().to_owned();
	to.push(".out");
	u8::from(std::fs::write(to, lines).is_err() || bad)
}
