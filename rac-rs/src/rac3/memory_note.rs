//! [PC] [P88 MEMORY] What the player sees of the graphics card's memory (engine vram.rs, no retail counterpart): the menu row "Scenery texture size"
//! with what Auto took, and one short line on the screen when even the smallest size did not fit and the slow renderer draws the level.
use std::sync::Mutex;
use std::time::{Duration, Instant};

const SHOWN: Duration = Duration::from_secs(12);
static NOTE: Mutex<Option<Instant>> = Mutex::new(None);

/// Before a level goes into the renderer: the row's choice.
pub(crate) fn want() {
	rac_engine::vram::want(match crate::options::extra("p30pages").as_deref() {
		Some("high") => Some(0),
		Some("medium") => Some(2),
		Some("low") => Some(4),
		_ => None,
	});
}

/// The menu shows what Auto chose for the level that is in ("Auto (Medium)").
pub(crate) fn label() {
	use crate::opt_rows_light::{HIGH, LOW, MEDIUM};
	let size = match rac_engine::vram::step() {
		0 => HIGH,
		1 | 2 => MEDIUM,
		_ => LOW,
	}[crate::l10n::lang().min(4)];
	if rac_engine::vram::wanted().is_none() {
		rac_engine::ui::live::set("p30pages", 0, format!("Auto ({size})"));
	}
}

/// Every redraw, after the frame meter.
pub(crate) fn draw(hud: &mut Vec<rac_engine::overlay::Quad>, w: f32, h: f32) {
	let Ok(mut n) = NOTE.lock() else { return };
	if rac_engine::vram::take_slow().is_some() {
		*n = Some(Instant::now());
	}
	if n.is_none_or(|t| t.elapsed() > SHOWN) {
		return;
	}
	let size = (h / 45.0).max(12.0);
	let lines = ["Not enough free graphics memory: this planet runs with the slow renderer.", "Close other programs, then load it again."];
	for (i, s) in lines.iter().enumerate() {
		let x = (w - rac_engine::overlay::text_width(s, size)) / 2.0;
		rac_engine::overlay::text(hud, s, x, h * 0.86 + i as f32 * size * 1.3, size, [1.0, 0.85, 0.4, 1.0]);
	}
}
