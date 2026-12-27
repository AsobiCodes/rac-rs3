//! [PC] The one way in and out of the options file. It never falls back to the defaults because it could not be read for a moment (a
//! scanner, a cloud client, a damaged disk): tried again, then its last copy `pc_options.txt.bak` is in force, and nothing is written over
//! the file until it was read. What the player changes meanwhile is kept as lines (`changes`) and goes on top of the next good read (`with`).
use super::PcOptions;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;

fn bak(path: &Path) -> PathBuf {
	let mut p = path.as_os_str().to_owned();
	p.push(".bak");
	p.into()
}

/// None: damaged. A power cut can leave a file of its old length full of zeros, or an empty one. An editor's "Unicode" file is read by its mark.
fn text_of(b: &[u8]) -> Option<String> {
	let wide = |f: fn([u8; 2]) -> u16| String::from_utf16_lossy(&b[2..].chunks_exact(2).map(|c| f([c[0], c[1]])).collect::<Vec<_>>());
	match b {
		[0xff, 0xfe, ..] => Some(wide(u16::from_le_bytes)),
		[0xfe, 0xff, ..] => Some(wide(u16::from_be_bytes)),
		_ => Some(b).filter(|b| !b.is_empty() && !b.contains(&0)).map(|b| String::from_utf8_lossy(b).into_owned()),
	}
	.filter(|t| !t.contains('\0'))
}

fn old(path: &Path) -> Option<String> {
	std::fs::read(bak(path)).ok().and_then(|b| text_of(&b))
}

enum Found {
	Whole(String),
	Damaged,
	Missing,
	Unread(std::io::Error),
}

/// `tries`: 25 ms apart. With more than one a missing file is looked for a second time: for a blink there is none while another program swaps it.
fn find(path: &Path, tries: u32) -> Found {
	let mut n = 0;
	loop {
		n += 1;
		match std::fs::read(path) {
			Ok(b) => return text_of(&b).map_or(Found::Damaged, Found::Whole),
			Err(e) if e.kind() == ErrorKind::NotFound && (n > 1 || tries < 2 || !path.parent().is_some_and(Path::is_dir)) => return Found::Missing,
			Err(e) if e.kind() != ErrorKind::NotFound && n >= tries => return Found::Unread(e),
			Err(_) => std::thread::sleep(Duration::from_millis(25)),
		}
	}
}

/// One line per change of the file's state, not one per look (a running game looks twice a second).
fn say(bad: bool, text: impl FnOnce() -> String) {
	static BAD: AtomicBool = AtomicBool::new(false);
	if !BAD.swap(bad, Relaxed) && bad {
		eprintln!("PC options: {}", text());
	}
}

/// A start: the file, else its last copy, else the defaults.
pub(super) fn load(path: &Path, pack_controls: bool, tries: u32) -> PcOptions {
	let parse = |t: &str| PcOptions::parse_for(t, pack_controls);
	let found = find(path, tries);
	if let Found::Whole(t) = &found {
		say(false, String::new);
		return parse(t);
	}
	let old = old(path);
	let used = if old.is_some() { "its last copy is in force" } else { "no copy, the defaults are in force" };
	let unread = match found {
		Found::Unread(e) => {
			say(true, || format!("{} cannot be read ({e}): {used}; the file stays as it is", path.display()));
			true
		}
		Found::Missing if old.is_none() => false,
		_ => {
			say(true, || format!("{} is empty, damaged or gone: {used}", path.display()));
			false
		}
	};
	PcOptions { unread, ..old.map_or_else(PcOptions::default, |t| parse(&t)) }
}

/// A running game: one quick look. Err: the options in force stay; true = ask again later, false = there is nothing to read and the next
/// change may write a new file.
pub(super) fn look(path: &Path, pack_controls: bool) -> Result<PcOptions, bool> {
	match find(path, 1) {
		Found::Whole(t) => {
			say(false, String::new);
			Ok(PcOptions::parse_for(&t, pack_controls))
		}
		Found::Unread(e) => {
			say(true, || format!("{} cannot be read ({e}): the options in force stay", path.display()));
			Err(true)
		}
		Found::Damaged | Found::Missing => {
			say(true, || format!("{} is empty, damaged or gone: the options in force stay", path.display()));
			Err(false)
		}
	}
}

/// Whether a text holds anything a player chose. The launcher begins a new profile with the version line alone.
fn has_settings(text: &str) -> bool {
	text.trim_start_matches('\u{feff}').lines().map(str::trim).any(|l| l.contains('=') && !l.starts_with('#') && !l.starts_with("version="))
}

/// The player's settings as `start_text` will find them, nothing written: the file, or its last copy when it is damaged or gone. None: a new
/// player, or a file that cannot be read now.
pub fn good_text(path: &Path) -> Option<String> {
	match find(path, 12) {
		Found::Whole(t) => Some(t).filter(|t| has_settings(t)),
		Found::Damaged | Found::Missing => old(path).filter(|t| has_settings(t)),
		Found::Unread(_) => None,
	}
}

/// The text an installed game starts with, before anything else reads the file, which is whole afterwards: the file itself, else its last
/// copy, else `first` (a new player). A file that cannot be read stays as it is.
pub fn start_text(path: &Path, first: &str) -> String {
	let copy = || old(path).filter(|t| has_settings(t));
	let (text, why) = match find(path, 12) {
		Found::Whole(t) if has_settings(&t) => {
			// A copy exists from the first start on, and it is of this file (the launcher puts another profile's file here).
			if old(path).as_deref() != Some(&t) {
				let _ = write(&bak(path), &t);
			}
			return t;
		}
		Found::Unread(e) => {
			say(true, || format!("{} cannot be read ({e}) at the start; the file stays as it is", path.display()));
			return copy().unwrap_or_else(|| first.to_owned());
		}
		Found::Whole(_) => (first.to_owned(), "holds no settings: a new player's are written"),
		Found::Damaged | Found::Missing => match copy() {
			Some(t) => (t, "was empty, damaged or gone: its last copy is written back"),
			None => (first.to_owned(), "is not there (or damaged, without a copy): a new player's settings are written"),
		},
	};
	let done = write(path, &text);
	eprintln!("PC options: {} {why}{}", path.display(), done.err().map_or_else(String::new, |e| format!(" ({e})")));
	text
}

fn write(path: &Path, text: &str) -> std::io::Result<()> {
	if let Some(dir) = path.parent() {
		std::fs::create_dir_all(dir)?;
	}
	let mut tmp = path.as_os_str().to_owned();
	tmp.push(format!(".{}.tmp", std::process::id()));
	super::write_patient(Path::new(&tmp), path, text)
}

/// Before the file is replaced by `new`: its present form beside it. `tmp`: a name of this process.
pub(super) fn copy(path: &Path, tmp: &Path, new: &str) {
	let Some(old) = std::fs::read(path).ok().filter(|b| b.as_slice() != new.as_bytes() && text_of(b).is_some()) else { return };
	let mut t = tmp.as_os_str().to_owned();
	t.push(".bak");
	let t = PathBuf::from(t);
	if std::fs::write(&t, old).and_then(|()| std::fs::rename(&t, bak(path))).is_err() {
		let _ = std::fs::remove_file(&t);
	}
}

/// (key, its line's new value; None = the line is gone).
pub type Changes = Vec<(String, Option<String>)>;

fn lines(o: &PcOptions) -> Vec<(String, String)> {
	o.to_text().lines().filter_map(|l| l.split_once('=')).map(|(k, v)| (k.to_owned(), v.to_owned())).collect()
}

/// `kept` and what turns `a` into `b`, the later one winning.
pub fn changes(mut kept: Changes, a: &PcOptions, b: &PcOptions) -> Changes {
	let (a, b) = (lines(a), lines(b));
	let has = |l: &[(String, String)], k: &str| l.iter().any(|(x, _)| x == k);
	let new = b.iter().filter(|l| !a.contains(l)).map(|(k, v)| (k.clone(), Some(v.clone())));
	let gone = a.iter().filter(|(k, _)| !has(&b, k)).map(|(k, _)| (k.clone(), None));
	for (k, v) in new.chain(gone) {
		kept.retain(|(x, _)| *x != k);
		kept.push((k, v));
	}
	kept
}

/// `o` with those lines on top.
pub fn with(o: &PcOptions, kept: &Changes, pack_controls: bool) -> PcOptions {
	let mut text = String::new();
	let there = lines(o).into_iter().filter(|(k, _)| !kept.iter().any(|(x, _)| x == k));
	for (k, v) in there.chain(kept.iter().filter_map(|(k, v)| Some((k.clone(), v.clone()?)))) {
		text += &format!("{k}={v}\n");
	}
	PcOptions { culling_reset: o.culling_reset, ..PcOptions::parse_for(&text, pack_controls) }
}

#[cfg(test)]
#[path = "pcopts_keep_tests.rs"]
mod tests;
