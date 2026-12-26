//! [PC] [b26 P2f] The Modern 2.0 Controls / Camera page, pure builder (rows from modern2_ctl.rs `Facts`: the retail page's own words; the
//! shell is the Options list's). Only the page caption and the hint word are PC words.
use crate::modern2_ctl::{Facts, MAX, SLIDER_ROW};
use crate::modern2_optlist_page::{word, OPTIONS_ID};
use crate::modern2_pause::{self, Look};
use crate::pause_root::Facts as Root;
use rac_engine::ui::kit::page::{PageRow, PageScreen, Panel};
use rac_engine::ui::T5;

pub const CAPTION: T5 = ["Controls / Camera", "Commandes / Cam\u{e9}ra", "Steuerung / Kamera", "Controles / C\u{e1}mara", "Comandi / Camera"];
pub const TOGGLE: T5 = ["Toggle", "Changer", "Wechseln", "Cambiar", "Cambia"];

/// The six rows, the cursor row selected.
pub fn rows(f: &Facts) -> Vec<PageRow> {
	(0..f.labels.len().min(6))
		.map(|i| {
			let slider = i == SLIDER_ROW;
			PageRow {
				label: f.labels[i].clone(),
				value: if slider { format!("{} %", f.speed.min(MAX)) } else { f.values.get(i).cloned().unwrap_or_default() },
				bar: slider.then(|| f.speed.min(MAX) as f32 / MAX as f32),
				selected: i == f.cur,
				..Default::default()
			}
		})
		.collect()
}

pub fn page(root: &Root, f: &Facts, look: Look) -> PageScreen {
	let lang = look.lang;
	let mut screen = modern2_pause::branch(root, look, OPTIONS_ID, true);
	screen.hints[0].text = word(&TOGGLE, lang);
	PageScreen { panel: Panel::Rows { caption: word(&CAPTION, lang), rows: rows(f) }, ..screen }
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn six_rows_the_slider_has_a_bar_and_the_cursor_row_is_selected() {
		let f = Facts { cur: 3, labels: (0..6).map(|i| format!("L{i}")).collect(), values: (0..6).map(|i| format!("V{i}")).collect(), speed: 50 };
		let r = rows(&f);
		assert_eq!(r.len(), 6);
		assert_eq!(r[3].bar, Some(0.5));
		assert_eq!(r[3].value, "50 %");
		assert_eq!((r[0].value.as_str(), r[0].bar), ("V0", None));
		assert_eq!(r.iter().position(|x| x.selected), Some(3));
	}
}
