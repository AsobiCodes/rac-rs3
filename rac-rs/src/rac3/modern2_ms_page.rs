//! [PC] [b26 P2f] The Modern 2.0 Missions page, pure builder (shell and tabs are the Options list's; facts from modern2_ms.rs): the
//! planet / place line, the mission list (current lit, earlier ones marked done) on the left, the picture box, title and description of
//! the current mission in the side panel. Texts are the game's own (language of the game); only "Current" / "Done" are PC words.
use crate::modern2_grid_page::Built;
use rac_engine::ui::{font::FontMeasure, kit::text::wrap};
use crate::modern2_ms::Facts;
use crate::modern2_optlist_page::word;
use crate::modern2_pause::{self, Look};
use crate::pause_root::Facts as Root;
use rac_engine::ui::kit::skin2 as k;
use rac_engine::ui::kit::skin2::{col, grid};
use rac_engine::ui::prim::{Align, FontRole, Prim, Rect, Rgba};
use rac_engine::ui::T5;

pub const TAB_ID: u32 = 0x174;
pub const CURRENT: T5 = ["Current", "En cours", "Aktuell", "Actual", "Attuale"];
pub const DONE: T5 = ["Done", "Termin\u{e9}e", "Erledigt", "Hecha", "Fatta"];
pub const NONE: T5 = ["No mission", "Aucune mission", "Keine Mission", "Sin misi\u{f3}n", "Nessuna missione"];
const OPEN: T5 = ["Available", "Disponible", "Verfügbar", "Disponible", "Disponibile"];
const CARD_H: f32 = 54.0;
const CARD_GAP: f32 = 8.0;

/// The rect of the mission card `i`.
pub fn card(i: usize) -> Rect {
	let a = grid::GRID_AREA;
	Rect::new(a.x, a.y + 101.0 + (CARD_H + CARD_GAP) * i as f32, a.w, CARD_H)
}

fn first(f: &Facts) -> usize {
	f.selected.saturating_sub(2).min(f.missions.len().saturating_sub(5))
}

pub fn hit(f: &Facts, x: f32, y: f32) -> Option<usize> {
	(first(f)..f.missions.len()).take(5).enumerate()
		.find_map(|(row,k)|card(row).contains(x,y).then_some(k))
}

fn cards(out: &mut Vec<Prim>, f: &Facts, lang: usize) {
	for (row, (i, m)) in f.missions.iter().enumerate().skip(first(f)).take(5).enumerate() {
		let r = card(row);
		let selected = i == f.selected;
		k::boxed(out, r, if selected { k::Look::Selected } else if m.done { k::Look::Dim } else { k::Look::Owned });
		if selected { k::marker(out, r.x + 18.0, r.cy()); }
		let chip = word(if m.done { &DONE } else if i == 0 { &CURRENT } else { &OPEN },lang);
		let c = if selected { col::GOLD_LIGHT } else if m.done { col::LABEL } else { col::BODY };
		k::text(out, r.x + 40.0, r.cy(), FontRole::SemiBold, 20.0, c, Align::Left, r.w - 190.0, 0.0, &m.title);
		k::text(out, r.right() - 18.0, r.cy(), FontRole::Condensed, 20.0, if selected { col::GOLD } else { col::LABEL }, Align::Right, 120.0, 0.0, &chip.to_uppercase());
	}
	if f.missions.len() > 5 {
		let r = card(4);
		let pos = format!("{} / {}", f.selected+1, f.missions.len());
		k::text(out, r.right(), r.bottom()+18.0, FontRole::Regular, 13.0, col::LABEL, Align::Right, 120.0, 0.0, &pos);
	}
}

fn side(out: &mut Vec<Prim>, f: &Facts, pic: Option<u32>) {
	let s = grid::SIDE_PANEL;
	k::side_panel(out, s);
	let (x, w) = (s.x + 40.0, s.w - 80.0);
	let art = Rect::new(x, s.y + 34.0, w, 160.0);
	k::art_box(out, art);
	if let Some(id) = pic {
		// The retail picture is 162 x 140: fit it inside the box, keeping its proportions.
		let h = art.h - 12.0;
		let pw = h * 1.8;
		out.push(Prim::Image { rect: Rect::new(art.cx() - pw * 0.5, art.y + 6.0, pw, h), id, radius: 0.0, tint: col::WHITE });
	}
	let Some(m) = f.missions.get(f.selected) else { return };
	k::text(out, x, s.y + 226.0, FontRole::Condensed, 26.0, col::GOLD, Align::Left, w, 0.02, &m.title);
	k::fade_line(out, x, x + w, s.y + 242.0);
	let (mut px, mut lines) = (15.0, Vec::new());
	for size in [15.0, 14.0, 13.0, 12.0] {
		px = size;
		lines = wrap(&FontMeasure, FontRole::Regular, px, &f.desc, w);
		if lines.len() as f32 * px * 1.3 <= 174.0 { break; }
	}
	let step = (174.0 / lines.len().max(1) as f32).min(px * 1.4);
	for (i, line) in lines.iter().enumerate() {
		k::text(out, x, s.y + 265.0 + step * i as f32, FontRole::Regular, px.min(step), col::BODY, Align::Left, w, 0.0, line);
	}
}

fn destination(out: &mut Vec<Prim>, f: &Facts, banner: Option<u32>) {
	let (place, planet) = f.place_parts();
	let a = grid::GRID_AREA;
	let Some(id) = banner else {
		let (label, right) = if planet.is_empty() { (&place, "") } else { (&planet, place.as_str()) };
		k::section_m(out, &FontMeasure, a.x, a.y + 43.0, a.w, label, right);
		return;
	};
	let r = Rect::new(a.x, a.y, a.w, 86.0);
	k::art_box(out,r);
	let inner = r.inset(4.0);
	out.push(Prim::Image { rect: inner, id, radius: 4.0, tint: col::WHITE });
	let x = inner.right() - 231.0;
	out.push(Prim::Chamfer {
		rect: Rect::new(x,inner.y,231.0,inner.h), cut: 9.0,
		top: Rgba::rgba(3,24,44,0.86), bottom: Rgba::rgba(3,18,33,0.96),
		border: None, glow: None,
	});
	let (title, sub) = if planet.is_empty() { (&place, "") } else { (&planet, place.as_str()) };
	let y = inner.cy() - if sub.is_empty() { 0.0 } else { 9.0 };
	k::text(out,x+18.0,y,FontRole::Condensed,25.0,col::WHITE,Align::Left,196.0,0.03,&title.to_uppercase());
	if !sub.is_empty() {
		k::text(out,x+18.0,y+23.0,FontRole::SemiBold,14.0,col::CYAN,Align::Left,196.0,0.0,sub);
	}
}

pub fn page(root: &Root, f: &Facts, look: Look, [pic, banner]: [Option<u32>; 2]) -> Built {
	let lang = look.lang;
	let mut screen = modern2_pause::branch(root, look, TAB_ID, true);
	screen.hints.remove(0);
	let mut out = Vec::new();
	destination(&mut out, f, banner);
	if f.missions.is_empty() && crate::pause_root::draw::enabled() && crate::modern2_ms::empty::draw(&mut out, f) {
		return Built { screen, prims: out, owned: Vec::new(), cells: Vec::new() };
	}
	if f.missions.is_empty() {
		k::text(&mut out, grid::GRID_AREA.x + 20.0, card(0).cy(), FontRole::Regular, 18.0, col::LABEL, Align::Left, 400.0, 0.0, &word(&NONE, lang));
	}
	cards(&mut out, f, lang);
    side(&mut out, f, pic);
    if crate::pause_root::draw::enabled() && f.completed_text {
        rac_engine::ui::orbit::c09_pages::edges(&mut out, grid::SIDE_PANEL, true);
    }
	Built { screen, prims: out, owned: Vec::new(), cells: Vec::new() }
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::modern2_ms::Mission;

	fn facts() -> Facts {
		let m = |t: &str, done| Mission { id: 1, title: t.to_string(), done };
		Facts { missions: vec![m("Find the mysterious man", false), m("Save Veldin!", true)], desc: "Explore the jungle.".into(), place: "Nabla Forest, Florana".into(), planet: 2, ..Facts::default() }
	}

	#[test]
	fn cards_do_not_overlap_the_page_bottom_and_the_tab_is_lit() {
		assert!(card(4).bottom() < 650.0);
		let root = Root { rows: vec![crate::pause_root::Row { text: TAB_ID, live: true }], ..Default::default() };
		let b = page(&root, &facts(), Look::default(), [None;2]);
		assert!(b.screen.menu[0].selected);
		assert!(b.prims.len() > 10);
	}

	#[test]
	fn an_empty_list_still_builds() {
		let b = page(&Root::default(), &Facts::default(), Look::default(), [Some(0x8000),None]);
		assert!(!b.prims.is_empty());
	}
}
