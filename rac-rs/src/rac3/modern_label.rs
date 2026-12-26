//! The native PC Options shortcut on the Classic Options page and Original
//! pause page. Match the rest of the menu's last active device.
use crate::modern2_pause::Look;
use rac_engine::input::kbm::{self, Input, Mouse};
use rac_engine::ui::font::FontMeasure;
use rac_engine::ui::kit::{pause_tabs, skin2, text, Scale};
use rac_engine::ui::prim::{Align, FontRole, Prim, Rect, Rgba, Symbol, TextRun};
use rac_engine::ui::Device;

/// Vertical centre of the hint bar as a fraction of the window height. [b17 F, tour 16] Was 0.868 [I], which put the entry ABOVE the
/// bar.
pub const HINT_Y: f32 = 0.931;
/// Text height as a fraction of the window height.
const TEXT_H: f32 = 0.028;
/// Match the middle footer cell, independent of binding width or device.
/// A mouse move can change the prompt between drawing and clicking it.
pub fn hit_rect(win: (u32, u32)) -> Rect {
	let (w, h) = (win.0.max(1) as f32, win.1.max(1) as f32);
	Rect::new(0.31 * w, (HINT_Y - TEXT_H) * h, 0.38 * w, 2.0 * TEXT_H * h)
}

/// Window pixel `(x, y)` is on the entry.
pub fn hit(win: (u32, u32), x: f32, y: f32) -> bool {
	let r = hit_rect(win);
	x >= r.x && x < r.right() && y >= r.y && y < r.bottom()
}

/// The Options list reads the player's own bindings. On the Original
/// pause root a menu key can shadow either slot. Clicking always works.
/// The key that presses Square: the Menu layer's own on a menu screen, else the play key. [b159 CONTROLS2]
fn shortcut(menu_layer: bool) -> String {
	let square = crate::modern_open::SQUARE;
	let play = || kbm::key_name(square, kbm::play().sit, false);
	let key = if menu_layer { kbm::prompt::menu_key_name(square).or_else(play) } else { play() };
	key.unwrap_or_else(|| kbm::names::short_name(Input::Mouse(Mouse::Left)))
}

pub fn prims(win: (u32, u32), look: Look) -> Vec<Prim> {
	let key = (look.device == Device::Keyboard)
		.then(|| shortcut(!crate::modern_open::options_up()));
	entry(win, look, key.as_deref())
}

fn entry(win: (u32, u32), look: Look, key: Option<&str>) -> Vec<Prim> {
	let sc = Scale::fit(win.0, win.1);
	let box_px = hit_rect(win);
	let (x, y) = sc.to_design(box_px.cx(), box_px.cy());
	let label = text::upper(pause_tabs::PC_OPTIONS[look.lang.min(4)]);
	let role = FontRole::SemiBold;
	let track = 0.04;
	let mut px = box_px.h * 0.5 / sc.s;
	let mut lead = key.map_or(1.4 * px, |k| skin2::cap_w(&FontMeasure, k, 1.4 * px));
	let mut word = text::run_width(&FontMeasure, role, px, &label, track);
	let total = lead + 0.3 * px + word;
	let fit = (box_px.w * 0.96 / sc.s / total).min(1.0);
	px *= fit;
	lead *= fit;
	word *= fit;
	let left = x - total * fit * 0.5;
	let rect = Rect::new(left, y - 0.7 * px, lead, 1.4 * px);
	let mut out = Vec::with_capacity(3);
	if let Some(key) = key {
		skin2::cap_rect(&mut out, rect, key, false);
	} else {
		out.push(Prim::Glyph { rect, kind: look.glyphs.glyph(Symbol::Square), colour: Rgba::rgb(0xe48fc8) });
	}
	out.push(Prim::Text(TextRun {
		x: rect.right() + 0.3 * px, y, role, px, colour: Rgba::rgb(0xffffff),
		align: Align::Left, max_w: word + 0.5, track, text: label,
	}));
	out
}

#[cfg(test)]
mod tests {
	use super::*;
	use rac_engine::ui::{GlyphSet, prim::GlyphKind};
	use winit::keyboard::KeyCode;

	#[test]
	fn hit_centre_and_miss_corner() {
		for win in [(1920, 1080), (1280, 960), (3440, 1440)] {
			let cy = HINT_Y * win.1 as f32;
			assert!(hit(win, win.0 as f32 * 0.5, cy), "{win:?}");
			assert!(!hit(win, 5.0, 5.0));
			assert!(!hit(win, win.0 as f32 * 0.5, cy - 0.1 * win.1 as f32));
		}
	}

	#[test]
	fn prims_inside_the_hit_box() {
		let win = (1920, 1080);
		let sc = Scale::fit(win.0, win.1);
		let r = hit_rect(win);
		let p = entry(win, Look { device: Device::Pad, ..Look::default() }, None);
		assert_eq!(p.len(), 2);
		if let Prim::Glyph { rect, .. } = &p[0] {
			let w = sc.to_window(*rect);
			assert!(w.x >= r.x && w.right() <= r.right() + 0.5 && w.y >= r.y && w.bottom() <= r.bottom() + 0.5);
		} else {
			panic!("glyph first");
		}
	}

	/// [b17 F, tour 16] The entry sits inside the hint bar's middle box (rows 653..690 of 720 in the tour picture), not above it.
	#[test]
	fn entry_inside_the_hint_bar() {
		let r = hit_rect((1280, 720));
		assert!(r.y >= 645.0 && r.bottom() <= 697.0, "{r:?}");
		let mid = r.x + r.w * 0.5;
		assert!(r.x >= 395.0 && r.right() <= 887.0 && (mid - 640.0).abs() < 1.0, "inside the empty middle box: {r:?}");
	}

	#[test]
	fn glyph_by_style() {
		for (i, glyph) in [GlyphKind::Symbol(Symbol::Square), GlyphKind::Letter('X'), GlyphKind::Letter('Y')].into_iter().enumerate() {
			let look = Look { device: Device::Pad, glyphs: GlyphSet::from_index(i as u8), lang: 0 };
			let p = entry((2560, 1440), look, None);
			assert!(matches!(&p[0], Prim::Glyph { kind, .. } if *kind == glyph));
		}
	}

	#[test]
	fn keyboard_names_the_menu_layers_square_key() {
		kbm::ensure_table(&crate::kbm_table::TABLE);
		assert_eq!(shortcut(true), kbm::names::short_name(Input::Key(KeyCode::KeyR)));
	}

	#[test]
	fn keyboard_and_translated_label_fit_the_clickable_cell() {
		for win in [(640, 480), (1280, 720), (2560, 1440), (3440, 1440)] {
			let sc = Scale::fit(win.0, win.1);
			let cell = hit_rect(win);
			for lang in 0..5 {
				let look = Look { lang, ..Look::default() };
				for key in ["F", "Page Down", "Mouse 5"] {
					let p = entry(win, look, Some(key));
					assert!(matches!(&p[1], Prim::Text(t) if t.text == key));
					let Prim::RRect { rect, .. } = &p[0] else { panic!("missing keycap") };
					let cap = sc.to_window(*rect);
					assert!(cap.x >= cell.x && cap.y >= cell.y && cap.bottom() <= cell.bottom());
					let Prim::Text(t) = &p[2] else { panic!("missing PC Options") };
					assert_eq!(t.text, text::upper(pause_tabs::PC_OPTIONS[lang]));
					assert!(rect.right() < t.x && sc.ox + (t.x + t.max_w) * sc.s <= cell.right());
				}
			}
		}
	}
}
