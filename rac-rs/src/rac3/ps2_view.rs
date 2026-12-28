//! F1: the whole PS2 picture of the running game, and back. The game thread decides once a field (`field`); everything that asks for that
//! field (the console pipe, the held-back retail UI, the window) goes by its stamp, so no field is half ours and half the console's.
//! While it is on, the menu style in force is the game's own (`style`): under Modern 3.0 the retail UI lock (retail_ui.rs) turns away every
//! draw that is no known part of the world, and with it the console's own copy of the finished picture to the screen: a black window.
//! Off: one atomic load a field and per question; the console's world is not drawn then (vifs' overlay mode), as before.
//! `RAC3_EMU_FIELDS=60-64,90` (tests) turns it on for these fields of the run; captured fields among them are saved as the PS2 picture
//! fNNNNNN.png AND our picture of the same field nNNNNNN.png (our world alone, without the HUD and the console's effect layer).
use crate::modern2_style::Style;
use crate::native::{picture, Picture};
use crate::shared::Shared;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

const N: usize = 64;
/// By field: the console draws the whole picture of it.
static FULL: [AtomicU64; N] = [const { AtomicU64::new(0) }; N];
/// The field the game thread works on is one of them.
static ON: AtomicBool = AtomicBool::new(false);
/// The field of the last flip (0 = none yet).
static FLIP: AtomicU64 = AtomicU64::new(0);
/// Pictures the old side stays on the screen for: the console shows the buffer it drew a frame ago, still empty at the flip, and a menu
/// loads its letters first; the way back waits for the window to take the native HUD up again, at most this long.
const TO_PS2: u64 = 3;
const TO_PC: u64 = 8;

fn parse(v: &str) -> Vec<(u64, u64)> {
	v.split(',').filter_map(|p| {
		let (a, b) = p.trim().split_once('-').unwrap_or((p.trim(), p.trim()));
		Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
	}).collect()
}

fn feed() -> &'static [(u64, u64)] {
	static F: rac_engine::serve::PerOrder<Vec<(u64, u64)>> = rac_engine::serve::PerOrder::new();
	F.get_or_init(|| std::env::var("RAC3_EMU_FIELDS").map(|v| parse(&v)).unwrap_or_default())
}

/// The run's PS2 fields come from RAC3_EMU_FIELDS: the window draws our world beside them for the capture.
pub fn scripted() -> bool {
	!feed().is_empty()
}

/// Speed measurements (RAC_TUNE ps2_only=1): the window shows the PS2 picture alone, as after a real F1.
pub fn beside() -> bool {
	scripted() && rac_engine::devtune::f32("ps2_only", 0.0) < 0.5
}

/// Game thread, before anything of picture `pic` is produced: is it the console's whole picture?
pub fn field(shared: &Shared, pic: u64, ram: &[u8]) -> bool {
	if scripted() {
		shared.emu.store(feed().iter().any(|&(a, b)| (a..=b).contains(&rac_engine::serve::rel(pic))), Ordering::Relaxed);
	}
	// The seven projected slides share the existing field stamps and flip
	// holds. Explicit F1, scripted captures and split comparison stay in charge.
	let on = picture() == Picture::Native && (shared.emu.load(Ordering::Relaxed)
		|| (crate::ship_monitor::slides::active(ram) && !scripted() && !rac_engine::splitview::active()));
	// How finely the console's picture is drawn (engine gsfine): the row's say, in scripted runs only what RAC_TUNE ps2_scale says (0 = the row's).
	rac_engine::gsfine::choice::want(pic, (on || picture() == Picture::Gs) && (!scripted() || rac_engine::devtune::f32("ps2_scale", -1.0) >= 0.0));
	FULL[pic as usize % N].store(if on { pic } else { 0 }, Ordering::Release);
	if ON.swap(on, Ordering::Release) != on {
		FLIP.store(pic, Ordering::Relaxed);
		eprintln!("rac3: {} picture from field {pic}", if on { "PS2" } else { "PC" });
	}
	on
}

/// The test server's next save (serve.rs): no flip of the run before counts.
pub fn forget() {
	ON.store(false, Ordering::Release);
	FLIP.store(0, Ordering::Relaxed);
}

/// Game thread, right after `field`: picture `pic` is not finished yet, the one before it stays (`GsPipe::hold_picture`).
pub fn hold(pic: u64) -> bool {
	let from = FLIP.load(Ordering::Relaxed);
	if from == 0 { return false; }
	let n = pic.saturating_sub(from);
	if ON.load(Ordering::Relaxed) { return n < TO_PS2; }
	n == 0 || (n < TO_PC && crate::modern2_style::style() == Style::Modern3 && !crate::modern2_style::orbit())
}

/// The picture is the console's: nothing of the PC's own hints over it.
pub fn on() -> bool {
	ON.load(Ordering::Acquire)
}

/// Window: the shown picture `pic` is the console's whole one.
pub fn shown(pic: u64) -> bool {
	pic != 0 && FULL[pic as usize % N].load(Ordering::Acquire) == pic
}

/// The menu style in force while the console draws the picture: the game's own screens. A run in the PS2 picture alone
/// (RAC3_PICTURE=gs, the Picture row) keeps a chosen style, but not Modern 3.0, which has no retail UI under it.
pub fn style(chosen: Style) -> Style {
	if ON.load(Ordering::Acquire) || (chosen == Style::Modern3 && picture() == Picture::Gs) { Style::Original } else { chosen }
}

#[cfg(test)]
mod tests {
	#[test]
	fn fields_and_ranges() {
		assert_eq!(super::parse("60-64, 90,x,7-"), [(60, 64), (90, 90)]);
	}
}
