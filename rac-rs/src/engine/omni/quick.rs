//! Mod storage for ports that restore a quicksave in a new process.
//! The loader speaks in slot numbers. Borrow a private directory while its
//! lock is held, never a real memory-card slot, and embed the file in the save.
use super::{native_host, Cpu, Omni};
use std::path::Path;

const SLOT: i64 = 65534;
pub const ENTRY: &str = "slot65534.json";
const MAX_BYTES: u64 = 8 * 1024 * 1024;

fn active() -> Option<&'static Omni> {
	super::get().filter(|o| super::events::should_send(o.mods, o.loader.has_events()) && !native_host::stale())
}

fn send(o: &Omni, c: &mut Cpu, dir: &Path, event: &str) -> bool {
	let normal = crate::pcopts::player_dir().join("omni");
	let _held = super::lock::enter();
	let there = o.loader.storage_dir(dir);
	// Without a place for their data the mods still hear a "saving": what they have in the game's memory has to go out before the picture is made.
	if !there && event != "saving" {
		return false;
	}
	let sp = native_host::sp_before(c);
	let ok = super::host::scope(c, || o.loader.event(event, SLOT, ""));
	let back = o.loader.storage_dir(&normal);
	native_host::sp_check(c, sp, "quick save event");
	if !there {
		let _ = std::fs::remove_file(normal.join(ENTRY));
	}
	there && back && ok
}

fn valid_size(path: &Path) -> bool {
	path.symlink_metadata().is_ok_and(|m| m.is_file() && (1..=MAX_BYTES).contains(&m.len()))
}

/// Ok(None): no mod is on, the save is whole without them. Err: a mod runs and its data could not be had. The caller makes its picture of the
/// memory and then calls `resume`, also after an Err.
pub fn capture(c: &mut Cpu) -> Result<Option<Vec<u8>>, String> {
	let Some(o) = active() else {
		let runs = super::get().is_some_and(|o| super::events::should_send(o.mods, o.loader.has_events()));
		return if runs { Err("the mods do not run on this machine any more".into()) } else { Ok(None) };
	};
	written(o, c).map(super::slot_keep::note).map(Some)
}

/// A "saving" took the mods' values out of the game's memory; the game goes on from here. They hear the mode it is in once more, so that they
/// can put them back before its next step and not a tick later.
pub fn resume(c: &mut Cpu) {
	let Some(o) = active() else { return };
	let mode = super::events::mode_name(&super::events::snapshot(&c.mem.ram, super::events::FRONT.load(std::sync::atomic::Ordering::Relaxed)));
	let _held = super::lock::enter();
	let sp = native_host::sp_before(c);
	super::host::scope(c, || o.loader.event("mode", 0, mode));
	native_host::sp_check(c, sp, "going on after a save");
}

/// What the mods would store now; no save slot is touched.
pub(super) fn data(o: &Omni, c: &mut Cpu) -> Option<Vec<u8>> {
	let d = written(o, c).inspect_err(|e| eprintln!("omni: {e}")).ok();
	resume(c);
	d
}

fn written(o: &Omni, c: &mut Cpu) -> Result<Vec<u8>, String> {
	let root = crate::pcopts::player_dir().join("omni");
	let made = std::fs::create_dir_all(&root);
	let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
	let dir = root.join(format!("quick-{}-{stamp}", std::process::id()));
	// Creating rather than reusing a folder also excludes stale, newer-format files.
	if let Err(e) = made.and_then(|_| std::fs::create_dir(&dir)) {
		send(o, c, &dir, "saving");
		return Err(e.to_string());
	}
	let file = dir.join(ENTRY);
	let data = if send(o, c, &dir, "saving") && valid_size(&file) {
		std::fs::read(&file).map_err(|e| e.to_string())
	} else {
		Err("OmniLoader could not snapshot the mod data".into())
	};
	let _ = std::fs::remove_file(file);
	let _ = std::fs::remove_dir(dir);
	data
}

/// `data` at the start, when nothing is played yet: no `resume`, the first tick does that.
fn data_quiet(o: &Omni, c: &mut Cpu) -> Option<Vec<u8>> {
	written(o, c).inspect_err(|e| eprintln!("omni: {e}")).ok()
}

/// True: the quick save holds nothing for the mods (or nothing usable) while a save slot does: slot_keep.rs guards that slot and tells the player.
pub fn restore(c: &mut Cpu, dir: &str) -> bool {
	let Some(o) = active() else { return false };
	let dir = Path::new(dir);
	let file = dir.join(ENTRY);
	let data = valid_size(&file).then(|| std::fs::read(&file).ok()).flatten();
	if let Some(data) = data && send(o, c, dir, "save_loaded") {
		super::slot_keep::with_data(&data);
		return false;
	}
	let lost = super::slot_keep::without_data(&crate::pcopts::player_dir().join("omni"));
	if lost {
		super::slot_keep::first(data_quiet(o, c));
	}
	super::logq::line(&format!("omni: the quicksave holds no mod data ({}), progress in a save slot is guarded: {lost}", if file.exists() { "not usable" } else { "none in it" }));
	lost
}
