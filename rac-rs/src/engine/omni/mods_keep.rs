//! [PC] The two files of the mods folder that hold the player's choices, `active.txt` (which mods are on) and `settings.json` (their values), are never
//! taken for empty because they are damaged or locked (no retail counterpart). Each good reading leaves a copy beside the file (`.bak`). A damaged file is put aside
//! as `.broken` and the copy takes its place; one that cannot be read stays as it is and the copy is in force. The player gets one line about it
//! (`take_note`). Not found is no fault: nothing was chosen yet.
use super::json::{self, Json};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

/// What the player is told: which file, and whether the last copy is in force (else: none on / the defaults).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Note {
	pub list: bool,
	pub copy: bool,
}
/// (note, taken by the host). Each once per run.
static NOTES: Mutex<Vec<(Note, bool)>> = Mutex::new(Vec::new());
/// One reader at a time: two would both put the same file aside.
static ONE: Mutex<()> = Mutex::new(());

fn beside(p: &Path, end: &str) -> PathBuf {
	let mut s = p.as_os_str().to_owned();
	s.push(end);
	s.into()
}

fn is_list(p: &Path) -> bool {
	p.extension().is_some_and(|e| e == "txt")
}

/// A power cut leaves an empty file or one full of zeros. An empty list is not damaged: the player emptied it, no mod is on (the game and the
/// launcher always write a first line).
fn good(p: &Path, b: &[u8]) -> bool {
	!b.contains(&0)
		&& (is_list(p) || json::parse(String::from_utf8_lossy(b).trim_start_matches('\u{feff}')).is_ok_and(|j| matches!(j, Json::Obj(_))))
}

/// Ok(None): there is no such file. A lock of a moment (a scanner, the launcher) is waited for.
fn look(p: &Path) -> std::io::Result<Option<Vec<u8>>> {
	let mut n = 0;
	loop {
		match std::fs::read(p) {
			Ok(b) => return Ok(Some(b)),
			Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
			Err(e) if n >= 20 => return Err(e),
			Err(_) => std::thread::sleep(Duration::from_millis(25)),
		}
		n += 1;
	}
}

/// Written whole or not at all.
pub(crate) fn put(p: &Path, b: &[u8]) -> std::io::Result<()> {
	let tmp = beside(p, ".tmp");
	let r = std::fs::File::create(&tmp).and_then(|mut f| f.write_all(b).and_then(|_| f.sync_all())).and_then(|_| std::fs::rename(&tmp, p));
	if r.is_err() {
		let _ = std::fs::remove_file(&tmp);
	}
	r
}

fn tell(p: &Path, copy: bool) {
	let note = Note { list: is_list(p), copy };
	let mut n = NOTES.lock().unwrap_or_else(|e| e.into_inner());
	if !n.iter().any(|(x, _)| *x == note) {
		n.push((note, false));
	}
}

/// The next line for the player.
pub fn take_note() -> Option<Note> {
	let mut n = NOTES.lock().unwrap_or_else(|e| e.into_inner());
	let x = n.iter_mut().find(|(_, told)| !told)?;
	x.1 = true;
	Some(x.0)
}

/// The bytes in force of `p` (the player's `active.txt` or `settings.json`). None: nothing was chosen, or nothing is left of it.
pub fn read(p: &Path) -> Option<Vec<u8>> {
	let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
	let bak = beside(p, ".bak");
	let copy = || look(&bak).ok().flatten().filter(|b| good(p, b));
	let word = |c: &Option<Vec<u8>>| if c.is_some() { "its last good copy is used" } else { "there is no copy" };
	match look(p) {
		Ok(None) => None,
		Ok(Some(b)) if good(p, &b) => {
			if !std::fs::read(&bak).is_ok_and(|old| old == b) {
				let _ = put(&bak, &b);
			}
			Some(b)
		}
		Ok(Some(_)) => {
			let c = copy();
			let aside = std::fs::rename(p, beside(p, ".broken"));
			let back = c.as_ref().filter(|_| aside.is_ok()).map(|b| put(p, b));
			eprintln!("mods: {} is damaged: put aside as .broken ({aside:?}), {} ({back:?})", p.display(), word(&c));
			tell(p, c.is_some());
			c
		}
		Err(e) => {
			let c = copy();
			eprintln!("mods: {} cannot be read ({e}): it stays as it is, {}", p.display(), word(&c));
			tell(p, c.is_some());
			c
		}
	}
}

/// `read` as text.
pub fn text(p: &Path) -> Option<String> {
	read(p).map(|b| String::from_utf8_lossy(&b).into_owned())
}

/// May `p` be written over? Not while its contents could not be read: they would be lost.
pub fn may_write(p: &Path) -> std::io::Result<()> {
	look(p).map(|_| ())
}

#[cfg(test)]
mod tests {
	use super::*;

	fn dir(name: &str) -> PathBuf {
		let d = std::env::temp_dir().join(format!("mods_keep_{}_{name}", std::process::id()));
		let _ = std::fs::remove_dir_all(&d);
		std::fs::create_dir_all(&d).unwrap();
		d
	}

	#[test]
	fn a_damaged_file_gives_way_to_its_last_good_copy() {
		let d = dir("bad");
		let (p, was) = (d.join("settings.json"), br#"{"format":1,"mods":{"a":{"k":3}}}"#);
		assert_eq!(read(&p), None);
		std::fs::write(&p, was).unwrap();
		assert_eq!(read(&p).as_deref(), Some(&was[..]));
		for bad in [&b"{\"format\":1,\"mods\":{\"a\""[..], &[0; 40], b"", b"[1]"] {
			std::fs::write(&p, bad).unwrap();
			assert_eq!(read(&p).as_deref(), Some(&was[..]));
			assert_eq!(std::fs::read(&p).unwrap(), was, "back in its place");
			assert_eq!(std::fs::read(d.join("settings.json.broken")).unwrap(), bad, "put aside");
		}
		let _ = std::fs::remove_dir_all(&d);
	}

	#[test]
	fn without_a_copy_it_is_put_aside_all_the_same() {
		let d = dir("none");
		let p = d.join("active.txt");
		std::fs::write(&p, [0; 9]).unwrap();
		assert_eq!(read(&p), None);
		assert!(!p.exists() && d.join("active.txt.broken").exists());
		std::fs::write(&p, "any line\n").unwrap();
		assert_eq!(text(&p).as_deref(), Some("any line\n"));
		let _ = std::fs::remove_dir_all(&d);
	}

	#[test]
	fn a_list_emptied_by_hand_stays_empty() {
		let d = dir("empty");
		let p = d.join("active.txt");
		std::fs::write(&p, "mastery\n").unwrap();
		assert_eq!(text(&p).as_deref(), Some("mastery\n"));
		std::fs::write(&p, b"").unwrap();
		for _ in 0..2 { assert_eq!(text(&p).as_deref(), Some("")); }
		assert_eq!(std::fs::read(&p).unwrap(), b"");
		assert!(!d.join("active.txt.broken").exists());
		std::fs::write(&p, [0; 9]).unwrap();
		assert_eq!(text(&p).as_deref(), Some(""), "damaged later: still none on");
		let _ = std::fs::remove_dir_all(&d);
	}

	#[cfg(windows)]
	#[test]
	fn a_locked_file_is_left_alone_and_not_written_over() {
		use std::os::windows::fs::OpenOptionsExt;
		let d = dir("lock");
		let p = d.join("active.txt");
		std::fs::write(&p, "mastery\n").unwrap();
		assert!(read(&p).is_some());
		let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&p).unwrap();
		assert_eq!(text(&p).as_deref(), Some("mastery\n"), "from the copy");
		assert!(may_write(&p).is_err());
		drop(held);
		assert!(may_write(&p).is_ok());
		assert_eq!(std::fs::read(&p).unwrap(), b"mastery\n");
		let _ = std::fs::remove_dir_all(&d);
	}
}
