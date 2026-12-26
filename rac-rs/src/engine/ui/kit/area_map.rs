//! Local map window. The game's own map renderer supplies live markers, exploration,
//! camera and animation. Only the two picture regions survive inside the native UI.
use super::{Scale, TextMeasure, skin2 as k, text::{run_width, upper}};
use k::col;
use crate::ui::{Device, GlyphSet, prim::{Align, FontRole, Prim, Rect, Rgba, Symbol}};
use crate::overlay::{self, Quad};
use crate::viewer::{Gpu, targets::{RETAIL_HD_TEX, RETAIL_OV_TEX}};

/// `r` shrunk to the largest rect of aspect w : h inside it, centred.
pub fn contain(r: Rect, w: f32, h: f32) -> Rect {
	if w <= 0.0 || h <= 0.0 {
		return r;
	}
	let s = (r.w / w).min(r.h / h);
	let (cw, ch) = (w * s, h * s);
	Rect::new(r.x + (r.w - cw) * 0.5, r.y + (r.h - ch) * 0.5, cw, ch)
}

pub const HEADER: Rect = Rect::new(48.0, 24.0, 1184.0, 68.0);
pub const TOP: f32 = 112.0;
pub const BOTTOM: f32 = k::grid::HINT_Y - 26.0;

/// The cap texts of the game's buttons (a keyboard player sees the rebound keys the classic page spells).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Keys {
	pub cross: String,
	pub square: String,
	pub circle: String,
	pub triangle: String,
	pub l1: String,
	pub r1: String,
	pub lstick: String,
	pub rstick: String,
}

impl Keys {
	/// The default bindings (tests).
	pub fn sample() -> Keys {
		let s = |t: &str| t.to_string();
		Keys { square: "F".into(), cross: s("Space"), circle: s("LMB"), triangle: s("T"), l1: s("C"), r1: s("Ctrl"), lstick: s("WASD"), rstick: s("Mouse") }
	}
}

pub struct Controls<'a> {
	pub device: Device,
	pub glyphs: GlyphSet,
	pub keys: &'a Keys,
}

/// A hole: where a crop of the retail picture shows (`src` = [fx, fy, fw, fh] of the quad's uv).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hole {
	pub rect: Rect,
	pub src: [f32; 4],
}

#[derive(Default)]
pub struct Built {
	pub prims: Vec<Prim>,
	pub holes: Vec<Hole>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Btn {
	Face(Symbol),
	L1,
	R1,
	Sticks,
}

impl Hole {
	/// The caller supplies the aspect of the host picture, prior to cropping.
	pub fn fit(slot: Rect, src: [f32;4], aspect: Option<f32>) -> Self {
		let ratio = aspect.filter(|a| a.is_finite() && *a > 0.1).unwrap_or(16.0 / 9.0);
		Self { rect: contain(slot, src[2] * ratio, src[3]), src }
	}
}

impl Controls<'_> {
	fn caps(&self, b: Btn) -> Vec<String> {
		let kb = self.device == Device::Keyboard;
		let (l1, r1) = self.glyphs.shoulders();
		let (ls, rs) = self.glyphs.sticks();
		let k = self.keys;
		match b {
			Btn::L1 => vec![if kb { k.l1.clone() } else { l1.to_string() }],
			Btn::R1 => vec![if kb { k.r1.clone() } else { r1.to_string() }],
			Btn::Sticks => {
				if kb {
					vec![k.lstick.clone(), k.rstick.clone()]
				} else {
					vec![ls.to_string(), rs.to_string()]
				}
			}
			Btn::Face(Symbol::Cross) => vec![k.cross.clone()],
			Btn::Face(Symbol::Circle) => vec![k.circle.clone()],
			Btn::Face(Symbol::Triangle) => vec![k.triangle.clone()],
			Btn::Face(Symbol::Square) => vec![k.square.clone()],
		}
	}

	fn glyph_of(&self, b: Btn) -> Option<Symbol> {
		match b {
			Btn::Face(s) if self.device == Device::Pad => Some(s),
			_ => None,
		}
	}
}

const GLYPH_W: f32 = 22.0;

/// Width of a button's lead (glyph or caps).
pub fn lead_w(m: &dyn TextMeasure, f: &Controls, b: Btn) -> f32 {
	if f.glyph_of(b).is_some() {
		return GLYPH_W;
	}
	let caps = f.caps(b);
	caps.iter().map(|c| k::cap_w(m, c, k::KEYCAP_H)).sum::<f32>() + 4.0 * caps.len().saturating_sub(1) as f32
}

/// Draws a button's lead at `x`, centred on `cy`; returns its width.
pub fn lead(out: &mut Vec<Prim>, m: &dyn TextMeasure, f: &Controls, b: Btn, x: f32, cy: f32) -> f32 {
	if let Some(sym) = f.glyph_of(b) {
		out.push(Prim::Glyph { rect: Rect::new(x, cy - GLYPH_W * 0.5, GLYPH_W, GLYPH_W), kind: f.glyphs.glyph(sym), colour: crate::ui::theme::symbol_colour(sym) });
		return GLYPH_W;
	}
	let mut cx = x;
	for c in f.caps(b) {
		let w = k::cap_w(m, &c, k::KEYCAP_H);
		k::cap_rect(out, Rect::new(cx, cy - k::KEYCAP_H * 0.5, w, k::KEYCAP_H), &c, false);
		cx += w + 4.0;
	}
	cx - 4.0 - x
}

/// The hints footer, centred at 640 on the kit's hint row.
pub fn hints(out: &mut Vec<Prim>, m: &dyn TextMeasure, f: &Controls, items: &[(Btn, &str)]) {
	let widths: Vec<f32> = items.iter().map(|(b, s)| lead_w(m, f, *b) + 8.0 + run_width(m, FontRole::Medium, k::HINT_PX, s, 0.0)).collect();
	let total = widths.iter().sum::<f32>() + k::HINT_GAP * items.len().saturating_sub(1) as f32;
	let mut x = 640.0 - total * 0.5;
	let cy = k::grid::HINT_Y;
	for ((b, s), w) in items.iter().zip(&widths) {
		let l = lead(out, m, f, *b, x, cy);
		k::text(out, x + l + 8.0, cy, FontRole::Medium, k::HINT_PX, col::LABEL, Align::Left, 0.0, 0.0, s);
		x += w + k::HINT_GAP;
	}
}

/// `outer` minus the `holes`, as disjoint rectangles (y-band sweep).
pub fn minus(outer: Rect, holes: &[Rect]) -> Vec<Rect> {
	let mut ys = vec![outer.y, outer.bottom()];
	for h in holes {
		for y in [h.y, h.bottom()] {
			if y > outer.y && y < outer.bottom() {
				ys.push(y);
			}
		}
	}
	ys.sort_by(|a, b| a.total_cmp(b));
	ys.dedup();
	let mut out = Vec::new();
	for w in ys.windows(2) {
		let (y0, y1) = (w[0], w[1]);
		let mut spans: Vec<(f32, f32)> = holes
			.iter()
			.filter(|h| h.y < y1 && h.bottom() > y0)
			.map(|h| (h.x.max(outer.x), h.right().min(outer.right())))
			.filter(|(a, b)| b > a)
			.collect();
		spans.sort_by(|a, b| a.0.total_cmp(&b.0));
		let mut x = outer.x;
		for (a, b) in spans {
			if a > x {
				out.push(Rect::new(x, y0, a - x, y1 - y0));
			}
			x = x.max(b);
		}
		if outer.right() > x {
			out.push(Rect::new(x, y0, outer.right() - x, y1 - y0));
		}
	}
	out
}

/// `f` drawn in `outer` minus the holes (each piece clipped), or plain when there is no hole.
pub fn around_all(out: &mut Vec<Prim>, outer: Rect, holes: &[Rect], f: impl Fn(&mut Vec<Prim>)) {
	if holes.is_empty() {
		return f(out);
	}
	for s in minus(outer, holes).into_iter().filter(|r| r.w > 0.0 && r.h > 0.0) {
		out.push(Prim::ClipPush { rect: s, radius: 0.0 });
		f(out);
		out.push(Prim::ClipPop);
	}
}

/// The header bar: the page's word left, the planet title and the location right.
pub fn header(out: &mut Vec<Prim>, m: &dyn TextMeasure, word: &str, title: &str, loc: &str) {
	k::header(out, HEADER);
	k::text(out, HEADER.x + 40.0, HEADER.cy(), FontRole::Condensed, 30.0, col::GOLD, Align::Left, 500.0, 0.04, &upper(word));
	let right = HEADER.right() - 40.0;
	let lw = if loc.is_empty() { 0.0 } else { run_width(m, FontRole::Medium, 16.0, loc, 0.0) };
	if lw > 0.0 {
		k::text(out, right, HEADER.cy(), FontRole::Medium, 16.0, col::LABEL, Align::Right, 320.0, 0.0, loc);
	}
	let tx = if lw > 0.0 { right - lw - 24.0 } else { right };
	k::text(out, tx, HEADER.cy(), FontRole::Condensed, 26.0, col::TEXT, Align::Right, 420.0, 0.0, &upper(title));
}

fn outline(out: &mut Vec<Prim>, r: Rect) {
	k::chamfer(out, r.inset(-2.0), 0.0, Rgba::rgba(0, 0, 0, 0.0), Rgba::rgba(0, 0, 0, 0.0), Some((1.0, col::CYAN.tint(0.5))), None);
}

/// Some packs stream an indexed area photo into a widget. Others render a
/// globe on the same pair of game layers as the map.
pub enum Illustration {
	Live([f32;4]),
	Photo { id: u32, width: u32, height: u32 },
	Loading,
}

pub struct Map<'a> {
	pub title: &'a str,
	pub heading: &'a str,
	pub planet: &'a str,
	pub location: &'a str,
	pub picture: Illustration,
	pub source: Option<[f32;4]>,
	pub unavailable: &'a str,
	pub aspect: Option<f32>,
	/// Optional primary action, e.g. open the mission list.
	pub action: Option<(Btn, &'a str)>,
}

pub const ACTION: Rect = Rect::new(78.0, 488.0, 300.0, 54.0);

pub fn build(map: Map<'_>, f: &Controls, m: &dyn TextMeasure, footer: &[(Btn,&str)]) -> Built {
	let mut b = Built::default();
	// A wide map with a separate photo needs less vertical space. Keep the
	// primary button and both panels stable while the photo is streaming.
	let paired = map.action.is_some() && !matches!(map.picture, Illustration::Live(_));
	let inset = if paired {
		map.source.map_or(0.0, |src| {
			let slot = Rect::new(428.0,TOP,804.0,BOTTOM-TOP).inset(18.0);
			((slot.h - Hole::fit(slot,src,map.aspect).rect.h)*0.5).clamp(0.0,52.0)
		})
	} else { 0.0 };
	let side = Rect::new(48.0, TOP + inset, 360.0, BOTTOM - TOP - 2.0*inset);
	let bx = Rect::new(428.0, side.y, 804.0, side.h);
	let preview = if paired {
		Rect::new(ACTION.x,side.y + 32.0,ACTION.w,180.0)
	} else { Rect::new(78.0, 146.0, 300.0, 200.0) };
	let image_rect = match map.picture {
		Illustration::Live(src) => {
			let globe = Hole::fit(preview, src, map.aspect);
			b.holes.push(globe);
			globe.rect
		}
		Illustration::Photo { width, height, .. } => contain(preview,width as f32,height as f32),
		Illustration::Loading if paired => preview,
		Illustration::Loading => Rect::new(preview.x,preview.y,preview.w,0.0),
	};
	if let Some(src) = map.source {
		b.holes.push(Hole::fit(bx.inset(18.0), src, map.aspect));
	}
	let rects: Vec<Rect> = b.holes.iter().map(|h| h.rect).collect();
	let out = &mut b.prims;
	around_all(out, k::PLANE, &rects, k::scrim);
	k::frame_window(out);
	header(out, m, map.title, map.heading, map.location);
	around_all(out, side, &rects, |o| k::side_panel(o, side));
	around_all(out, bx, &rects, |o| k::chamfer(o, bx, k::CUT_ROW, col::CARD_TOP, col::CARD_BOTTOM, Some((1.0, col::CYAN.tint(0.4))), None));
	for r in &rects {
		outline(out, *r);
	}
	let (x, w) = (side.x + 30.0, side.w - 60.0);
	if let Illustration::Photo { id, .. } = map.picture {
		out.push(Prim::Image { rect:image_rect, id, radius:0.0, tint:col::WHITE });
		outline(out,image_rect);
	}
	let ny = if paired { preview.bottom() + 36.0 } else { image_rect.bottom() + 40.0 };
	k::text(out, x, ny, FontRole::Condensed, 28.0, col::GOLD, Align::Left, w, 0.0, &upper(map.planet));
	if !map.location.is_empty() {
		k::text(out, x, ny + 28.0, FontRole::Medium, 16.0, col::LABEL, Align::Left, w, 0.0, map.location);
	}
	k::fade_line(out, x, x + w, ny + if paired && map.location.is_empty() { 30.0 } else { 50.0 });
	if map.source.is_none() {
		k::text(out, bx.cx(), bx.cy(), FontRole::Condensed, 30.0, col::LABEL, Align::Center, bx.w - 60.0, 0.04, &upper(map.unavailable));
	}
	if let Some((button,label)) = map.action {
		let ink = k::button_bg(out,ACTION,true);
		let x = ACTION.x + 20.0;
		let start = x + lead(out,m,f,button,x,ACTION.cy()) + 10.0;
		let width = (ACTION.right()-start-16.0).max(1.0);
		k::text(out,start+width*0.5,ACTION.cy(),FontRole::Condensed,21.0,ink,Align::Center,width,0.03,&upper(label));
	}
	hints(out,m,f,footer);
	b
}

/// On-screen width / height of the largest retail overlay quad (None: no quad this frame).
pub fn overlay_aspect(g: &Gpu) -> Option<f32> {
	g.hud.iter().filter(|q| q.tex == RETAIL_OV_TEX).max_by(|a, b| (a.rect[2] * a.rect[3]).total_cmp(&(b.rect[2] * b.rect[3]))).filter(|q| q.rect[3] > 0.0).map(|q| q.rect[2] / q.rect[3])
}

/// Scale to render pixels, independently of the upscaled window used for hit tests.
pub fn place(g: &mut Gpu, holes: &[Hole], behind: bool) {
	let scale = Scale::fit(g.config.width, g.config.height);
	place_on(&mut g.hud,scale,holes,behind);
}

fn place_on(hud: &mut Vec<Quad>, scale: Scale, holes: &[Hole], behind: bool) {
	let retail = |q: &Quad| q.tex == RETAIL_OV_TEX || q.tex == RETAIL_HD_TEX;
	// Ultrawide margins duplicate a single edge texel. Stretching those strips
	// across the map would cover the real HUD plane.
	let ov: Vec<_> = hud.iter().filter(|q| retail(q) && (q.uv[2]-q.uv[0]).abs()>0.01).cloned().collect();
	hud.retain(|q| !retail(q));
	for h in holes {
		let w = scale.to_window(h.rect);
		overlay::rect(hud, [w.x, w.y, w.w, w.h], [0.04, 0.06, 0.10, 1.0]);
		if behind {
			continue;
		}
		let [fx, fy, fw, fh] = h.src;
		for q in &ov {
			let [u0, v0, u1, v1] = q.uv;
			let uv = [u0 + (u1 - u0) * fx, v0 + (v1 - v0) * fy, u0 + (u1 - u0) * (fx + fw), v0 + (v1 - v0) * (fy + fh)];
			hud.push(Quad { rect: [w.x, w.y, w.w, w.h], uv, ..q.clone() });
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::ui::font::FontMeasure;

	#[test]
	fn layers_crop_once_and_margins_never_cover_the_map() {
		let quad = |tex,width| Quad { tex,rect:[0.0,0.0,800.0,600.0],uv:[0.0,0.0,width,1.0],
			colour:[1.0;4],angle:0.0,corners:None };
		let mut hud = vec![quad(overlay::FONT,1.0),quad(RETAIL_OV_TEX,1.0),quad(RETAIL_OV_TEX,0.002),
			quad(RETAIL_HD_TEX,1.0),quad(RETAIL_HD_TEX,0.002)];
		let hole = Hole { rect:Rect::new(240.0,80.0,800.0,320.0),src:[0.25,0.375,0.5,0.25] };
		place_on(&mut hud,Scale::fit(640,400),&[hole],false);
		assert_eq!(hud.len(),4);
		assert_eq!((hud[0].tex,hud[2].tex,hud[3].tex),(overlay::FONT,RETAIL_OV_TEX,RETAIL_HD_TEX));
		for q in &hud[2..] {
			assert_eq!(q.rect,[120.0,60.0,400.0,160.0]);
			assert_eq!(q.uv,[0.25,0.375,0.75,0.625]);
		}
		place_on(&mut hud,Scale::fit(1280,720),&[hole],true);
		assert!(hud.iter().all(|q| q.tex==overlay::FONT));
	}

	#[test]
	fn streamed_photo_and_live_map_use_independent_regions() {
		let primary = Btn::Face(Symbol::Square);
		let keys = Keys { square:"Enter".into(),..Default::default() };
		for device in [Device::Keyboard,Device::Pad] {
			let controls = Controls { device,glyphs:GlyphSet::default(),keys:&keys };
			let source = [0.1,0.375,0.8,0.45];
			let view = Map { title:"Map",heading:"Space",planet:"Space",location:"Station",
				picture:Illustration::Photo { id:81,width:256,height:128 },source:Some(source),
				unavailable:"",aspect:Some(16.0/9.0),action:Some((primary,"Missions")) };
			let built = build(view,&controls,&FontMeasure,&[]);
			assert_eq!(built.holes.len(),1);
			assert_eq!(built.holes[0].src,source);
			assert!(!built.holes[0].rect.overlaps(&ACTION));
			assert!(built.prims.iter().any(|p| matches!(p,Prim::Image { rect,id:81,.. }
				if !rect.overlaps(&ACTION) && !rect.overlaps(&built.holes[0].rect))));
			assert!(built.prims.iter().any(|p| matches!(p,Prim::Text(t) if t.text=="MISSIONS")));
			let image = built.prims.iter().find_map(|p| match p {
				Prim::Image { rect,id:81,.. } => Some(*rect), _ => None,
			}).unwrap();
			assert_eq!(image.w/image.h,2.0);
			assert!((100.0..160.0).contains(&(ACTION.y-image.bottom())));
		}
	}
}
