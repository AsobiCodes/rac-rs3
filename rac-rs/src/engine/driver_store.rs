//! [PC] [P85] The graphics driver's own store of finished shaders in a folder of the game (NVIDIA, Vulkan; no retail counterpart). By default the
//! driver keeps the shaders of ALL programs in one folder of 1 GB and throws the oldest out: the game needs about 375 MB there, so any other
//! game can cost the player the long first start again. `__GL_SHADER_DISK_CACHE_PATH` moves it, also when the program sets it itself before the
//! first Vulkan call. A driver that does not know it keeps its usual place, nothing is lost.
//! Inside, there is one file for each exe name and driver: the exe keeps its name. The driver writes another file form here than in its shared
//! folder (table version 3 instead of 4): a copy of the shared store is thrown away, a copy of a folder made this way is taken.
//! Its own clean-up is switched off here (`__GL_SHADER_DISK_CACHE_SKIP_CLEANUP`); past `LIMIT` this module takes the oldest
//! stores out down to `ROOM`. Only `GLCache` inside the game's own folder is touched: a place set from outside (`PATH`) is never cleaned. One exe name
//! on one driver is ONE store that all versions share, so the newest can pass `LIMIT` alone: then it goes too, and the start says why it takes longer.
use std::path::PathBuf;
use std::sync::OnceLock;

const PATH: &str = "__GL_SHADER_DISK_CACHE_PATH";
const KEEP: &str = "__GL_SHADER_DISK_CACHE_SKIP_CLEANUP";
/// One version of the game needs about 0.4 GB; shaders of older versions and drivers stay beside it until this.
const LIMIT: u64 = 3 << 30;
const ROOM: u64 = 2 << 30;
/// This start makes all shaders again because the store had grown too large.
static AFRESH: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static NOTE: OnceLock<String> = OnceLock::new();

/// The folder, None = leave the driver alone. `cache`: the folder of the game's own shader files (`RAC_GSGPU_CACHEDIR`).
fn folder(set: bool, switch: Option<&str>, cache: Option<PathBuf>) -> Option<PathBuf> {
	if set || switch == Some("0") {
		return None;
	}
	cache.map(|c| c.join("driver"))
}

/// In `main`, after the switches of the start are set, before any thread and before the first Vulkan call (`set_var` is only sound then).
pub fn apply() {
	let set = std::env::var_os(PATH);
	let Some(d) = folder(set.is_some(), std::env::var("RAC_DRIVER_STORE").ok().as_deref(), std::env::var_os("RAC_GSGPU_CACHEDIR").map(PathBuf::from)) else {
		if let Some(p) = set {
			let _ = NOTE.set(format!("gpu: the driver keeps its shaders in {} ({PATH} was set)", PathBuf::from(p).display()));
		}
		return;
	};
	if let Err(e) = std::fs::create_dir_all(&d) {
		let _ = NOTE.set(format!("gpu: the driver keeps its shaders at its usual place, {} cannot be made: {e}", d.display()));
		return;
	}
	let mut cleaned = String::new();
	if size(&d, 0) > LIMIT {
		let (gone, all) = trim(&d.join("GLCache"), LIMIT, ROOM);
		AFRESH.store(all, std::sync::atomic::Ordering::Relaxed);
		cleaned = format!(", {} MB of old ones deleted{}", gone >> 20, if all { ": all shaders are made again, this start takes longer" } else { "" });
	}
	// SAFETY: single-threaded, in `main` before anything else runs.
	unsafe {
		std::env::set_var(PATH, &d);
		if std::env::var_os(KEEP).is_none() {
			std::env::set_var(KEEP, "1");
		}
	}
	let _ = NOTE.set(format!("gpu: the driver keeps its shaders in {}{cleaned}", d.display()));
}

/// The start card says so.
pub fn afresh() -> bool {
	AFRESH.load(std::sync::atomic::Ordering::Relaxed)
}

/// The stores (`x.bin` + `x.toc`) under `d`, oldest first, go until `room` bytes are left; the newest only when it is larger than `limit` alone.
/// Gives the bytes deleted and whether nothing is left.
fn trim(d: &std::path::Path, limit: u64, room: u64) -> (u64, bool) {
	fn walk(d: &std::path::Path, depth: u32, out: &mut std::collections::BTreeMap<PathBuf, (std::time::SystemTime, u64, Vec<PathBuf>)>) {
		for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
			let Ok(m) = e.metadata() else { continue };
			if m.is_dir() {
				if depth < 4 { walk(&e.path(), depth + 1, out); }
			} else if m.is_file() {
				let t = m.modified().unwrap_or(std::time::UNIX_EPOCH);
				let s = out.entry(e.path().with_extension("")).or_insert((t, 0, Vec::new()));
				(s.0, s.1) = (s.0.max(t), s.1 + m.len());
				s.2.push(e.path());
			}
		}
	}
	let mut all = std::collections::BTreeMap::new();
	walk(d, 0, &mut all);
	let mut all: Vec<_> = all.into_values().collect();
	all.sort_by_key(|s| s.0);
	let (n, mut left, mut gone, mut kept) = (all.len(), all.iter().map(|s| s.1).sum::<u64>(), 0, 0);
	for (i, (_, bytes, files)) in all.into_iter().enumerate() {
		if left <= room || i + 1 == n && bytes <= limit || files.iter().any(|f| std::fs::remove_file(f).is_err()) {
			kept += 1;
			continue;
		}
		(left, gone) = (left - bytes, gone + bytes);
	}
	(gone, n > 0 && kept == 0)
}

fn size(d: &std::path::Path, depth: u32) -> u64 {
	let Ok(list) = std::fs::read_dir(d) else { return 0 };
	list.flatten().map(|e| match e.metadata() {
		Ok(m) if m.is_dir() && depth < 4 => size(&e.path(), depth + 1),
		// Asked by name, not from the folder's list: Windows brings the list up to date only when the writer closes the file, and the
		// driver keeps its files open. The list said 0 bytes for a whole run, so nobody saw when the driver was done.
		Ok(m) => std::fs::metadata(e.path()).map_or(m.len(), |m| m.len()),
		Err(_) => 0,
	}).sum()
}

/// Bytes in the driver's folder of this run (`apply`), 0 when it keeps its usual place: `--prepare` waits until they stand still, the driver writes on
/// threads of its own.
pub fn bytes() -> u64 {
	std::env::var_os(PATH).map_or(0, |d| size(std::path::Path::new(&d), 0))
}

/// The run-log line, once the log is open.
pub fn note() {
	if let Some(n) = NOTE.get() {
		eprintln!("{n}");
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_oldest_stores_go_first_and_the_newest_stays() {
		let d = std::env::temp_dir().join(format!("driver_store_{}", std::process::id()));
		let _ = std::fs::remove_dir_all(&d);
		std::fs::create_dir_all(d.join("a/b")).unwrap();
		let put = |n: &str, bytes: usize, day: u64| {
			for (e, l) in [("bin", bytes - 1), ("toc", 1)] {
				let p = d.join("a/b").join(format!("{n}.{e}"));
				std::fs::write(&p, vec![1; l]).unwrap();
				std::fs::File::options().write(true).open(&p).unwrap().set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(day * 86400)).unwrap();
			}
		};
		(put("old", 40, 100), put("mid", 40, 200), put("new", 60, 300));
		assert_eq!(trim(&d, 120, 100), (40, false));
		assert!(!d.join("a/b/old.toc").exists() && d.join("a/b/mid.bin").exists());
		assert_eq!(trim(&d, 120, 20), (40, false), "the newest is under the limit and stays");
		assert!(d.join("a/b/new.bin").exists());
		assert_eq!(trim(&d, 50, 20), (60, true), "alone too large");
		let _ = std::fs::remove_dir_all(&d);
	}

	#[test]
	fn a_folder_set_from_outside_and_the_switch_win() {
		let c = || Some(PathBuf::from("c"));
		assert_eq!(folder(false, None, c()), Some(PathBuf::from("c").join("driver")));
		assert_eq!((folder(true, None, c()), folder(false, Some("0"), c()), folder(false, None, None)), (None, None, None));
	}
}
