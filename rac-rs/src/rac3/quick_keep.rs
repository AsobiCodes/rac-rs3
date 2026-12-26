//! [PC] [b22] Every quick save (F5) is also kept as its own numbered file with a screenshot
//! `quick.r3s` stays the newest one (F9 loads it, states.rs); each save is copied to
//! `<player dir>/quicksaves/quick_NNNN.r3s` and the window's next picture is written beside it as `quick_NNNN.png`.
//! Numbers count up from the highest one in the folder, so nothing is ever overwritten.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

/// The number after the last one given out here (its file may not be written yet).
static NEXT: AtomicU32 = AtomicU32::new(0);

/// The folder under the player folder.
pub const DIR: &str = "quicksaves";

/// The screenshot the window still has to take (path of the .png).
static SHOT: Mutex<Option<PathBuf>> = Mutex::new(None);

/// `<player dir>/quicksaves`.
pub fn dir() -> PathBuf {
	rac_engine::pcopts::player_dir().join(DIR)
}

/// The number in a kept file's name (`quick_0012.r3s` / `.png` -> 12).
fn number(name: &str) -> Option<u32> {
	let stem = name.strip_prefix("quick_")?;
	let digits: String = stem.chars().take_while(|c| c.is_ascii_digit()).collect();
	if digits.is_empty() {
		return None;
	}
	digits.parse().ok()
}

/// The next free name in `dir` (`quick_0001` in an empty folder).
pub fn next_name(dir: &Path) -> String {
	let top = std::fs::read_dir(dir)
		.map(|r| r.filter_map(|e| e.ok()).filter_map(|e| number(&e.file_name().to_string_lossy())).max().unwrap_or(0))
		.unwrap_or(0);
	format!("quick_{:04}", top + 1)
}

/// Game thread, when a quick save is queued: picks this save's name and asks the window for a screenshot. None when the folder
/// cannot be made (the save itself still goes to quick.r3s).
pub fn begin() -> Option<String> {
	let d = dir();
	if let Err(e) = std::fs::create_dir_all(&d) {
		eprintln!("rac3-play: quick save: cannot make {}: {e}", d.display());
		return None;
	}
	// The folder is looked at for every save: another game (0.6.1 beside 0.6.2) may have put files there since the last one.
	let n = number(&next_name(&d)).unwrap_or(1).max(NEXT.load(Ordering::Relaxed));
	let name = format!("quick_{n:04}");
	NEXT.store(n + 1, Ordering::Relaxed);
	if let Ok(mut s) = SHOT.lock() {
		*s = Some(d.join(format!("{name}.png")));
	}
	Some(name)
}

/// The last save written, its numbered file if there is one (rescue.rs).
static LAST: Mutex<Option<PathBuf>> = Mutex::new(None);

pub fn forget_last() {
	*LAST.lock().unwrap_or_else(|e| e.into_inner()) = None;
}
/// `p` was written whole; `keep` gives it a numbered file after that.
pub fn wrote(p: PathBuf) {
	*LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(p);
}
/// The file for a save of its own: `name`, or the next free one if that is taken by now.
pub fn own_file(name: &str) -> PathBuf {
	let d = dir();
	let p = d.join(format!("{name}.r3s"));
	if p.exists() { d.join(format!("{}.r3s", next_name(&d))) } else { p }
}
pub fn last() -> Option<PathBuf> {
	LAST.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// What `quick.r3s` holds has a numbered file too: one of the newest three is the same, or a copy is made now.
pub fn keep_newest(quick: &Path) -> std::io::Result<()> {
	keep_newest_in(quick, &dir())
}
fn keep_newest_in(quick: &Path, dir: &Path) -> std::io::Result<()> {
	let data = match std::fs::read(quick) {
		Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
		r => r?,
	};
	std::fs::create_dir_all(dir)?;
	let mut all: Vec<(u32, PathBuf)> = std::fs::read_dir(dir)?.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "r3s"))
		.filter_map(|p| Some((number(p.file_name()?.to_str()?)?, p))).collect();
	all.sort();
	let same = |p: &Path| std::fs::metadata(p).is_ok_and(|m| m.len() == data.len() as u64) && std::fs::read(p).is_ok_and(|b| b == data);
	if !all.iter().rev().take(3).any(|(_, p)| same(p)) {
		let n = copy_new(quick, dir, &next_name(dir))?;
		eprintln!("rac3-play: the quick save before is kept as {n}");
	}
	Ok(())
}

/// Save thread, after `quick.r3s` was written: the numbered copy. Gives the name it got, None = there is no copy (a full disk).
pub fn keep(quick: &Path, name: &str) -> Option<String> {
	match copy_new(quick, &dir(), name) {
		Ok(n) => {
			let p = dir().join(format!("{n}.r3s"));
			eprintln!("rac3-play: quick save kept as {}", p.display());
			*LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(p);
			Some(n)
		}
		Err(e) => {
			eprintln!("rac3-play: quick save: copy to {}/{name}.r3s failed: {e}", dir().display());
			None
		}
	}
}

/// The copy under `name`, or under the next free number when a file has that name already. Nothing that exists is written over.
fn copy_new(from: &Path, dir: &Path, name: &str) -> std::io::Result<String> {
	let data = std::fs::read(from)?;
	let mut name = name.to_string();
	for _ in 0..50 {
		let to = dir.join(format!("{name}.r3s"));
		match std::fs::File::create_new(&to) {
			Ok(mut f) => {
				let r = std::io::Write::write_all(&mut f, &data).and_then(|_| f.sync_all());
				drop(f);
				if r.is_err() { let _ = std::fs::remove_file(&to); }
				return r.map(|_| name);
			}
			Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => name = next_name(dir),
			Err(e) => return Err(e),
		}
	}
	Err(std::io::ErrorKind::AlreadyExists.into())
}

/// Window: the screenshot it has to take this redraw (taken once).
pub fn take_shot() -> Option<PathBuf> {
	SHOT.lock().ok().and_then(|mut s| s.take())
}

/// Window: writes the picture on a thread of its own (no hitch in the redraw).
pub fn save_png(path: PathBuf, img: &rac_engine::render::Image) {
	let img = rac_engine::render::Image { w: img.w, h: img.h, rgb: img.rgb.clone() };
	let _ = std::thread::Builder::new().name("qshot".into()).spawn(move || match std::fs::File::create_new(&path).and_then(|mut f| std::io::Write::write_all(&mut f, &rac_engine::render::png(&img))) {
		Ok(()) => eprintln!("rac3-play: quick save screenshot {}", path.display()),
		Err(e) => eprintln!("rac3-play: quick save screenshot {} failed: {e}", path.display()),
	});
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn names_count_up_from_the_highest() {
		let d = std::env::temp_dir().join(format!("rac3_qk_{}", std::process::id()));
		let _ = std::fs::remove_dir_all(&d);
		std::fs::create_dir_all(&d).unwrap();
		assert_eq!(next_name(&d), "quick_0001");
		std::fs::write(d.join("quick_0001.r3s"), b"x").unwrap();
		std::fs::write(d.join("quick_0007.png"), b"x").unwrap();
		std::fs::write(d.join("notes.txt"), b"x").unwrap();
		assert_eq!(next_name(&d), "quick_0008");
		let _ = std::fs::remove_dir_all(&d);
	}

	#[test]
	fn a_file_that_exists_is_never_written_over() {
		let base = std::env::temp_dir();
		let d = base.join(format!("rac3_qkn_{}", std::process::id()));
		let _ = std::fs::remove_dir_all(&d);
		std::fs::create_dir_all(&d).unwrap();
		std::fs::write(d.join("quick.r3s"), b"mine").unwrap();
		assert_eq!(copy_new(&d.join("quick.r3s"), &d, "quick_0001").unwrap(), "quick_0001");
		// the other game took number 2 between the choice of the name and the copy
		std::fs::write(d.join("quick_0002.r3s"), b"other").unwrap();
		assert_eq!(copy_new(&d.join("quick.r3s"), &d, "quick_0002").unwrap(), "quick_0003");
		assert_eq!(std::fs::read(d.join("quick_0002.r3s")).unwrap(), b"other");
		assert_eq!(std::fs::read(d.join("quick_0003.r3s")).unwrap(), b"mine");
		let _ = std::fs::remove_dir_all(&d);
	}

	#[test]
	fn what_quick_r3s_holds_is_kept_once() {
		let d = std::env::temp_dir().join(format!("rac3_qkl_{}", std::process::id()));
		let _ = std::fs::remove_dir_all(&d);
		std::fs::create_dir_all(&d).unwrap();
		let (q, k) = (d.join("quick.r3s"), d.join("kept"));
		keep_newest_in(&q, &k).unwrap();
		assert!(!k.exists(), "no quick save, nothing to keep");
		std::fs::write(&q, b"one").unwrap();
		keep_newest_in(&q, &k).unwrap();
		assert_eq!(std::fs::read(k.join("quick_0001.r3s")).unwrap(), b"one");
		std::fs::write(k.join("quick_0002.r3s"), b"two").unwrap();
		keep_newest_in(&q, &k).unwrap();
		assert!(!k.join("quick_0003.r3s").exists(), "it is there already");
		std::fs::write(&q, b"six").unwrap();
		keep_newest_in(&q, &k).unwrap();
		assert_eq!(std::fs::read(k.join("quick_0003.r3s")).unwrap(), b"six");
		let _ = std::fs::remove_dir_all(&d);
	}

	#[test]
	fn number_reads_only_kept_names() {
		assert_eq!(number("quick_0012.r3s"), Some(12));
		assert_eq!(number("quick.r3s"), None);
		assert_eq!(number("other_0003.png"), None);
	}
}
