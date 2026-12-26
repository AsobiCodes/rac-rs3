//! [PC] [b23 P2c] The Modern 2.0 Weapons grid page, pure builder (shell + tabs are the Options list's; cells from modern2_grid.rs).
//! Drawn with the kit's skin2 parts like R&C2's modern2_grid.rs: a section line, a 5 x 4 honeycomb of 20 hex plates (cell i = retail
//! cell i: x = i % 10, y = i / 10), the gold cursor plate, the 9-slice side panel with the name, level, ammo bar, power and XP.
//! Owned items use the disc class of the current tier in the grid and on the turntable.
use crate::modern2_grid::{Cell, Facts, Kind, CELLS};
use crate::modern2_optlist_page::word;
use crate::modern2_pause::{self, Look};
use crate::pause_root::Facts as Root;
use rac_engine::ui::kit::page::PageScreen;
use rac_engine::ui::kit::skin2 as k;
use rac_engine::ui::kit::skin2::{col, grid};
use rac_engine::ui::prim::{Align, FontRole, Prim, Rect};
use rac_engine::vendor_page::{around_preview, thumbnail};

pub const PER_ROW: usize = 5;
pub const UPGRADE: Rect = Rect::new(415., grid::SECTION_Y - 18., 170., 36.);

pub fn upgrade_slot(f: &Facts) -> Option<u8> {
	if f.kind != Kind::Weapons || !crate::omni_pc::button() { return None; }
	let item = f.cells.get(f.cur.1 * f.kind.cols() + f.cur.0)?.item;
	crate::arsenal::record(item).map(|(family, _)| family.base)
}

pub struct Built {
	pub screen: PageScreen,
	pub prims: Vec<Prim>,
	/// (retail cell index, hex rect) of every drawn plate.
	pub cells: Vec<(usize, Rect)>,
	/// Which plates hold an item (hover / click only on those).
	pub owned: Vec<bool>,
}

pub fn layout() -> Vec<Rect> {
	layout_of(Kind::Weapons)
}

pub fn layout_of(kind: Kind) -> Vec<Rect> {
	if matches!(kind, Kind::Gadgets | Kind::Items) {
		let a = grid::GRID_AREA;
		let area = Rect::new(a.x, grid::SECTION_Y + 22.0, a.w, a.bottom() - grid::SECTION_Y - 22.0);
		let p = grid::HEX_PITCH.scaled(1.2);
		return grid::cells_with(5, 2, grid::centred(5, 2, p, area), p, kind.cells());
	}
	let a = grid::GRID_AREA;
	let area = Rect::new(a.x, grid::SECTION_Y + 22.0, a.w, a.bottom() - grid::SECTION_Y - 22.0);
	if kind == Kind::Quick {
		// [b37 NM5] retail's two Quick Select grids: grid 0 (5 x 4, plates 0..19) then grid 1 (4 x 2, plates 20..27) in two rows below.
		let p = grid::HEX_PITCH.scaled(0.72);
		let all = grid::cells_with(PER_ROW, 6, grid::centred(PER_ROW, 6, p, area), p, PER_ROW * 6);
		return all.iter().enumerate().filter(|(i, _)| *i < 20 || *i % PER_ROW < 4).map(|(_, r)| *r).collect();
	}
	let p = grid::HEX_PITCH.scaled(0.98);
	let origin = grid::centred(PER_ROW, CELLS / PER_ROW, p, area);
	grid::cells_with(PER_ROW, CELLS / PER_ROW, origin, p, CELLS)
}

pub fn initials(name: &str) -> String {
	name.split_whitespace().filter(|w| !w.starts_with('V') || w.len() > 2).filter_map(|w| w.chars().next()).take(2).collect::<String>().to_uppercase()
}

fn tint(tier: u8, selected: bool) -> rac_engine::ui::prim::Rgba {
	if selected {
		col::GOLD_LIGHT
	} else if tier > 0 {
		col::GOLD
	} else {
		col::CYAN
	}
}

fn cell(out: &mut Vec<Prim>, r: Rect, c: Option<&Cell>, sel: bool, icon: Option<u32>) {
	let look = if sel {
		k::Look::Selected
	} else if c.is_some_and(|c| c.item != 0) {
		k::Look::Owned
	} else {
		k::Look::Empty
	};
	k::plate(out, r.cx(), r.cy(), r.w, look);
	let Some(c) = c.filter(|c| c.item != 0) else { return };
	match icon {
		// [b25 I] the retail icon (crop of the retail page, white with alpha), tinted like the initials were.
		Some(id) => {
			let d = r.w * if id >= 0x10000 { 0.7 } else { 0.5 };
			// [b75 IT] a crop on the gold Selected plate in INK (the kit's colour on gold): GOLD_LIGHT on gold hid it (Items cells)
			let tint = if id >= 0x10000 { col::WHITE } else if sel { col::INK } else { tint(c.tier, sel) };
			out.push(Prim::Image { rect: Rect::new(r.cx() - d / 2.0, r.cy() - d / 2.0 - 6.0, d, d), id, radius: 0.0, tint });
		}
		None => k::text(out, r.cx(), r.cy() - 11.0, FontRole::Condensed, 26.0, tint(c.tier, sel), Align::Center, 0.0, 0.04, &initials(&c.name)),
	}
	if let Some((n, max)) = c.ammo {
		let kk = r.w / 136.0;
		let bar = Rect::new(r.x + 40.0 * kk, r.y + 105.0 * kk, 56.0 * kk, (5.0 * kk).max(2.0));
		out.push(Prim::RRect { rect: bar, radius: 0.0, fill: col::AMMO_BACK, border: None });
		let w = bar.w * (n as f32 / max.max(1) as f32).clamp(0.0, 1.0);
		if w > 0.0 {
			out.push(Prim::RRect { rect: Rect::new(bar.x, bar.y, w, bar.h), radius: 0.0, fill: col::AMMO, border: None });
		}
	}
}

/// "Next: 147/250" -> 0.588 (None when dashes).
pub fn frac_of(s: &str) -> Option<f32> {
	let (a, b) = s.split(':').next_back()?.trim().split_once('/')?;
	let (a, b) = (a.trim().parse::<f32>().ok()?, b.trim().parse::<f32>().ok()?);
	(b > 0.0).then_some((a / b).clamp(0.0, 1.0))
}

pub fn art() -> Rect {
	let s = grid::SIDE_PANEL;
	Rect::new(s.x+40.0, s.y+30.0, s.w-80.0, grid::ART_BOX_H)
}

fn side(out: &mut Vec<Prim>, f: &Facts, c: Option<&Cell>, icon: Option<u32>, ready:bool) {
	if f.kind == Kind::Items {
		return side_items(out, f, icon);
	}
	if f.kind == Kind::Quick {
		return side_quick(out, f, c);
	}
	let s = grid::SIDE_PANEL;
	let (x, w) = (s.x + 40.0, s.w - 80.0);
	let art = art();
	if ready {
		around_preview(out, art, |out| k::side_panel(out, s));
	} else {
		k::side_panel(out, s);
		k::art_box(out, art);
	}
	let Some(c) = c.filter(|c| c.item != 0) else {
		k::text(out, x, art.bottom() + 30.0, FontRole::Condensed, 28.0, col::LABEL, Align::Left, w, 0.02, "\u{2014}"); // [b30 GL] an empty cell: a dash, like the Items page
		return;
	};
	if !ready {
		// During a scene load show the selected class's still, never an old
		// picture keyed by the cell where another tier used to sit.
		match icon {
			Some(id) => out.push(Prim::Image { rect: Rect::new(art.cx() - art.h * 0.4, art.cy() - art.h * 0.4, art.h * 0.8, art.h * 0.8), id, radius: 0.0, tint: if id >= 0x10000 { col::WHITE } else { tint(c.tier,true) } }),
			None => k::text(out, art.cx(), art.cy() - 30.0, FontRole::Condensed, 72.0, tint(c.tier, true), Align::Center, 0.0, 0.04, &initials(&c.name)),
		}
	}
	let y = art.bottom() + 30.0;
	k::text(out, x, y, FontRole::Condensed, 28.0, col::GOLD, Align::Left, w - 70.0, 0.02, c.title());
	let weapon = f.kind == Kind::Weapons;
	if weapon {
		let lv = if f.level_txt.is_empty() { format!("{} {}", crate::l10n::word(&crate::l10n::LV), u32::from(c.tier) + 1) } else { f.level_txt.clone() }; // [b30 GL] no retail text: the record's tier
		k::text(out, x + w, y, FontRole::Condensed, 24.0, col::CYAN, Align::Right, 0.0, 0.0, &lv);
	}
	if let Some((n, max)) = c.ammo.filter(|_| weapon) {
		k::text(out, x + w, y + 21.0, FontRole::SemiBold, 14.0, col::BODY, Align::Right, 0.0, 0.0, &format!("{n} / {max}"));
		k::bar(out, Rect::new(x, y + 30.0, w, 8.0), n as f32 / max.max(1) as f32, false);
	}
	if weapon {
		k::text(out, x, y + 66.0, FontRole::SemiBold, 16.0, col::BODY, Align::Left, w, 0.0, &f.power);
	}
	if let Some(fr) = frac_of(&f.next).filter(|_| weapon) {
		k::text(out, x + w, y + 66.0, FontRole::SemiBold, 14.0, col::LABEL, Align::Right, 0.0, 0.0, &f.next);
		k::bar(out, Rect::new(x, y + 78.0, w, 5.0), fr, true);
	}
	let top = y + if weapon { 100.0 } else { 33.0 };
	let (px, step, lines) = description_lines(&f.desc, w, s.bottom() - top - 32.0);
	for (n, line) in lines.iter().enumerate() {
		k::text(out, x, top + step * n as f32, FontRole::SemiBold, px, if weapon { col::LABEL } else { col::BODY }, Align::Left, w, 0.0, line);
	}
}

/// Text widths vary with glyphs and language. The Refractor's last line
/// was lost with the old eight-line, forty-character cutoff.
fn description_lines(desc: &str, width: f32, height: f32) -> (f32, f32, Vec<String>) {
	let measure = &rac_engine::ui::font::FontMeasure;
	// [b70 M1] Sizes down to 10 px; a text that still does not fit keeps its first lines and ends in an ellipsis instead of running past the card.
	let mut last = (10.0, 12.0, Vec::new());
	for px in [14.0, 13.0, 12.0, 11.0, 10.0] {
		let mut lines = rac_engine::ui::kit::text::wrap(measure, FontRole::SemiBold, px, desc, width);
		let step = (height / lines.len().saturating_sub(1).max(1) as f32).min(px + 5.0);
		if step >= px + 2.0 {
			return (px.min(step * 0.9), step, lines);
		}
		if px == 10.0 {
			let keep = ((height / (px + 2.0)).floor() as usize + 1).max(1);
			if lines.len() > keep {
				lines.truncate(keep);
				if let Some(l) = lines.last_mut() { l.push_str("\u{2026}"); }
			}
			let step = (height / lines.len().saturating_sub(1).max(1) as f32).min(px + 5.0);
			last = (px.min(step * 0.9), step, lines);
		}
	}
	last
}

/// [b24 P2e] The Items side panel: the selected item's name and description (wrapped), then the two FOUND / REMAIN / USED blocks and the bolts.
/// The labels are English [?] (the retail page's words sit in the language table; not read).
/// [b75 IT] The art box shows the selected cell's retail icon; each counter block has its retail icon and the collectible's name (the
/// game's text), side by side; the bolts have their icon.
fn side_items(out: &mut Vec<Prim>, f: &Facts, icon: Option<u32>) {
	let s = grid::SIDE_PANEL;
	k::side_panel(out, s);
	let (x, w) = (s.x + 40.0, s.w - 80.0);
	let Some(it) = f.items.as_ref() else { return };
	let art = Rect::new(x, s.y + 30.0, w, grid::ART_BOX_H * 0.6);
	k::art_box(out, art);
	let empty = it.name.is_empty(); // [b30 GL] an empty cell: no initials, the name is a dash
	match icon.filter(|_| !empty) {
		Some(id) => {
			let d = art.h * 0.8;
			out.push(Prim::Image { rect: Rect::new(art.cx() - d / 2.0, art.cy() - d / 2.0, d, d), id, radius: 0.0, tint: col::GOLD_LIGHT });
		}
		None if !empty => k::text(out, art.cx(), art.cy() - 22.0, FontRole::Condensed, 56.0, col::GOLD_LIGHT, Align::Center, 0.0, 0.04, &initials(&it.name)),
		None => {}
	}
	let y = art.bottom() + 28.0;
	k::text(out, x, y, FontRole::Condensed, 28.0, if empty { col::LABEL } else { col::GOLD }, Align::Left, w, 0.02, if empty { "\u{2014}" } else { &it.name });
	let (px, step, lines) = description_lines(&it.desc, w, 19.0 * 5.0);
	for (n, line) in lines.iter().enumerate() {
		k::text(out, x, y + 26.0 + step * n as f32, FontRole::SemiBold, px, col::LABEL, Align::Left, w, 0.0, line);
	}
	let base = y + 26.0 + 19.0 * 6.0 + 4.0;
	let (gap, half) = (16.0, (w - 16.0) / 2.0);
	for b in 0..2 {
		let bx = x + b as f32 * (half + gap);
		let mut tx = bx;
		if let Some(id) = crate::icons::counter(b) {
			out.push(Prim::Image { rect: Rect::new(bx, base - 5.0, 28.0, 28.0), id, radius: 0.0, tint: col::GOLD });
			tx += 34.0;
		}
		k::text(out, tx, base, FontRole::Condensed, 18.0, col::GOLD, Align::Left, bx + half - tx, 0.02, &it.labels[b]);
		for (n, label) in [crate::l10n::FOUND, crate::l10n::REMAIN, crate::l10n::USED].into_iter().enumerate() {
			let yy = base + 30.0 + 17.0 * n as f32;
			k::text(out, bx, yy, FontRole::SemiBold, 14.0, col::LABEL, Align::Left, half, 0.0, &crate::l10n::word(&label));
			k::text(out, bx + half, yy, FontRole::SemiBold, 14.0, col::BODY, Align::Right, 0.0, 0.0, &it.counters[3 * b + n]);
		}
	}
	let by = base + 30.0 + 17.0 * 3.0 + 16.0;
	let mut tx = x;
	if let Some(id) = crate::icons::counter(2) {
		out.push(Prim::Image { rect: Rect::new(x, by - 3.0, 28.0, 28.0), id, radius: 0.0, tint: col::GOLD });
		tx += 34.0;
	}
	k::text(out, tx, by, FontRole::Condensed, 24.0, col::GOLD, Align::Left, w, 0.02, &it.bolts);
}

/// Centre of ring slot `i` (0 = top, clockwise) in a ring of radius `r` around `c`.
pub fn ring_slot(c: (f32, f32), r: f32, i: usize) -> (f32, f32) {
	let a = i as f32 * std::f32::consts::FRAC_PI_4 - std::f32::consts::FRAC_PI_2;
	(c.0 + a.cos() * r, c.1 + a.sin() * r)
}

/// [b24 P2e] The Quick Select side panel: ring 1's eight slots as hex plates (the weapon's initials, from the left grid's cells by item id)
/// and the selected cell's name with the retail ammo / power text. Rings 2 / 3 and the gadget slots are not drawn [?].
pub(crate) fn side_quick(out: &mut Vec<Prim>, f: &Facts, c: Option<&Cell>) {
	let s = grid::SIDE_PANEL;
	k::side_panel(out, s);
	let (x, w) = (s.x + 40.0, s.w - 80.0);
	let centre = (s.cx(), s.y + 150.0);
	for i in 0..8 {
		let (px, py) = ring_slot(centre, 92.0, i);
		let item = f.ring.get(i).copied().unwrap_or(0);
		let cell = f.cells.iter().find(|c| c.item == item && item != 0);
		let look = if i == f.slot { k::Look::Selected } else if cell.is_some() { k::Look::Owned } else { k::Look::Empty }; // [b37 NM5] the slot Cross fills
		k::plate(out, px, py, 74.0, look);
		if let Some(c) = cell {
			let ix = f.cells.iter().position(|o| o.item == c.item).unwrap_or(0);
			match thumbnail(c.model).or_else(|| crate::icons::grid(Kind::Quick, ix).filter(|_| ix < 20)) {
				Some(id) => out.push(Prim::Image { rect: Rect::new(px - 24.0, py - 24.0, 48.0, 48.0), id, radius: 0.0, tint: if id >= 0x10000 { col::WHITE } else { tint(c.tier, false) } }),
				None => k::text(out, px, py - 9.0, FontRole::Condensed, 22.0, tint(c.tier, false), Align::Center, 0.0, 0.04, &initials(&c.name)),
			}
		}
	}
	let Some(c) = c.filter(|c| c.item != 0) else {
		k::text(out, x, s.y + 340.0, FontRole::Condensed, 28.0, col::LABEL, Align::Left, w, 0.02, "\u{2014}"); // [b30 GL] an empty cell: a dash, like the Items page
		return;
	};
	let y = s.y + 330.0;
	k::text(out, x, y, FontRole::Condensed, 28.0, col::GOLD, Align::Left, w, 0.02, c.title());
	if let Some((n, max)) = c.ammo {
		k::text(out, x + w, y + 21.0, FontRole::SemiBold, 14.0, col::BODY, Align::Right, 0.0, 0.0, &format!("{n} / {max}"));
		k::bar(out, Rect::new(x, y + 30.0, w, 8.0), n as f32 / max.max(1) as f32, false);
	}
	k::text(out, x, y + 62.0, FontRole::SemiBold, 16.0, col::BODY, Align::Left, w, 0.0, &f.power);
	let put = f.ring.iter().position(|&r| r == c.item).map_or(crate::l10n::word(&crate::l10n::NOT_IN_RING), |i| format!("{} {}", crate::l10n::word(&crate::l10n::RING_SLOT), i + 1));
	k::text(out, x, y + 86.0, FontRole::SemiBold, 14.0, col::LABEL, Align::Left, w, 0.0, &put);
}

/// Greedy word wrap at `max` characters.
pub fn wrap(s: &str, max: usize) -> Vec<String> {
	let mut out: Vec<String> = Vec::new();
	for w in s.split_whitespace() {
		match out.last_mut() {
			Some(l) if l.chars().count() + 1 + w.chars().count() <= max => {
				l.push(' ');
				l.push_str(w);
			}
			_ => out.push(w.to_string()),
		}
	}
	out
}

pub fn page(root: &Root, f: &Facts, look: Look) -> Built {
	page_with_model(root, f, look, false)
}

pub fn page_with_model(root: &Root, f: &Facts, look: Look, ready:bool) -> Built {
	let lang = look.lang;
	let tab = match f.kind {
			Kind::Gadgets => 0x103,
			Kind::Items => 0x105,
			Kind::Quick => 0x104,
			Kind::Weapons => 0x102,
		};
	let screen = modern2_pause::branch(root, look, tab, true);
	let mut out = Vec::new();
	let title = modern2_pause::pc_word(tab, lang);
	k::section_m(&mut out, &rac_engine::ui::font::FontMeasure, grid::GRID_AREA.x, grid::SECTION_Y, grid::GRID_AREA.w, &title, &format!("{} / {}", f.cells.iter().filter(|c| c.item != 0).count(), f.kind.cells()));
	let sel = f.cur.1 * f.kind.cols() + f.cur.0;
	if upgrade_slot(f).is_some() {
		let key = if look.device == rac_engine::ui::input::Device::Keyboard { "U" } else { "R3" };
		let label = word(&["Upgrade","Améliorer","Aufwerten","Mejorar","Potenzia"], lang);
		k::button(&mut out, UPGRADE, false, key, &label);
	}
	let rects = layout_of(f.kind);
	// [b37 NM5] the retail icon crops exist for Quick Select's grid 0 only (plates 0..19)
	let icon = |i: usize| thumbnail(f.cells.get(i).and_then(|c| c.model)).or_else(||
		if f.kind == Kind::Quick && i >= 20 { None } else { crate::icons::grid(f.kind, i) });
	for (i, r) in rects.iter().enumerate().filter(|(i, _)| *i != sel) {
		cell(&mut out, *r, f.cells.get(i), false, icon(i));
	}
	if let Some(r) = rects.get(sel) {
		cell(&mut out, *r, f.cells.get(sel), true, icon(sel));
	}
	side(&mut out, f, f.cells.get(sel), icon(sel), ready);
	if f.kind == Kind::Quick && look.device == rac_engine::ui::input::Device::Keyboard {
		let s = grid::SIDE_PANEL;
		k::text(&mut out, s.cx(), s.y + 140.0, FontRole::SemiBold, 16.0, col::BODY, Align::Center, 86.0, 0.02, "Z / X");
	}
	let owned = (0..rects.len()).map(|i| f.cells.get(i).is_some_and(|c| c.item != 0)).collect();
	Built { screen, prims: out, owned, cells: rects.into_iter().enumerate().collect() }
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_layout_has_twenty_plates_and_initials_skip_the_tier() {
		assert_eq!(layout().len(), CELLS);
		assert_eq!(initials("Shock Blaster V2"), "SB");
		assert_eq!(initials("Nitro Launcher"), "NL");
	}

	#[test]
	fn gadget_description_keeps_the_final_sentence_inside_the_card() {
		let s = grid::SIDE_PANEL;
		let top = art().bottom() + 63.0;
		let text = "word ".repeat(97) + "End.";
		let (px, step, lines) = description_lines(&text, s.w - 80.0, s.bottom() - top - 32.0);
		assert!(lines.len() > 8 && step > px);
		assert_eq!(lines.join(" "), text);
		assert!(top + step * (lines.len() - 1) as f32 <= s.bottom() - 31.9);
	}

	#[test]
	fn the_xp_text_is_a_fraction_or_nothing() {
		assert_eq!(frac_of("Next: 125/250"), Some(0.5));
		assert_eq!(frac_of("Next: --/--"), None);
	}
}
