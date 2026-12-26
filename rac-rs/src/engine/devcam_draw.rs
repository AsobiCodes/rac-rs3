//! [PC] [b73 D] Debug mode's on-screen part (window pixels), game-neutral: R&C1's devtools `draw` (readout line top left, the help
//! line at the bottom while flying, the notice panel after Debug mode goes On, the planet list in the middle). The pack hands in its
//! facts, its notice lines (the first is the heading, the last two the warning in red), its help line and its planet names.
use crate::devcam::{self, Facts};
use crate::overlay::{rect, text, text_width, Quad};

/// The pack's texts (the overlay font has capitals only).
pub struct Page<'a> {
	pub notice: &'a [&'a str],
	pub help: &'a str,
	/// The list's heading and help line, and its rows (planet names; `here` = the row of the level the game is on).
	pub list_title: &'a str,
	pub list_help: &'a str,
	pub rows: &'a [String],
	pub here: Option<usize>,
}

/// R&C1's list help line (the keys `devcam::key` takes while the list is open).
pub const LIST_HELP: &str = "UP/DOWN PGUP/PGDN PICK - ENTER WARP - ESC CLOSE";

fn draw_notice(out: &mut Vec<Quad>, lines: &[&str], k: f32, y0: f32) {
	let size = 13.0 * k;
	let lh = size * 1.45;
	let w = lines.iter().map(|l| text_width(l, size)).fold(0.0, f32::max) + 24.0 * k;
	rect(out, [6.0 * k, y0, w, lines.len() as f32 * lh + 12.0 * k], [0.0, 0.0, 0.0, 0.75]);
	for (i, l) in lines.iter().enumerate() {
		let colour = if i == 0 { [1.0, 0.8, 0.3, 1.0] } else if i + 2 >= lines.len() { [1.0, 0.55, 0.45, 1.0] } else { [0.92, 0.92, 0.92, 1.0] };
		text(out, l, 12.0 * k, y0 + 6.0 * k + i as f32 * lh, size, colour);
	}
}

/// Draws what is up (nothing with Debug mode off or while the test feed holds the camera: clean pictures).
pub fn draw(out: &mut Vec<Quad>, w: f32, h: f32, facts: &Facts, page: &Page) {
	let Some(up) = devcam::shown() else { return };
	let k = (h / 720.0).max(0.6);
	let size = 16.0 * k;
	if up.notice && page.notice.len() > 2 {
		draw_notice(out, page.notice, k, 8.0 * k + size + 12.0 * k);
	}
	if up.line {
		let line = devcam::readout(facts);
		rect(out, [6.0 * k, 6.0 * k, text_width(&line, size) + 12.0 * k, size + 8.0 * k], [0.0, 0.0, 0.0, 0.55]);
		text(out, &line, 12.0 * k, 10.0 * k, size, [1.0, 1.0, 0.6, 1.0]);
	}
	if up.help {
		let hs = size * 0.75;
		rect(out, [6.0 * k, h - 16.0 * k - hs, text_width(page.help, hs) + 12.0 * k, hs + 8.0 * k], [0.0, 0.0, 0.0, 0.45]);
		text(out, page.help, 12.0 * k, h - 12.0 * k - hs, hs, [0.85, 0.85, 0.85, 1.0]);
	}
	let Some(row) = up.pick else { return };
	let n = page.rows.len();
	if n == 0 {
		return;
	}
	let line_h = size * 1.35;
	// Long lists (R&C3: 34 planets) run in two columns when they do not fit the window.
	let fit = (((h - 24.0 * k) / line_h).floor() as usize).saturating_sub(3).max(4);
	let cols = n.div_ceil(fit).clamp(1, 3);
	let per = n.div_ceil(cols);
	let col_w = page.rows.iter().map(|r| text_width(&format!("00  {r}  (HERE)"), size)).fold(0.0, f32::max) + 24.0 * k;
	let pw = (col_w * cols as f32).max(text_width(page.list_help, size * 0.8).max(text_width(page.list_title, size)) + 16.0 * k) + 16.0 * k;
	let ph = (per as f32 + 2.5) * line_h + 24.0 * k;
	let (x0, y0) = (((w - pw) / 2.0).max(4.0), ((h - ph) / 2.0).max(4.0));
	rect(out, [x0, y0, pw, ph], [0.0, 0.0, 0.0, 0.75]);
	text(out, page.list_title, x0 + 16.0 * k, y0 + 12.0 * k, size, [1.0, 0.8, 0.3, 1.0]);
	for (i, name) in page.rows.iter().enumerate() {
		let (c, r) = (i / per, i % per);
		let x = x0 + 8.0 * k + c as f32 * col_w;
		let y = y0 + 12.0 * k + (r as f32 + 1.4) * line_h;
		if i == row {
			rect(out, [x, y - 3.0 * k, col_w - 8.0 * k, line_h], [0.25, 0.45, 0.9, 0.8]);
		}
		let t = format!("{i:02}  {}{}", name.to_uppercase(), if page.here == Some(i) { "  (HERE)" } else { "" });
		text(out, &t, x + 8.0 * k, y, size, if i == row { [1.0, 1.0, 1.0, 1.0] } else { [0.8, 0.8, 0.8, 1.0] });
	}
	text(out, page.list_help, x0 + 16.0 * k, y0 + 12.0 * k + (per as f32 + 1.6) * line_h, size * 0.8, [0.7, 0.7, 0.7, 1.0]);
}
