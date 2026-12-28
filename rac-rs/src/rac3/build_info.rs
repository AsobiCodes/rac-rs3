//! [PC] [b28 P7] The build number (R&C1's version in the window title, its first log line).

pub const BUILD: u32 = 172;

/// [P84 INSTALL] The public exe's title: the game's name and the version of the installed `VERSION` file, none of our own words.
fn public(version: Option<&str>) -> String {
	match version.map(str::trim).filter(|v| !v.is_empty() && v.len() < 16) {
		Some(v) => format!("RAC-RS 3 v{v}"),
		None => "RAC-RS 3".into(),
	}
}

/// The window title for `base` ("Ratchet & Clank 3 (RAC-RS ...)"): the build number after the closing bracket.
pub fn titled(base: &str) -> String {
	if cfg!(feature = "split") {
		return public(rac_engine::install_root().ok().and_then(|r| std::fs::read_to_string(r.join("VERSION")).ok()).as_deref());
	}
	format!("{base} build {BUILD} | RAC-Pack | Phoenix P91")
}

/// The first log line of a run.
pub fn log_line() -> String {
	format!("rac3-play: Ratchet & Clank 3 (RAC-RS) build {BUILD} | RAC-Pack | Phoenix P91")
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_public_title_has_only_name_and_version() {
		assert_eq!(public(Some("0.1.0\r\n")), "RAC-RS 3 v0.1.0");
		assert_eq!(public(None), "RAC-RS 3");
	}

	#[cfg(not(feature = "split"))]
	#[test]
	fn title_and_log_name_the_build() {
		assert_eq!(titled("Ratchet & Clank 3 (RAC-RS, PS2 picture)"), format!("Ratchet & Clank 3 (RAC-RS, PS2 picture) build {BUILD} | RAC-Pack | Phoenix P91"));
		assert!(log_line().contains(&format!("build {BUILD} | RAC-Pack | Phoenix P91")));
	}
}
