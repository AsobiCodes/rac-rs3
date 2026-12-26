//! [PC] [b28 P2i] The Modern 2.0 Moves and Skill Points pages, pure builder (shell and tabs are the Options list's; facts from
//! modern2_sp.rs): a column of up to 6 name cards (the selected one lit; Moves scrolls to keep it in view), a header line
//! ("n / 14" or the planet and the points) and the side panel with the selected name and (Moves) the game's description.
use crate::modern2_grid_page::{wrap, Built};
use crate::modern2_optlist_page::word;
use crate::modern2_pause::{self, Look};
use crate::modern2_sp::{Facts, Kind};
use crate::pause_root::Facts as Root;
use rac_engine::ui::kit::skin2 as k;
use rac_engine::ui::kit::skin2::{col, grid};
use rac_engine::ui::prim::{Align, FontRole, Prim, Rect};
use rac_engine::ui::T5;

pub const MOVES: T5 = ["Moves", "Mouvements", "Man\u{f6}ver", "Movimientos", "Mosse"];
const CARD_H: f32 = 54.0;
const CARD_GAP: f32 = 8.0;
pub const SKILLS: T5 = ["Skill Points", "Points d'adresse", "Fertigkeitspunkte", "Puntos de habilidad", "Punti abilit\u{e0}"];
pub const SHOWN: usize = 6;
pub const CINEMA: T5 = ["Cinematics", "Cin\u{e9}matiques", "Zwischensequenzen", "Cinem\u{e1}ticas", "Filmati"];
pub const MOVIES_T: T5 = ["Movies", "Films", "Filme", "Pel\u{ed}culas", "Filmati"];
pub const SKINS: T5 = ["Skins", "Skins", "Skins", "Skins", "Skin"];
pub const CHEATS: T5 = ["Cheats", "Cheats", "Cheats", "Trucos", "Trucchi"];
pub const LOG: T5 = ["Help Log", "Journal d'aide", "Hilfeprotokoll", "Registro de ayuda", "Registro aiuti"];
pub const UNKNOWN: T5 = ["Unknown", "Inconnu", "Unbekannt", "Desconocido", "Sconosciuto"];
/// Keep the selected row in view, including when a page opens mid-list.
pub fn top_of(cur: usize, n: usize) -> usize {
	cur.saturating_sub(2).min(n.saturating_sub(SHOWN))
}

/// The rect of card slot `i` (0 = the top one).
pub fn card(i: usize) -> Rect {
	let a = grid::GRID_AREA;
	Rect::new(a.x, grid::SECTION_Y + 34.0 + (CARD_H + CARD_GAP) * i as f32, a.w, CARD_H)
}

fn cards(out: &mut Vec<Prim>, f: &Facts, top: usize) {
	for (slot, (i, name)) in f.names.iter().enumerate().skip(top).take(SHOWN).enumerate() {
		let r = card(slot);
		let on = i == f.cur;
		k::boxed(out, r, if on { k::Look::Selected } else { k::Look::Dim });
		if on {
			k::marker(out, r.x + 18.0, r.cy());
		}
		let colr = if on { col::GOLD_LIGHT } else { col::BODY };
		let right = match f.kind {
			Kind::Cheats | Kind::Skills => f.extra.get(i).cloned().unwrap_or_default(),
			_ => String::new(),
		};
		let nw = if right.is_empty() { r.w - 70.0 } else { r.w * 0.6 - 40.0 };
		k::text(out, r.x + 40.0, r.cy(), FontRole::SemiBold, 20.0, colr, Align::Left, nw, 0.0, name);
		if !right.is_empty() {
			k::text(out, r.x + r.w - 20.0, r.cy(), FontRole::Regular, 15.0, if on { col::GOLD } else { col::BODY }, Align::Right, r.w * 0.4 - 30.0, 0.0, &right);
		}
	}
}

pub fn skin_rect() -> Rect {
	let s = grid::SIDE_PANEL;
	Rect::new(s.x + 42.0, s.y + 30.0, s.w - 84.0, 224.0)
}

fn skin_side(out: &mut Vec<Prim>, f: &Facts, name: &str, ready: bool) {
	let s = grid::SIDE_PANEL;
	let (x, w) = (s.x+40., s.w-80.);
	let r = skin_rect();
	if ready {
		rac_engine::vendor_page::around_preview(out, r, |out| k::side_panel(out, s));
	} else {
		k::side_panel(out, s);
	}
	let y = if ready { r.bottom()+26. } else { s.y+54. };
	k::text(out, x, y, FontRole::Condensed, 25., col::GOLD, Align::Left, w, 0.02, name);
	k::fade_line(out, x, x+w, y+17.);
	for (i,line) in wrap(&f.desc, 42).iter().take(4).enumerate() {
		k::text(out,x,y+38.+19.*i as f32,FontRole::Regular,15.,col::BODY,Align::Left,w,0.,line);
	}
	if let Some(price) = f.price.filter(|_| !f.currency.is_empty()) {
		let cost = format!("{}  {}", price, f.currency);
		k::text(out,x+w,s.bottom()-40.,FontRole::SemiBold,18.,col::GOLD_LIGHT,Align::Right,w,0.,&cost);
	}
}

/// [b74 QB] G3: the Skill Points page's "not earned" picture (retail: a big "?" with four small ones round it, white-blue on its own
/// art) drawn in the art box at (x, top, w x 120) as the 2.0 skin's gold glyphs: the big one in the middle, the small ones faded.
fn unknown_art(out: &mut Vec<Prim>, x: f32, top: f32, w: f32) {
	let faded = rac_engine::ui::prim::Rgba::rgba(255, 215, 104, 0.5);
	for (dx, dy, px) in [(-0.30, -26.0, 30.0), (0.30, -30.0, 26.0), (-0.22, 22.0, 24.0), (0.25, 20.0, 30.0)] {
		k::text(out, x + w * (0.5 + dx), top + 58. + dy, FontRole::Condensed, px, faded, Align::Center, 60., 0., "?");
	}
	k::text(out, x + w / 2., top + 52., FontRole::Condensed, 72., col::GOLD_LIGHT, Align::Center, 80., 0., "?");
}

fn side(out: &mut Vec<Prim>, f: &Facts, lang: usize, ready: bool) {
	let Some(name) = f.names.get(f.cur) else { return };
	if f.kind == Kind::Skins { return skin_side(out, f, name, ready); }
	let s = grid::SIDE_PANEL;
	k::side_panel(out, s);
	let (x, w) = (s.x + 40.0, s.w - 80.0);
	// Skill Points: the retail page shows "UNKNOWN" and a question-mark picture for a point not yet earned (every one at 0 points).
	let locked = f.kind == Kind::Skills && f.locked.get(f.cur).copied().unwrap_or(true);
	if f.kind == Kind::Log {
		let lines = wrap(&f.desc, 34);
		for (i, line) in lines.iter().take(14).enumerate() {
			k::text(out, x, s.y + 50.0 + 26.0 * i as f32, FontRole::Regular, 18.0, col::BODY, Align::Left, w, 0.0, line);
		}
		return;
	}
	let y = if f.kind == Kind::Skills {
		k::art_box(out, Rect::new(x, s.y + 34., w, 120.));
		if locked {
			// [b74 QB] G3: the retail page's question-mark picture (one big "?" among small ones) in the art box, the word under it.
			unknown_art(out, x, s.y + 34., w);
			k::text(out, x+w/2., s.y+138., FontRole::Condensed, 20., col::GOLD_LIGHT, Align::Center, w-32., 0.04, &f.pal_unknown.clone().unwrap_or_else(|| word(&UNKNOWN, lang)).to_uppercase());
		} else {
			k::text(out, x+w/2., s.y+94., FontRole::Condensed, 32., col::GOLD_LIGHT, Align::Center, w-32., 0.04, &f.points);
		}
		s.y+190.
	} else { s.y+54. };
	k::text(out, x, y, FontRole::Condensed, 26.0, col::GOLD, Align::Left, w, 0.02, name);
	k::fade_line(out, x, x + w, y+16.);
	let lines = if f.kind == Kind::Skills && !f.planet.is_empty() { vec![f.planet.clone()] } else { Vec::new() };
	for (i, line) in lines.iter().chain(wrap(&f.desc, 40).iter()).take(10).enumerate() {
		k::text(out, x, y + 44.0 + 22.0 * i as f32, FontRole::Regular, 15.0, col::BODY, Align::Left, w, 0.0, line);
	}
}

pub fn page(root: &Root, f: &Facts, look: Look, ready: bool) -> Built {
	let lang = look.lang;
	let mut screen = modern2_pause::branch(root, look, f.kind.tab_id(), true);
	if let (Some(toggle), Some(back)) = (&f.pal_toggle, &f.pal_cancel) {
		// Cheats shares the compact page footer and its keyboard/pad hit boxes.
		// Change only the labels, keeping the inherited actions and PC shortcut.
		if let [pick, cancel, ..] = &mut screen.hints[..] {
			pick.text.clone_from(toggle);
			cancel.text.clone_from(back);
		}
	} else if !f.kind.click_picks() { screen.hints.remove(0); }
	let mut out = Vec::new();
	let count = format!("{} / {}", f.cur + 1, f.names.len());
	let (head, sub) = match f.kind {
		Kind::Moves => (word(&MOVES, lang).to_uppercase(), count),
		Kind::Skills => (word(&SKILLS, lang).to_uppercase(), f.points.clone()),
		Kind::Cinema => (word(&CINEMA, lang).to_uppercase(), String::new()),
		Kind::Movies => (word(&MOVIES_T, lang).to_uppercase(), String::new()),
		Kind::Skins => (word(&SKINS, lang).to_uppercase(), count),
		Kind::Cheats => (word(&CHEATS, lang).to_uppercase(), String::new()),
		Kind::Log => (word(&LOG, lang).to_uppercase(), count),
	};
	let head = f.pal_title.clone().unwrap_or(head);
	k::section_m(&mut out, &rac_engine::ui::font::FontMeasure, grid::GRID_AREA.x, grid::SECTION_Y, grid::GRID_AREA.w, &head, &sub);
	cards(&mut out, f, top_of(f.cur, f.names.len()));
	if !matches!(f.kind, Kind::Cheats | Kind::Movies) {
		side(&mut out, f, lang, ready);
	}
	Built { screen, prims: out, owned: Vec::new(), cells: Vec::new() }
}

#[cfg(test)]
mod tests {
	use super::*;

	fn facts(kind: Kind, cur: usize, n: usize) -> Facts {
		Facts { kind, cur, names: (0..n).map(|i| format!("Move {i}")).collect(), desc: "Jump toward one wall using [Cross].".into(), points: "0 / 30 POINTS".into(), locked: vec![true; n], ..Default::default() }
	}

	#[test]
	fn the_window_keeps_the_selection_in_view_and_cards_fit() {
		assert_eq!(top_of(0, 14), 0);
		assert_eq!(top_of(7, 14), 5);
		assert_eq!(top_of(13, 14), 8);
		assert_eq!(top_of(3, 4), 0);
		assert!(card(SHOWN - 1).bottom() < 660.0);
	}

	#[test]
	fn skin_panel_clips_the_ready_model_and_keeps_fallback_readable() {
		let mut f = facts(Kind::Skins, 0, 8);
		f.model = Some(0x7000);
		let r = skin_rect();
		for ready in [true, false] {
			let mut prims = Vec::new();
			side(&mut prims, &f, 0, ready);
			let clips: Vec<_> = prims.iter().filter_map(|p| match p {
				Prim::ClipPush { rect, .. } => Some(rect),
				_ => None,
			}).collect();
			assert_eq!(clips.len(), if ready { 4 } else { 0 });
			assert!(clips.iter().all(|c| c.right() <= r.x || c.x >= r.right() || c.bottom() <= r.y || c.y >= r.bottom()));
			assert!(prims.iter().any(|p| matches!(p, Prim::Text(_))));
		}
	}

	#[test]
	fn both_pages_build_and_light_their_tab() {
		let root = Root { rows: vec![crate::pause_root::Row { text: 0x106, live: true }], ..Default::default() };
		for f in [facts(Kind::Moves, 9, 14), facts(Kind::Skills, 2, 30), facts(Kind::Cheats, 1, 7), facts(Kind::Log, 3, 12), facts(Kind::Skins, 0, 8)] {
			let b = page(&root, &f, Look::default(), false);
			assert!(b.prims.len() > 12);
			assert_eq!(b.screen.menu[0].selected, f.kind.tab_id() == 0x106);
		}
	}
}
