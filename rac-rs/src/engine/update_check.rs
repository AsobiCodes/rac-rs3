//! [PC] The automatic update check, game-neutral (R&C3 is the first caller; R&C1 `main.rs` / R&C2 `rac2/update_check.rs` hold their own copies: debt).
//!
//! Windows: before the game starts, a hidden PowerShell runs `<install root>\setup.ps1 -Launch -ExePid <pid> -WindowFlag <generated\update_window.flag>`.
//! Exit code 10 = the update window took over: `at_start` returns true and the game must exit so the update can replace its exe. Every other
//! outcome (no setup.ps1, offline, up to date, "Not now", spawn failure, a hang) returns false = start the game. Until the script writes the flag
//! file it gets 15 s. Linux: `update_notice::start` (a notice window that points to the launcher). Only a player's start checks: no arguments, no
//! state env, an install root with a setup.ps1. Skipped with RAC_NO_UPDATE_CHECK and in the automated test runs (RAC_TEST_WINDOW /
//! RAC_RETAIL_SMOKE) unless RAC_TEST_UPDATE_BASE is set. `Spec::enabled` = false (no release exists yet) turns the whole check off, except while
//! RAC_TEST_UPDATE_BASE is set (the proof against a local fake answer: no network is ever touched by a test).
#![cfg_attr(not(windows), allow(dead_code))]

use std::ffi::OsString;
use std::path::{Path, PathBuf};

pub struct Spec {
	/// "AsobiCodes/rac-rs3" style repository name (documents the repo; setup.ps1 / the Linux notice carry the URL).
	pub repo: &'static str,
	/// The game's state-start variable (an F9 restart / state start does not check), e.g. "RAC3_STATE".
	pub state_env: &'static str,
	/// false until the game has a public release.
	pub enabled: bool,
	/// Linux: starts the notice thread for this install root.
	pub linux_notice: fn(PathBuf),
}

const WINDOW_WAIT_SECS: u64 = 15;
const EXIT_UPDATE_WINDOW: i32 = 10;

/// Does this start skip the check?
pub fn skip(spec: &Spec, has: &dyn Fn(&str) -> bool, n_args: usize) -> bool {
	(!spec.enabled && !has("RAC_TEST_UPDATE_BASE"))
		|| n_args > 0
		|| has(spec.state_env)
		|| has("RAC_NO_UPDATE_CHECK")
		|| ((has("RAC_TEST_WINDOW") || has("RAC_RETAIL_SMOKE")) && !has("RAC_TEST_UPDATE_BASE"))
}

/// The arguments of the PowerShell call (after the program name).
pub fn powershell_args(setup: &Path, pid: u32, flag: &Path, base: Option<OsString>, choice: Option<&str>, shot: Option<OsString>) -> Vec<OsString> {
	let mut a: Vec<OsString> = ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"].iter().map(OsString::from).collect();
	a.push(setup.into());
	a.extend(["-Launch", "-ExePid"].iter().map(OsString::from));
	a.push(pid.to_string().into());
	a.push("-WindowFlag".into());
	a.push(flag.into());
	if let Some(b) = base {
		a.push("-TestUpdateBase".into());
		a.push(b);
	}
	if let Some(c) = choice.filter(|c| *c == "update" || *c == "notnow") {
		a.extend(["-TestNoShow", "-TestChoice", c].iter().map(OsString::from));
		if let Some(s) = shot {
			a.push("-TestShot".into());
			a.push(s);
		}
	}
	a
}

/// Called right after the last `set_var`. True = the update window took over: return from `main` at once.
pub fn at_start(spec: &Spec) -> bool {
	let has = |k: &str| std::env::var_os(k).is_some();
	if skip(spec, &has, std::env::args_os().count().saturating_sub(1)) {
		return false;
	}
	let Ok(root) = crate::install_root() else { return false };
	#[cfg(windows)]
	{
		let _ = spec.linux_notice;
		return windows_check(&root);
	}
	#[cfg(not(windows))]
	{
		(spec.linux_notice)(root);
		false
	}
}

#[cfg(windows)]
fn windows_check(root: &Path) -> bool {
	use std::os::windows::process::CommandExt;
	use std::process::{Command, Stdio};
	use std::time::{Duration, Instant};
	const CREATE_NO_WINDOW: u32 = 0x0800_0000;
	let setup = root.join("setup.ps1");
	if !setup.is_file() {
		return false;
	}
	let flag = root.join("generated").join("update_window.flag");
	let _ = std::fs::remove_file(&flag);
	let sysroot = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
	let args = powershell_args(
		&setup,
		std::process::id(),
		&flag,
		std::env::var_os("RAC_TEST_UPDATE_BASE"),
		std::env::var("RAC_TEST_UPDATE_CHOICE").ok().as_deref(),
		std::env::var_os("RAC_TEST_UPDATE_SHOT"),
	);
	let mut cmd = Command::new(sysroot.join(r"System32\WindowsPowerShell\v1.0\powershell.exe"));
	cmd.args(args).current_dir(root).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW);
	let Ok(mut child) = cmd.spawn() else { return false };
	let t0 = Instant::now();
	loop {
		match child.try_wait() {
			Ok(Some(status)) => {
				let code = status.code();
				eprintln!("update check: setup.ps1 -Launch ended with {code:?}");
				return code == Some(EXIT_UPDATE_WINDOW);
			}
			Ok(None) => {}
			Err(_) => return false,
		}
		if t0.elapsed() > Duration::from_secs(WINDOW_WAIT_SECS) && !flag.is_file() {
			let _ = child.kill();
			let _ = child.wait();
			eprintln!("update check: no window within {WINDOW_WAIT_SECS} s, starting the game");
			return false;
		}
		std::thread::sleep(Duration::from_millis(40));
	}
}
