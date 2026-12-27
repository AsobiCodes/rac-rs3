//! [PC] The options a new player starts with, by the memory of the graphics card. Until 0.6.2 everybody began with High: 8 GB cards were 95 %
//! full and ran at about 30 pictures a second. The rows are those of the menu's own presets. High keeps the
//! start file as it is. Who already plays gets the graphics rows set anew ONCE (`again`), everything else in the file stays.
use rac_engine::pcopts::PcOptions;

/// 0 Low, 1 Medium, 2 High. In MB as DXGI says it: a card sold with 8 GB has about 8 000, one with 16 GB about 16 000.
/// High needs a fast card too (`rac_engine::vram::card_class`): an RTX 3060 with 12 GB is not one, an RTX 5070 with 12 GB is. DLSS / FSR shrinks the picture
/// by the same class then. A card with 20 GB and more that is not known by name is a fast one.
fn tier(mb: u64, class: u8) -> usize {
	match mb {
		20_000.. => 2,
		11_000.. if class > 1 => 2,
		7_000.. => 1,
		_ => 0,
	}
}

/// `RAC3_FIRST_TIER=0..2`: as if the card had asked for it (tests).
fn asked() -> Option<usize> {
	let told = std::env::var("RAC3_FIRST_TIER").ok().and_then(|v| v.parse::<usize>().ok()).filter(|t| *t < 3);
	let mb = rac_engine::vram::card_memory_mb();
	let t = told.or_else(|| mb.map(|m| tier(m, rac_engine::vram::card_class())))?;
	eprintln!("first start: graphics card with {} MB, preset {}", mb.unwrap_or(0), ["Low", "Medium", "High"][t]);
	Some(t)
}

/// The start file's text for a new player.
fn text(first: &str) -> String {
	match asked() {
		Some(t) if t < 2 => with(first, t),
		_ => first.to_owned(),
	}
}

/// In the options file itself, so each of the launcher's profiles is fitted at its own first start: the graphics rows were chosen for a card.
const DONE: &str = "graphics_fitted";
const KEPT: &str = "pc_options.before_0.6.3.txt";

/// Before anything reads the options file: the text a missing one starts with; a file from before 0.6.3 gets its graphics rows set anew.
pub(crate) fn start(player: &std::path::Path, first: &str) -> String {
	let file = player.join("pc_options.txt");
	// A profile the launcher has just made holds the version alone: that is a new player too. A damaged file is its last copy (`pcopts_keep`).
	let Some(old) = rac_engine::pcopts::good_text(&file) else { return marked(&text(first)) };
	if PcOptions::parse_for(&old, true).extra_get(DONE).is_some() {
		return marked(first);
	}
	let Some(t) = asked() else { return marked(first) };
	let write = || -> std::io::Result<()> {
		let kept = player.join(KEPT);
		if !kept.exists() { std::fs::write(&kept, &old)?; } // the oldest one is the player's own
		let next = player.join("pc_options.fitted.tmp");
		std::fs::write(&next, again(&old, t))?;
		std::fs::rename(&next, &file)
	};
	match write() {
		Ok(()) => eprintln!("PC options: the graphics rows were set anew for this card, the file of before is {KEPT}"),
		Err(e) => eprintln!("PC options: the graphics rows could not be set anew ({e})"),
	}
	marked(first)
}

fn marked(text: &str) -> String {
	let line = format!("{DONE}=1");
	if text.lines().any(|l| l.trim() == line) { text.to_owned() } else { format!("{}\n{line}\n", text.trim_end()) }
}

/// The player's file with the preset's rows; frame generation stays the player's.
fn again(old: &str, tier: usize) -> String {
	let mut o = PcOptions::parse_for(old, true); // this game's own camera and mouse speed stay (pack_bind.rs)
	let gen_ = o.extra_get("framegen").map(str::to_owned);
	crate::modern_menu::native::set(&mut o, tier);
	o.extra_set("upscale_q", Some("auto".to_owned()));
	o.extra_set("framegen", gen_);
	o.extra_set(DONE, Some("1".to_owned()));
	o.renderer = None; // R&C3 draws with Vulkan alone
	o.to_text()
}

fn with(first: &str, tier: usize) -> String {
	let mut o = PcOptions::parse(first);
	let auto = o.extra_get("upscale_q").map(str::to_owned);
	crate::modern_menu::native::set(&mut o, tier);
	// how far DLSS / FSR shrink the picture stays `auto`: viewer/upscale/first_choice.rs knows the card's name and the window
	o.extra_set("upscale_q", auto);
	o.to_text()
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn cards() {
		assert_eq!([(5_996, 1), (8_018, 2), (10_053, 2), (11_994, 1), (11_994, 2), (15_991, 1), (15_991, 3), (24_142, 1)].map(|(m, c)| tier(m, c)), [0, 1, 1, 1, 2, 1, 2, 2]);
	}

	#[test]
	fn a_player_s_file_is_fitted_once() {
		let d = std::env::temp_dir().join(format!("rc3_fit_{}", std::process::id()));
		std::fs::create_dir_all(&d).unwrap();
		let (f, old) = (d.join("pc_options.txt"), "version=1\nmenustyle=modern2\nupscaler=dlss\nupscale_q=native\nframegen=dlss2\np30rt=off\nmusic=3\ncamera=static\nmousespeed=300\n");
		std::fs::write(&f, old).unwrap();
		let t = again(old, 1);
		for l in ["menustyle=modern2", "upscaler=auto", "upscale_q=auto", "framegen=dlss2", "p30rt=on", "p30tier=medium", "camera=static", "mousespeed=300", "graphics_fitted=1"] {
			assert!(t.lines().any(|x| x.trim() == l), "{l} is not in {t}");
		}
		std::fs::write(&f, "version=1\n").unwrap();
		let new = start(&d, crate::install_start::FIRST);
		assert!(new.contains("menustyle=modern3") && new.contains("graphics_fitted=1"), "the launcher's new profile gets the start file");
		let mine = format!("{old}graphics_fitted=1\n");
		std::fs::write(&f, &mine).unwrap();
		start(&d, crate::install_start::FIRST);
		assert_eq!(std::fs::read_to_string(&f).unwrap(), mine, "a second time changes nothing");
		// A damaged file: the last good copy is fitted, not the broken text.
		std::fs::write(d.join("pc_options.txt.bak"), old).unwrap();
		std::fs::write(&f, b"version=1\nlang=\0\n").unwrap();
		start(&d, crate::install_start::FIRST);
		assert!(std::fs::read_to_string(&f).unwrap().contains("camera=static"), "the copy is used");
		let _ = std::fs::remove_dir_all(&d);
	}

	#[test]
	fn medium_and_low_are_the_menus_presets() {
		for (t, name) in [(0, "low"), (1, "medium")] {
			let s = with(crate::install_start::FIRST, t);
			assert!(s.lines().any(|l| l.trim() == format!("p30tier={name}")), "{s}");
			assert!(s.lines().any(|l| l.trim() == "upscale_q=auto") && s.lines().any(|l| l.trim() == "upscaler=auto"), "{s}");
			assert!(s.lines().any(|l| l.trim() == "menustyle=modern3"), "the rest of the start file stays");
		}
	}
}
