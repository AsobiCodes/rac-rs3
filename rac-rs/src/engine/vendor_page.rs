//! Native list vendor. The pack supplies localized inventory and the authoritative offer.
use crate::ui::input::{Device, GlyphSet};
#[path = "vendor_page/icon.rs"]
pub mod icon;
#[path = "ui/orbit/vendor.rs"]
pub mod orbit;

pub fn profile_id(class:u16)->u32 {0x40000+u32::from(class)}
pub fn silhouette(class:Option<u16>)->Option<u32>{class.map(profile_id).filter(|&id|crate::ui::images::has(id)).or_else(||thumbnail(class))}

pub fn preview_id(class: u16) -> u32 { 0x10000 + u32::from(class) }

pub fn thumbnail(class: Option<u16>) -> Option<u32> {
	class.map(preview_id).filter(|&id| crate::ui::images::has(id))
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Look {
	pub lang: usize,
	pub device: Device,
	pub glyphs: GlyphSet,
}
fn word(t: &T5, lang: usize) -> String { t[lang.min(4)].to_string() }

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Facts {
	/// Selected tile (0 = Max out Ammo) and the tile count.
	pub sel: usize,
	pub count: usize,
	/// Localized inventory order.
	pub names: Vec<String>,
    /// Orbit row quotes. Missing prices never authorize a purchase.
    pub prices: Vec<Option<u32>>,
	/// The selected tile's own texts.
	pub name: String,
	pub desc: String,
	/// Class of the item on offer. Bulk refills have no single model.
	pub model: Option<u16>,
	pub models: Vec<Option<u16>>,
	pub armor: bool,
	/// Localized message when the inventory is empty.
	pub empty: String,
	pub ammo: bool,
	/// Active PAL bulk row only. Buy/back, question, answers, zero quote, title, price, funds.
	pub pal_bulk: Option<[String;9]>,
	pub cost: u32,
	/// The shop explicitly grants this offer without charging the player.
	pub free: bool,
	pub bolts: i32,
	/// Waiting for a purchase decision.
	pub confirm: bool,
}

impl Facts {
	pub fn ammo_tile(&self) -> bool {
		self.ammo
	}
	/// The retail BUY hint rule: a price that the bolts cover.
	pub fn can_buy(&self) -> bool {
		(self.cost > 0 || (self.free && !self.ammo)) && i64::from(self.cost) <= i64::from(self.bolts)
	}
	fn quote(&self, lang: usize) -> String {
		if self.free && !self.ammo && self.cost == 0 { word(&FREE, lang) } else { commas(i64::from(self.cost)) }
	}
	pub fn maxed(&self) -> bool {
		self.ammo_tile() && self.cost == 0
	}
}

/// 1234567 -> "1,234,567" (the retail spelling).
pub fn commas(n: i64) -> String {
	let s = n.unsigned_abs().to_string();
	let mut out = String::new();
	for (i, c) in s.chars().enumerate() {
		if i > 0 && (s.len() - i) % 3 == 0 {
			out.push(',');
		}
		out.push(c);
	}
	if n < 0 {
		out.insert(0, '-');
	}
	out
}

use crate::ui::font::FontMeasure;
use crate::ui::kit::data::{Hint, HintKind};
use crate::ui::kit::skin2 as k;
use crate::ui::kit::skin2::col;
use crate::ui::prim::{Align, FontRole, Prim, Rect, Rgba, Symbol};

type T5 = [&'static str; 5];
const TITLE: T5 = ["Weapon Vendor", "Armurerie", "Waffenh\u{e4}ndler", "Vendedor de armas", "Venditore di armi"];
const COST: T5 = ["Cost", "Co\u{fb}t", "Preis", "Coste", "Costo"];
const BUY: T5 = ["Buy", "Acheter", "Kaufen", "Comprar", "Compra"];
const EXIT: T5 = ["Exit", "Quitter", "Verlassen", "Salir", "Esci"];
const MAXED: T5 = ["You're maxed out!", "Munitions au maximum !", "Munition voll!", "\u{a1}Munici\u{f3}n al m\u{e1}ximo!", "Munizioni al massimo!"];
const NEED: T5 = ["Not enough bolts", "Pas assez de boulons", "Nicht genug Bolzen", "Faltan tornillos", "Bulloni insufficienti"];
const YOURS: T5 = ["Your bolts", "Vos boulons", "Deine Bolzen", "Tus tornillos", "I tuoi bulloni"];
const AMMO: T5 = ["Max out Ammo", "Munitions max.", "Munition auff\u{fc}llen", "Munici\u{f3}n al m\u{e1}ximo", "Munizioni al massimo"];
const ITEMS: T5 = ["Items", "Articles", "Artikel", "Art\u{ed}culos", "Articoli"];
const ASK: T5 = ["Purchase", "Acheter", "Kaufen", "Comprar", "Comprare"];
const YES: T5 = ["Yes", "Oui", "Ja", "S\u{ed}", "S\u{ec}"];
const NO: T5 = ["No", "Non", "Nein", "No", "No"];
const SOON: T5 = ["...", "...", "...", "...", "..."];
const FREE: T5 = ["Free", "Gratuit", "Kostenlos", "Gratis", "Gratis"];
const ARMOR: T5 = ["Armor Vendor", "Vendeur d’armures", "Rüstungshändler", "Vendedor de armaduras", "Venditore di armature"];
const EQUIPPED: T5 = ["Equipped", "Équipée", "Ausgerüstet", "Equipada", "Equipaggiata"];
const RED: Rgba = Rgba::rgba(255, 110, 96, 1.0);

// The list, card and their clickable row geometry are common to all packs.
pub const LIST: Rect = Rect::new(48.0, 116.0, 520.0, 540.0);
pub const DETAIL: Rect = Rect::new(852.0, 116.0, 380.0, 540.0);
pub const ROW_H: f32 = 60.0;
pub const ROW_GAP: f32 = 4.0;
pub const VISIBLE: usize = 7;
pub const BAR_Y: f32 = 38.0;
pub const BAR_H: f32 = 54.0;
pub const CARD_X: f32 = 36.0;
pub const PREVIEW: Rect = Rect::new(DETAIL.x + CARD_X, DETAIL.y + 112.0, DETAIL.w - 2.0 * CARD_X, 290.0);
// Long descriptions share the preview area, leaving room below for the quote.
pub const MODEL: Rect = Rect::new(PREVIEW.x, PREVIEW.y + 72.0, PREVIEW.w, 186.0);

pub fn stock_row(top: f32, index: usize) -> Rect {
	Rect::new(LIST.x + 12.0, top + index as f32 * (ROW_H + ROW_GAP), LIST.w - 24.0, ROW_H)
}

pub fn header(out: &mut Vec<Prim>, m: &dyn crate::ui::kit::TextMeasure, title: &str, bolts: &str) {
	use crate::ui::kit::text::{run_width, upper};
	k::header(out, Rect::new(32.0, BAR_Y, 1216.0, BAR_H));
	let cy = BAR_Y + BAR_H * 0.5;
	k::text(out, 56.0, cy, FontRole::Condensed, 28.0, col::GOLD, Align::Left, 700.0, 0.04, &upper(title));
	let w = run_width(m, FontRole::Condensed, 24.0, bolts, 0.0);
	let right = 1184.0;
	k::text(out, right, cy, FontRole::Condensed, 24.0, col::TEXT, Align::Right, w + 4.0, 0.0, bolts);
	k::bolt_icon(out, right - w - 22.0, cy, 20.0);
}

pub struct Built {
	pub prims: Vec<Prim>,
	/// (tile index, row rect) of every drawn row.
	pub rows: Vec<(usize, Rect)>,
	pub buy: Option<Rect>,
	/// The "Purchase?" question's buttons (rows and Buy are not hit then).
	pub yes: Option<Rect>,
	pub no: Option<Rect>,
	pub hints: Vec<(HintKind, Rect)>,
}

fn initials(name: &str) -> String {
	name.split_whitespace().filter_map(|w| w.chars().next()).filter(|c| c.is_alphanumeric()).take(2).collect::<String>().to_uppercase()
}

/// Greedy wrap by characters (the kit's text clips by width, so lines are cut short of it).
pub fn wrap(t: &str, cols: usize, max_lines: usize) -> Vec<String> {
	let mut out: Vec<String> = Vec::new();
	let mut cur = String::new();
	for w in t.split_whitespace() {
		if !cur.is_empty() && cur.len() + 1 + w.len() > cols {
			out.push(std::mem::take(&mut cur));
		}
		if !cur.is_empty() {
			cur.push(' ');
		}
		cur.push_str(w);
	}
	if !cur.is_empty() {
		out.push(cur);
	}
	out.truncate(max_lines);
	out
}

fn tile_name(f: &Facts, i: usize, lang: usize) -> String {
	match f.names.get(i).filter(|n| !n.is_empty()) {
		Some(n) => n.clone(),
		None if i == f.sel && f.ammo => word(&AMMO, lang),
		None => word(&SOON, lang),
	}
}

fn rows(out: &mut Vec<Prim>, f: &Facts, lang: usize) -> Vec<(usize, Rect)> {
	k::section_m(out, &FontMeasure, LIST.x, LIST.y - 4.0, LIST.w, &word(&ITEMS, lang), &f.count.to_string());
	let first = if f.sel >= VISIBLE { f.sel + 1 - VISIBLE } else { 0 };
	let mut rects = Vec::new();
	if f.count == 0 {
		for (i,line) in wrap(&f.empty, 45, 6).iter().enumerate() {
			k::text(out, LIST.x+24.0, LIST.y+52.0+i as f32*26.0, FontRole::SemiBold, 18.0, col::TEXT, Align::Left, LIST.w-48.0, 0.0, line);
		}
	}
	for (kk, i) in (first..f.count.min(first + VISIBLE)).enumerate() {
		let rect = stock_row(LIST.y + 12.0, kk);
		let on = i == f.sel;
		k::row_box(out, rect, k::CUT_ROW, on, false);
		k::plate(out, rect.x + 36.0, rect.cy(), 38.0, if on { k::Look::Selected } else { k::Look::Owned });
		let name = tile_name(f, i, lang);
		if let Some(id) = thumbnail(f.models.get(i).copied().flatten()) {
			out.push(Prim::Image { rect: Rect::new(rect.x+15.0, rect.cy()-21.0, 42.0,42.0), id, radius:0.0, tint:col::WHITE });
		} else {
			k::text(out, rect.x + 36.0, rect.cy(), FontRole::Condensed, 16.0, if on { col::GOLD_LIGHT } else { col::CYAN }, Align::Center, 31.0, 0.0, &initials(&name));
		}
		let (name_c, _) = k::row_colours(on, false);
		let chip = if on && !f.ammo && (f.cost > 0 || f.free) { f.quote(lang) } else { String::new() };
		let chip_c = if f.can_buy() { col::GOLD } else { RED };
		let max_w = rect.w - 70.0 - 120.0;
		k::text(out, rect.x + 70.0, rect.cy(), FontRole::SemiBold, 18.0, name_c, Align::Left, max_w, 0.0, &name);
		if !chip.is_empty() {
			k::text(out, rect.right() - 16.0, rect.cy(), FontRole::Condensed, 22.0, chip_c, Align::Right, 110.0, 0.0, &chip);
		}
		rects.push((i, rect));
	}
	rects
}

/// Reserve a viewport in both the menu background and the item card for the
/// native 3D pass. Keep the whole panel when no mesh was loaded.
fn panel(out: &mut Vec<Prim>, model: bool) {
	let paint = |out: &mut Vec<Prim>| {
		k::scrim(out);
		k::side_panel(out, DETAIL);
	};
	if !model { return paint(out); }
	around_preview(out, MODEL, paint);
}

pub fn around_preview(out: &mut Vec<Prim>, h: Rect, paint: impl Fn(&mut Vec<Prim>)) {
	for rect in outside(k::PLANE,h) {
		out.push(Prim::ClipPush { rect, radius: 0.0 });
		paint(out);
		out.push(Prim::ClipPop);
	}
	let clear = Rgba::rgba(0, 0, 0, 0.0);
	k::chamfer(out, h.inset(-2.0), k::CUT_ROW, clear, clear, Some((k::LINE, col::CYAN.tint(0.5))), None);
}

fn outside(r: Rect, h: Rect) -> [Rect;4] {
	[
		Rect::new(r.x, r.y, r.w, h.y - r.y),
		Rect::new(r.x, h.bottom(), r.w, r.bottom() - h.bottom()),
		Rect::new(r.x, h.y, h.x - r.x, h.h),
		Rect::new(h.right(), h.y, r.right() - h.right(), h.h),
	]
}

pub fn cut_scrim(prims: &mut Vec<Prim>, color: Rgba, h: Rect) {
	let Some(i) = prims.iter().position(|p| matches!(p, Prim::RRect { rect,fill,.. }
		if rect.w >= k::PLANE.w && *fill == color)) else { return };
	prims.splice(i..i+1, outside(k::PLANE,h).map(|rect| Prim::RRect { rect, radius:0.0, fill:color, border:None }));
}

fn detail(out: &mut Vec<Prim>, f: &Facts, lang: usize, look: Look, model: bool) -> Option<Rect> {
	let (x, w) = (DETAIL.x + CARD_X, DETAIL.w - 2.0 * CARD_X);
	let name = if f.name.is_empty() { tile_name(f, f.sel, lang) } else { f.name.clone() };
	let (title_y, desc_y, spacing) = if model {
		(DETAIL.y + 46.0, DETAIL.y + 74.0, 17.0)
	} else {
		k::plate(out, DETAIL.cx(), DETAIL.y + 100.0, 110.0, k::Look::Owned);
		k::text(out, DETAIL.cx(), DETAIL.y + 100.0, FontRole::Condensed, 34.0, col::GOLD, Align::Center, 90.0, 0.0, &initials(&name));
		(DETAIL.y + 190.0, DETAIL.y + 228.0, 22.0)
	};
	k::text(out, x, title_y, FontRole::Condensed, 30.0, col::GOLD, Align::Left, w, 0.0, &name.to_uppercase());
	for (i, line) in wrap(&f.desc, 40, 6).iter().enumerate() {
		k::text(out, x, desc_y + spacing * i as f32, FontRole::Regular, 14.0, col::BODY, Align::Left, w, 0.0, line);
	}
	let btn = Rect::new(x, DETAIL.bottom() - 40.0 - 46.0, w, 46.0);
	let y = btn.y - 40.0;
	k::fade_line(out, x, x + w, y - 24.0);
	if f.armor && f.count == 0 {
		k::text(out, x, y, FontRole::Condensed, 24.0, col::CYAN, Align::Left, w, 0.0, &word(&EQUIPPED, lang));
		return None;
	}
	let (price, red) = if f.maxed() { (word(&MAXED, lang), false) } else { (f.quote(lang), !f.can_buy()) };
	k::text(out, x, y, FontRole::Regular, 15.0, col::LABEL, Align::Left, 120.0, 0.0, &word(&COST, lang));
	k::text(out, x + w, y, FontRole::Condensed, 28.0, if red { RED } else { col::WHITE }, Align::Right, w - 130.0, 0.0, &price);
	k::text(out, x, y + 26.0, FontRole::Regular, 13.0, col::LABEL, Align::Left, 200.0, 0.0, &word(&YOURS, lang));
	k::text(out, x + w, y + 26.0, FontRole::SemiBold, 15.0, col::TEXT, Align::Right, 200.0, 0.0, &commas(i64::from(f.bolts)));
	let key = crate::ui::inline::lead(look.device, look.glyphs, Symbol::Cross, "Enter");
	if f.can_buy() {
		k::button(out, btn, true, &key, &word(&BUY, lang));
		Some(btn)
	} else {
		k::button(out, btn, false, "", &word(if f.maxed() { &MAXED } else { &NEED }, lang));
		None
	}
}

/// The retail "Purchase?" question as a dialog over the page: Yes = Cross, No = Triangle.
fn confirm(out: &mut Vec<Prim>, f: &Facts, lang: usize, look: Look) -> (Rect, Rect) {
	if !f.armor { out.push(Prim::Backdrop { blur_px: 6.0, scrim: col::DIALOG_SCRIM }); }
	let d = Rect::new(400.0, 220.0, 480.0, 250.0);
	k::side_panel(out, d);
	let (x, w) = (d.x + 40.0, d.w - 80.0);
	let name = if f.name.is_empty() { tile_name(f, f.sel, lang) } else { f.name.clone() };
	k::text(out, x, d.y + 56.0, FontRole::Condensed, 28.0, col::GOLD, Align::Left, w, 0.0, &f.pal_bulk.as_ref().map_or_else(||format!("{} {}?", word(&ASK, lang), name).to_uppercase(), |p|p[2].clone()));
	k::fade_line(out, x, x + w, d.y + 86.0);
	k::text(out, x, d.y + 112.0, FontRole::Regular, 15.0, col::LABEL, Align::Left, 120.0, 0.0, &f.pal_bulk.as_ref().map_or_else(||word(&COST,lang), |p|p[7].clone()));
	k::text(out, x + w, d.y + 112.0, FontRole::Condensed, 28.0, col::WHITE, Align::Right, w - 130.0, 0.0, &f.quote(lang));
	let key = |s, name| crate::ui::inline::lead(look.device, look.glyphs, s, name);
	let half = (w - 12.0) * 0.5;
	let (yes, no) = (Rect::new(x, d.bottom() - 40.0 - 46.0, half, 46.0), Rect::new(x + half + 12.0, d.bottom() - 40.0 - 46.0, half, 46.0));
	k::button(out, yes, true, &key(Symbol::Cross, "Enter"), &f.pal_bulk.as_ref().map_or_else(||word(&YES,lang),|p|p[3].clone()));
	k::button(out, no, false, &key(Symbol::Triangle, "Esc"), &f.pal_bulk.as_ref().map_or_else(||word(&NO,lang),|p|p[4].clone()));
	(yes, no)
}

/// The page for `f`.
pub fn page(f: &Facts, look: Look) -> Built {
	page_with_preview(f, look, false)
}

pub fn page_with_preview(f: &Facts, look: Look, ready: bool) -> Built {
	let lang = look.lang;
	let mut out = Vec::new();
	let model = ready && f.model.is_some() && (!f.confirm || f.armor);
	panel(&mut out, model);
	k::frame_window(&mut out);
	header(&mut out, &FontMeasure, &word(if f.armor { &ARMOR } else { &TITLE }, lang), &commas(i64::from(f.bolts)));
	let rows = rows(&mut out, f, lang);
	let buy = detail(&mut out, f, lang, look, model);
	let ask = f.confirm.then(|| confirm(&mut out, f, lang, look));
	let hints = [Hint { kind: HintKind::Change, text: word(&BUY, lang) }, Hint { kind: HintKind::Back, text: word(&EXIT, lang) }];
	let boxes = k::hint_boxes(&FontMeasure, &hints[usize::from(f.count == 0)..], look.device, look.glyphs, 640.0, k::grid::HINT_Y_LOW);
	k::draw_hints(&mut out, &boxes, look.glyphs);
	let (rows, buy) = if ask.is_some() { (Vec::new(), None) } else { (rows, buy) };
	Built { yes: ask.map(|a| a.0), no: ask.map(|a| a.1), prims: out, rows, buy, hints: boxes.iter().map(|b| (b.kind, b.rect)).collect() }
}

#[cfg(test)]
mod tests {
	use super::*;

	fn facts() -> Facts {
		Facts { sel: 1, count: 2, names: vec![String::new(), "Agents of Doom".into()], name: "Agents of Doom".into(), desc: "Sends out small helper robots that walk beside the hero and fight whatever comes too close.".into(), model: Some(12), cost: 60000, bolts: 200000, ..Facts::default() }
	}

	#[test]
	fn scrim_excludes_only_the_preview_viewport() {
		let mut out = Vec::new();
		k::scrim(&mut out);
		cut_scrim(&mut out, col::NAVY_SCRIM, MODEL);
		assert_eq!(out.len(),4);
		for p in out {
			let Prim::RRect { rect,.. } = p else { panic!() };
			assert!(!rect.contains(MODEL.cx(), MODEL.cy()));
		}
	}

	#[test]
	fn empty_armor_has_no_purchase_action() {
		let f = Facts { count: 0, armor: true, model: Some(1), ..Facts::default() };
		let b = page_with_preview(&f, Look::default(), true);
		assert!(b.rows.is_empty() && b.buy.is_none() && b.hints.len() == 1);
		assert!(matches!(b.prims.first(), Some(Prim::ClipPush { .. })));
	}

	#[test]
	fn item_preview_preserves_hit_boxes_and_closes_for_confirm() {
		let mut f = facts();
		let plain = page(&f, Look::default());
		let model = page_with_preview(&f, Look::default(), true);
		assert_eq!(plain.rows, model.rows);
		assert_eq!(plain.buy, model.buy);
		assert!(matches!(model.prims.first(), Some(Prim::ClipPush { .. })));
		f.confirm = true;
		let confirm = page_with_preview(&f, Look::default(), true);
		assert!(!matches!(confirm.prims.first(), Some(Prim::ClipPush { .. })));
		assert!(confirm.rows.is_empty() && confirm.buy.is_none() && confirm.yes.is_some());
	}

	#[test]
	fn only_explicit_free_offers_enable_buy_at_zero() {
		let mut f = Facts { cost: 0, bolts: 0, ..facts() };
		assert!(!f.can_buy());
		f.free = true;
		assert_eq!(f.quote(2), "Kostenlos");
		assert!(page(&f, Look::default()).buy.is_some());
		f.ammo = true;
		assert!(f.maxed() && !f.can_buy());
	}

	#[test]
	fn the_page_lists_every_tile_and_offers_buy_when_affordable() {
		let b = page(&facts(), Look::default());
		assert_eq!(b.rows.len(), 2);
		assert!(b.buy.is_some());
		assert_eq!(b.hints.len(), 2);
		let mut poor = facts();
		poor.bolts = 5;
		assert!(page(&poor, Look::default()).buy.is_none());
	}

	#[test]
	fn the_ammo_tile_is_maxed_at_a_zero_price_and_wrap_cuts_lines() {
		let mut f = facts();
		f.sel = 0;
		f.ammo = true;
		f.cost = 0;
		assert!(f.maxed() && page(&f, Look::default()).buy.is_none());
		let l = wrap("aaa bbb ccc ddd", 7, 9);
		assert_eq!(l, vec!["aaa bbb", "ccc ddd"]);
		assert_eq!(initials("Agents of Doom"), "AO");
	}
}
