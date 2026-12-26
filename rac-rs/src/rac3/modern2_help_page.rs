//! [PC] [b23 P2] The Modern 2.0 Help and Special pages, pure builder (the shell and tabs are the Options list's; rows from modern2_help.rs).
use crate::modern2_help::{Facts, Kind};
use crate::modern2_optlist_page::word;
use crate::modern2_pause::{self, Look};
use crate::pause_root::Facts as Root;
use rac_engine::ui::kit::page::{PageRow, PageScreen, Panel};
use rac_engine::ui::T5;

/// Words of the other languages are PC words, not the game's own texts.
pub const HELP_ROWS: [T5; 2] = [
	["Help Log", "Journal d'aide", "Hilfe-Protokoll", "Registro de ayuda", "Registro aiuti"],
	["Moves", "Mouvements", "Man\u{f6}ver", "Movimientos", "Mosse"],
];
pub const SPECIAL_ROWS: [T5; 4] = [
	["Cheats", "Codes", "Cheats", "Trucos", "Trucchi"],
	["Skins", "Apparences", "Skins", "Aspectos", "Skin"],
	["Skill Points", "Points d'adresse", "Fertigkeitspunkte", "Puntos de habilidad", "Punti abilit\u{e0}"],
	["Cinematics", "Cin\u{e9}matiques", "Zwischensequenzen", "Cinem\u{e1}ticas", "Filmati"],
];

pub fn labels(kind: Kind) -> &'static [T5] {
	match kind {
		Kind::Help => &HELP_ROWS,
		Kind::Special => &SPECIAL_ROWS,
	}
}

pub fn page(root: &Root, f: &Facts, look: Look) -> PageScreen {
	let lang = look.lang;
	let screen = modern2_pause::branch(root, look, f.kind.tab_id(), true);
	let caption = screen.menu.iter().find(|m| m.selected).map(|m| m.text.clone()).unwrap_or_else(|| modern2_pause::pc_word(f.kind.tab_id(), lang));
	let rows = labels(f.kind).iter().enumerate().map(|(i, t)| PageRow { label: f.pal.as_ref().map_or_else(|| word(t, lang), |p| p.get(i).to_owned()), selected: i == f.cur, ..Default::default() }).collect();
	PageScreen { panel: Panel::Rows { caption, rows }, ..screen }
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_row_counts_match_the_retail_lists() {
		assert_eq!(labels(Kind::Help).len() as u32, Kind::Help.rows());
		assert_eq!(labels(Kind::Special).len() as u32, Kind::Special.rows());
	}

	#[test]
	fn the_cursor_row_is_selected_and_the_special_tab_is_picked() {
		let root = Root { rows: vec![crate::pause_root::Row { text: 0x522, live: true }], ..Default::default() };
		let s = page(&root, &Facts { kind: Kind::Special, cur: 2, pal: None }, Look::default());
		assert!(s.menu[0].selected);
		let Panel::Rows { rows, .. } = s.panel else { panic!() };
		assert_eq!(rows.iter().position(|r| r.selected), Some(2));
		assert_eq!(rows[2].label, "Skill Points");
	}
}
