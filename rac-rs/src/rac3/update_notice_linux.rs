//! [PC] [b76 SY] R&C3's Linux update notice data (engine `update_notice`). Placeholder repository, see `update_check::REPO`.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

pub(crate) const WINDOW_TITLE: &str = "Ratchet & Clank 3 (rac-rs)";
pub(crate) const REPO_RAW: &str = "https://raw.githubusercontent.com/AsobiCodes/rac-rs3/main";

pub(crate) fn notice_text(local: &str, remote: &str) -> String {
	format!(
		"Update available: RAC-RS 3 v{local} to v{remote}\n\nTo update, open the RAC-RS Launcher and press the update button for Ratchet & Clank 3. \
		 The game is rebuilt on your PC, so it takes a while; your saves and settings are kept."
	)
}

#[cfg(target_os = "linux")]
pub(crate) fn start(root: std::path::PathBuf) {
	use rac_engine::update_notice::{self, Notice};
	update_notice::start(root, Notice { repo_raw: REPO_RAW, title: WINDOW_TITLE, text: notice_text });
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn start(_root: std::path::PathBuf) {}
