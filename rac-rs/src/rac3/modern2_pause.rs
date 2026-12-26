//! [PC] [b20 U] R&C3's Modern 2.0 pause root, pure builder (R&C2's `modern_pages.rs pause`): `pause_root::Facts` -> the engine
//! kit's `PageScreen` with the pause shell (label "PAUSED", the tab bar = the retail root rows in the game's own texts, the game's
//! cursor row selected) plus one PC tab, "PC OPTIONS", which opens the engine's PC Options page (every tab: Display, Graphics,
//! Camera, Controls, Game, Mods). The hint bar shows Select, Back and the PC Options key (Square / Backspace). The skin (2.0 / 1.0)
//! is the engine's (modern2_style.rs `sync`). Words where the game's text is not found are PC words (R&C2's five languages).
use crate::pause_root::Facts;
use rac_engine::ui::kit::data::{Hint, HintKind};
use rac_engine::ui::kit::page::{MenuButton, PageScreen};
use rac_engine::ui::kit::roots;
pub use roots::{Look, BACK, SELECT, PC_OPTIONS};
use rac_engine::ui::T5;

/// PC words for the retail root rows by text id (used only when the game's text table is not found) [C ids, rac3/pause_root.rs].
pub fn pc_word(id: u32, lang: usize) -> String {
	let t: T5 = match id {
		0x1663 => ["End Challenge", "Fin du défi", "Herausforderung beenden", "Terminar desafío", "Termina sfida"],
		0x174 => ["Missions", "Missions", "Missionen", "Misiones", "Missioni"],
		0x102 => ["Weapons", "Armes", "Waffen", "Armas", "Armi"],
		0x103 => ["Gadgets", "Gadgets", "Gadgets", "Artilugios", "Gadget"],
		0x104 => ["Quick Select", "S\u{e9}lection rapide", "Schnellwahl", "Selecci\u{f3}n r\u{e1}pida", "Selezione rapida"],
		0x105 => ["Items", "Objets", "Gegenst\u{e4}nde", "Objetos", "Oggetti"],
		0x107 => ["Options", "Options", "Optionen", "Opciones", "Opzioni"],
		0x106 => ["Help", "Aide", "Hilfe", "Ayuda", "Aiuto"],
		0x522 => ["Special", "Sp\u{e9}cial", "Spezial", "Especial", "Speciale"],
		_ => return format!("#{id:x}"),
	};
	t[lang.min(4)].to_string()
}

use rac_engine::ui::kit::pause_tabs::{self, Extra};

// Keep the same tabs and header across every branch. The current row index
// changes during a challenge, so select subpages by their text key.
pub fn branch(f: &Facts, look: Look, tab: u32, live: bool) -> PageScreen {
	let mut screen = page(f, look);
	for (b, r) in screen.menu.iter_mut().zip(&f.rows) {
		b.selected = r.text == tab;
		b.live &= live;
	}
	for b in screen.menu.iter_mut().skip(f.rows.len()) {
		b.selected = false;
		b.live &= live;
	}
	screen
}

pub(crate) fn game_rows(f: &Facts, look: Look) -> Vec<MenuButton> {
	f
		.rows
		.iter()
		.enumerate()
		.map(|(i, r)| MenuButton { text: f.texts.get(i).cloned().flatten().unwrap_or_else(|| pc_word(r.text, look.lang)), selected: i == f.cur, live: r.live })
		.collect()
}

/// The pause root page. Only the native cursor can point past the game's rows.
pub fn page(f: &Facts, look: Look) -> PageScreen {
	let w = |t: &T5| t[look.lang.min(4)].to_string();
	let mut menu = game_rows(f, look);
	pause_tabs::append(&mut menu, look.lang, Extra::at(f.cur, f.rows.len()), true);
	menu[Extra::Achievements.index(f.rows.len())].live = crate::ach::enabled();
	let site = f.site.as_deref().or_else(||crate::planets::name(f.level)).unwrap_or_default();
	let mut screen = look.pause(menu, roots::header(look.lang, site.to_owned(), f.bolts));
	screen.hints.push(Hint { kind: HintKind::Reset, text: w(&PC_OPTIONS) });
	screen
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::pause_root::Row;

	fn facts() -> Facts {
		let ids = [0x174, 0x102, 0x103, 0x104, 0x105, 0x107, 0x106, 0x522];
		Facts { cur: 5, rows: ids.iter().map(|&text| Row { text, live: text != 0x522 }).collect(), texts: ids.iter().map(|&i| (i == 0x102).then(|| "WEAPONS".to_string())).collect(), level: 1, site: None, bolts: 18884 }
	}

	#[test]
	fn the_root_rows_then_the_pc_tab() {
		let f = facts();
		let p = page(&f, Look::default());
		assert_eq!(p.menu.len(), 10);
		assert_eq!(p.menu[1].text, "WEAPONS", "the game's own text");
		assert_eq!(p.menu[0].text, "Missions", "PC word where the game's text is missing");
		assert!(p.menu[5].selected && p.menu.iter().filter(|m| m.selected).count() == 1);
		assert_eq!(p.menu[Extra::Pc.index(f.rows.len())].text, "PC Options");
		assert!(!p.menu[7].live, "a row retail disables stays inert");
		let header = p.shell.as_ref().unwrap();
		assert_eq!((&*header.site, &*header.bolts), ("Veldin", "18884"));
		let mut challenge = f.clone();
		challenge.rows.insert(0, Row { text: 0x1663, live: true });
		challenge.texts.insert(0, None);
		let child = branch(&challenge, Look::default(), 0x107, true);
		assert!(child.menu[6].selected);
		assert_eq!(child.menu[0].text, "End Challenge");
		assert!(p.hints.iter().any(|h| h.kind == HintKind::Reset));
		let mut f = f;
		f.cur = Extra::Pc.index(f.rows.len());
		let p = page(&f, Look::default());
		assert_eq!(p.menu.last().unwrap().text, "Achievements");
		assert!(p.menu[Extra::Pc.index(f.rows.len())].selected && !p.menu[5].selected);
	}

	#[test]
	fn the_page_lays_out_in_both_skins() {
		use rac_engine::ui::font::FontMeasure;
		use rac_engine::ui::kit::page_draw;
		use rac_engine::ui::skin::{scoped, Skin};
		for s in [Skin::V1, Skin::V2] {
			let (l, prims) = scoped(s, || page_draw::frame(&page(&facts(), Look::default()), &FontMeasure));
			assert!(!prims.is_empty(), "{s:?}");
			let _ = l;
		}
	}
}
