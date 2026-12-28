//! [PC] An installed game that is started without arguments finds everything itself: `<root>/generated/play.cfg` (the one settings file of
//! setup and launcher) names the disc image, `<root>/data` (or `data=`) holds the picture data. Folder names and rules:
//! `our notes`, "The installed game". The pack says which switches belong to which folder (`rac3/install_start.rs`);
//! here is only what any game needs. Runs first in `main`, before any thread starts: `set_var` is only sound then.
use std::path::{Path, PathBuf};
pub mod medium;

/// What `play.cfg` says.
#[derive(Debug, Default, PartialEq)]
pub struct Cfg {
	pub iso: Option<String>,
	pub data: Option<String>,
	pub lang: Option<String>,
	/// `set.NAME=VALUE` lines (tests, support).
	pub sets: Vec<(String, String)>,
}

pub fn parse(text: &str) -> Cfg {
	let mut c = Cfg::default();
	for (k, v) in text.trim_start_matches('\u{feff}').lines().filter_map(|l| l.split_once('=')) {
		let (k, v) = (k.trim(), v.trim().to_string());
		if v.is_empty() {
			continue;
		}
		match k {
			"iso" => c.iso = Some(v),
			"data" => c.data = Some(v),
			"lang" => c.lang = Some(v),
			_ => {
				if let Some(n) = k.strip_prefix("set.").filter(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')) {
					c.sets.push((n.to_string(), v));
				}
			}
		}
	}
	c
}

/// The installed game's places.
#[derive(Debug)]
pub struct Install {
	pub root: PathBuf,
	pub iso: PathBuf,
	pub data: PathBuf,
	pub cfg: Cfg,
}

/// Err = the text for the box.
pub fn read() -> Result<Install, String> {
	let root = crate::install_root()?;
	let again = |what: &str| format!("{what}\n\nRun {} again.", crate::setup_name!());
	let bytes = std::fs::read(root.join("generated").join("play.cfg")).map_err(|e| again(&format!("The settings file generated\\play.cfg cannot be read ({e}).")))?;
	let cfg = parse(&String::from_utf8_lossy(&bytes));
	// `join` keeps an absolute path as it is.
	let iso = root.join(cfg.iso.as_deref().ok_or_else(|| again("The settings file generated\\play.cfg names no disc image."))?);
	if !iso.is_file() {
		return Err(again(&format!("The disc image is not there any more:\n{}", iso.display())));
	}
	let data = root.join(cfg.data.as_deref().unwrap_or("data"));
	Ok(Install { root, iso, data, cfg })
}

/// The `key=value` lines of the player's `pc_options.txt`, as the start needs them (before the options themselves are read), and the file
/// made whole (pcopts_keep.rs `start_text`). `first`: a new player's file.
pub fn player_options(player: &Path, first: &str) -> std::collections::HashMap<String, String> {
	let text = crate::pcopts::start_text(&player.join("pc_options.txt"), first);
	text.trim_start_matches('\u{feff}')
		.lines()
		.filter_map(|l| l.split('#').next().and_then(|l| l.split_once('=')))
		.map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
		.collect()
}

/// One list of `NAME=number` parts out of several, the strongest first in `lists`: it comes last in the text, where the later part wins.
fn tuned(lists: &[String]) -> String {
	lists.iter().rev().map(|l| l.trim().trim_matches(',')).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(",")
}

/// Sets each switch that the caller's environment does not have yet. RAC_TUNE is a list of many switches: one given from outside (or by a
/// `set.` line) is added to the game's own, it does not take the place of all of them.
///
/// # Safety
/// No other thread runs yet.
pub unsafe fn apply(sets: impl IntoIterator<Item = (String, std::ffi::OsString)>) {
	let mut lists: Vec<String> = std::env::var("RAC_TUNE").into_iter().collect();
	for (k, v) in sets {
		if k == "RAC_TUNE" {
			lists.push(v.to_string_lossy().into_owned());
			// SAFETY: the caller's.
			unsafe { std::env::set_var(k, tuned(&lists)) };
		} else if std::env::var_os(&k).is_none() {
			// SAFETY: the caller's.
			unsafe { std::env::set_var(k, v) };
		}
	}
}

/// `--prepare`: no boxes, the sentence goes to the launcher as its `@fail` line.
pub static PLAIN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A start that cannot go on (or goes on with less): the run log line and a box.
pub fn tell(text: &str) {
	eprintln!("install: {}", text.replace('\n', " "));
	if PLAIN.load(std::sync::atomic::Ordering::Relaxed) {
		println!("@fail shaders {}", text.split_whitespace().collect::<Vec<_>>().join(" "));
		return;
	}
	crate::gscap_guard::info_box(text);
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn reads_the_settings_file() {
		let c = parse("\u{feff}iso = E:\\Games\\r3.iso\r\ndata=F:\\r3 data\nset.RAC3_LAKE_NATIVE=0\nset.bad name=1\nother=x\nlang=\n");
		assert_eq!(c.iso.as_deref(), Some("E:\\Games\\r3.iso"));
		assert_eq!(c.data.as_deref(), Some("F:\\r3 data"));
		assert_eq!(c.sets, [("RAC3_LAKE_NATIVE".to_string(), "0".to_string())]);
		assert_eq!(c.lang, None);
	}

	#[test]
	fn a_given_tune_is_added_behind_the_games_own() {
		let (given, line, own) = ("page=2,".to_string(), "fur=1".to_string(), "winner=3,page=1,,cl_q=0".to_string());
		assert_eq!(tuned(&[given.clone(), line, own.clone()]), "winner=3,page=1,,cl_q=0,fur=1,page=2");
		assert_eq!(tuned(&[given, own.clone()]), "winner=3,page=1,,cl_q=0,page=2");
		assert_eq!(tuned(&[String::new(), own.clone()]), own);
	}
}
