//! Sharp text and reusable glass, plates and rails in the kit's design units.
use super::Page;
use crate::ui::{
	font::FontMeasure,
	kit::{
		page::{PageLayout, PageScreen},
		skin2::{self as k, col},
		text,
	},
	prim::*,
};
pub const ICE: Rgba = Rgba::rgb(0x71edff);
pub const GOLD: Rgba = Rgba::rgb(0xffd26a);
pub const PALE: Rgba = Rgba::rgb(0xb8d5ea);
pub const INK: Rgba = Rgba::rgb(0x071832);
pub const WHITE: Rgba = Rgba::rgb(0xf5fbff);

pub fn label(out: &mut Vec<Prim>, x: f32, y: f32, w: f32, size: f32, c: Rgba, align: Align, s: &str) {
	if s.is_empty() {
		return;
	}
	k::text(
		out,
		x,
		y,
		if size >= 24. { FontRole::Condensed } else { FontRole::SemiBold },
		size,
		c,
		align,
		w,
		0.,
		s,
	);
}
pub fn glass(out: &mut Vec<Prim>, r: Rect) {
	k::chamfer(
		out,
		r,
		12.,
		Rgba::rgba(17, 63, 100, 0.94),
		Rgba::rgba(4, 17, 40, 0.94),
		Some((1., ICE.tint(0.75))),
		Some((ICE.tint(0.22), 9.)),
	);
	k::glow_bar(out, Rect::new(r.x + 14., r.y, r.w * 0.43, 1.6), ICE, 4.);
}
pub fn focus(out: &mut Vec<Prim>, r: Rect) {
	k::chamfer(
		out,
		r,
		7.,
		Rgba::rgb(0xffe79e),
		Rgba::rgb(0xec9e2c),
		Some((1.3, Rgba::rgb(0xffedb5))),
		Some((GOLD.tint(0.52), 9.)),
	);
	k::glow_bar(out, Rect::new(r.x - 5., r.y + 7., 2.4, r.h - 14.), GOLD, 6.);
}
pub const BADGE: u32 = 0xfffe_0000;
// Design-space glyphs, independent of atlas readiness and interface language.
pub fn symbol(out: &mut Vec<Prim>, x: f32, y: f32, size: f32, kind: u32, c: Rgba) {
	let u = size / 32.;
	let mut box_at = |dx: f32, dy: f32, w: f32, h: f32, cut: f32, col: Rgba| {
		k::chamfer(
			out,
			Rect::new(x + (dx - w * 0.5) * u, y + (dy - h * 0.5) * u, w * u, h * u),
			cut * u,
			col,
			col,
			None,
			None,
		);
	};
	match kind {
		0 => {
			// armor
			for sign in [-1., 1.] {
				box_at(sign * 9., -7., 11., 10., 3., c);
				box_at(sign * 6., 1., 9., 12., 2., c);
			}
			box_at(0., 6., 14., 10., 3., c);
			box_at(0., -2., 6., 10., 2., c);
			box_at(0., 3., 10., 2., 0.5, INK);
		}
		1 => {
			// access terminal
			box_at(0., -2., 24., 18., 4., c);
			box_at(0., -2., 18., 12., 2., INK);
			for i in -1..=1 {
				box_at(6. * i as f32, -2., 3., 6., 1., c);
			}
			box_at(0., 10., 13., 3., 1., c);
		}
		2 => {
			// threaded bolt, with a hollow head
			box_at(7., 0., 15., 7., 1., c);
			box_at(9., 0., 2., 7., 0., INK);
			box_at(-4., 0., 20., 20., 6., c);
			box_at(-4., 0., 11., 11., 3., INK);
		}
		3 => {
			// folded map
			for i in -1..=1 {
				box_at(i as f32 * 8., if i == 0 { 2. } else { -1. }, 7., 20., 1., c);
			}
			box_at(0., 0., 7., 7., 2., INK);
			box_at(0., 0., 3., 3., 1., GOLD);
		}
		4 => {
			box_at(0., 0., 24., 8., 1., c);
			box_at(0., 0., 8., 24., 1., c);
		}
		10 => {
			for i in -1..=1 {
				let a = i as f32 * 8.;
				box_at(a, 0., 6., 20., 2.8, c);
				box_at(a, 12., 6., 2., 0., c);
			}
		}
		11 => {
			// vendor crate and clasp
			box_at(0., 3., 25., 16., 3., c);
			box_at(0., -8., 27., 5., 1., c);
			box_at(0., -2., 9., 8., 1., INK);
			box_at(0., -2., 4., 4., 1., c);
		}
		_ => {
			box_at(0., 0., 22., 24., 3., c);
			box_at(0., 0., 16., 18., 1., INK);
			box_at(0., -3., 12., 8., 1., c);
			box_at(0., 5., 12., 2., 1., c);
		}
	}
}
pub fn icon(out: &mut Vec<Prim>, x: f32, y: f32, size: f32, id: Option<u32>, _: &str) {
	match id {
		Some(id) if !(BADGE..=BADGE + 20).contains(&id) => {
			let s = size * 0.85;
			out.push(Prim::Image {
				rect: Rect::new(x - s * 0.5, y - s * 0.5, s, s),
				id,
				radius: 0.,
				tint: WHITE,
			});
		}
		Some(id) => symbol(out, x, y, size * 0.71, id - BADGE, ICE),
		// [P86 UI] Its picture is still being made: three dots, never the sign of something else.
		None => (-1..=1).for_each(|i| k::glow_bar(out, Rect::new(x + size * (0.2 * i as f32 - 0.04), y - size * 0.04, size * 0.08, size * 0.08), ICE.tint(0.6), 2.)),
	}
}
pub fn amount(s: &str) -> String {
	let Ok(n) = s.replace(',', "").parse::<u64>() else {
		return s.to_owned();
	};
	let raw = n.to_string();
	let mut out = String::new();
	for (i, c) in raw.chars().enumerate() {
		if i > 0 && (raw.len() - i) % 3 == 0 {
			out.push(',');
		}
		out.push(c);
	}
	out
}
pub fn fallback(out: &mut Vec<Prim>, p: &Page) {
	let r = p.body;
	let size = r.h * 0.60;
	k::plate(out, r.cx(), r.cy(), size, k::Look::Owned);
	if p.fallback.is_some() {
		icon(out, r.cx(), r.cy(), size * 0.82, p.fallback, "");
	} else {
		for (i, h) in [0.24, 0.48, 0.31].into_iter().enumerate() {
			k::glow_bar(
				out,
				Rect::new(
					r.cx() + (i as f32 - 1.) * size * 0.115 - size * 0.025,
					r.cy() - size * h * 0.5,
					size * 0.05,
					size * h,
				),
				ICE,
				size * 0.04,
			);
		}
	}
}
pub fn paragraph(out: &mut Vec<Prim>, r: Rect, s: &str) {
	if s.is_empty() {
		return;
	}
	let mut px = 19.;
	loop {
		let lines = text::wrap(&FontMeasure, FontRole::Medium, px, s, r.w);
		let dy = px * 1.22;
		if lines.len() as f32 * dy <= r.h || px <= 13. {
			let count = (r.h / dy).floor().max(1.) as usize;
			for (i, t) in lines.iter().take(count).enumerate() {
				let line = if i + 1 == count && lines.len() > count {
					lines[i..].join(" ")
				} else {
					t.clone()
				};
				k::text(
					out,
					r.x,
					r.y + dy * (i as f32 + 0.5),
					FontRole::Medium,
					px,
					WHITE,
					Align::Left,
					r.w,
					0.,
					&line,
				);
			}
			break;
		}
		px -= 0.5;
	}
}
pub fn header(out: &mut Vec<Prim>, title: &str, bolts: &str) {
	k::chamfer(
		out,
		Rect::new(23., 23., 1234., 66.),
		14.,
		Rgba::rgb(0x112740),
		INK,
		Some((1., ICE.tint(0.45))),
		Some((ICE.tint(0.13), 9.)),
	);
	k::plate(out, 61., 56., 58., k::Look::Owned);
	if !title.is_empty() {
		for x in [54., 64.] {
			k::glow_bar(out, Rect::new(x, 45., 5., 22.), GOLD, 4.);
		}
	}
	label(out, 101., 56., 95., 21., WHITE, Align::Left, &title.to_uppercase());
	if !bolts.is_empty() {
		symbol(out, 1119., 56., 34., 2, GOLD);
		label(out, 1231., 56., 93., 22., WHITE, Align::Right, &amount(bolts));
	}
}
pub fn tabs(out: &mut Vec<Prim>, s: &PageScreen, l: &mut PageLayout) {
	let Some(sh) = &s.shell else { return };
	if s.menu.is_empty() {
		header(out, "", &sh.bolts);
		symbol(out, 61., 56., 38., 5, GOLD);
		label(out, 101., 56., 920., 26., WHITE, Align::Left, &sh.label.to_uppercase());
	} else {
		header(out, &sh.label, &sh.bolts);
	}
	let mut weights = Vec::new();
	for b in &s.menu {
		weights.push(22. + text::run_width(&FontMeasure, FontRole::Condensed, 18., &b.text.to_uppercase(), 0.));
	}
	let sum = weights.iter().sum::<f32>().max(1.);
	let mut x = 201.;
	for ((b, m), w) in s.menu.iter().zip(&mut l.menu).zip(weights) {
		let w = w * 893. / sum;
		m.rect = Rect::new(x, 30., w, 55.);
		let c = if !b.live && !b.selected {
			PALE.tint(0.48)
		} else if b.selected {
			GOLD
		} else {
			WHITE
		};
		if b.selected {
			k::chamfer(
				out,
				Rect::new(x + 1., 32., w - 2., 49.),
				6.,
				GOLD.tint(0.03),
				GOLD.tint(0.20),
				None,
				None,
			);
			k::glow_bar(out, Rect::new(x + 4., 84., w - 8., 3.), GOLD, 9.);
		}
		k::text(
			out,
			x + w * 0.5,
			56.,
			FontRole::Condensed,
			18.,
			c,
			Align::Center,
			w - 7.,
			0.,
			&b.text.to_uppercase(),
		);
		x += w;
	}
}
pub fn footer(out: &mut Vec<Prim>, s: &PageScreen, l: &PageLayout) {
	k::draw_hints(out, &l.hints, s.glyphs);
}

/// Preserve the original clip stack and control geometry, including modal occlusion.
/// Only presentation changes. Header replacement is performed before appending body primitives.
pub fn adapt(prims: &mut Vec<Prim>) {
	legacy_bar(prims);
	panels(prims);
	let mut selected = Vec::new();
	prims.retain_mut(|p| match p {
		Prim::Backdrop { .. } => false,
		Prim::RRect { rect, .. } if rect.h >= 9000. && rect.w < 10. => false,
		Prim::Art { id, .. } if *id <= 2 => false,
		Prim::Art { id, tint, .. } if (3..=5).contains(id) => {
			*tint = Rgba::rgb(0x9edfff);
			true
		}
		// A dialog paints its own controls over a dimmed page. Its text
		// must not inherit the ink of a gold row underneath the scrim.
		Prim::RRect { fill, .. } if *fill == col::DIALOG_SCRIM => {
			selected.clear();
			true
		}
		Prim::RRect { rect, fill, .. } if *fill == col::NAVY_SCRIM || rect.w >= 1280. && rect.h >= 720. && fill.a > 200 => false,
		Prim::Chamfer {
			rect,
			top,
			bottom,
			border,
			glow,
			cut,
		} => {
			if *top == col::GOLD && rect.h <= 10. && selected.iter().any(|r: &Rect| r.contains(rect.cx(), rect.cy())) {
				*top = INK;
				*bottom = INK;
				*glow = None;
			}
			if *top == col::SEL_TOP {
				selected.push(*rect);
				*top = Rgba::rgb(0xffe496);
				*bottom = Rgba::rgb(0xf5ae3e);
				*glow = Some(Glow {
					colour: GOLD.tint(0.52),
					radius: 9.,
				});
			} else if *top == col::ROW_TOP {
				*top = Rgba::rgba(18, 60, 96, 0.91);
				*bottom = Rgba::rgba(6, 25, 48, 0.84);
				*border = Some(Border {
					width: 0.8,
					colour: ICE.tint(0.32),
				});
				*cut = 7.;
			}
			true
		}
		Prim::Chevron { rect, colour, .. } => {
			if selected.iter().any(|r| r.contains(rect.cx(), rect.cy())) {
				*colour = INK;
			}
			true
		}
		Prim::Text(t) => {
			if t.text.len() >= 4 && t.text.bytes().all(|c| c.is_ascii_digit()) && t.align == Align::Right {
				t.text = amount(&t.text);
			}
			if selected.iter().any(|r| r.contains(t.x, t.y)) {
				t.colour = INK;
			}
			if t.max_w == 0. && t.y > 157. && t.y < 248. && t.track > 0.15 {
				t.role = FontRole::Condensed;
				t.px = 19.;
				t.track = 0.07;
				t.colour = ICE;
			}
			if t.px < 15. && t.max_w > 0. {
				larger(t);
			}
			true
		}
		_ => true,
	});
}
pub fn branch(s: &PageScreen, l: &mut PageLayout, p: &mut Vec<Prim>) {
	if let Some(sb) = &l.shell {
		let mut old = Vec::new();
		crate::ui::kit::shell::draw(&mut old, s, l, sb);
		if p.starts_with(&old) {
			let mut top = Vec::new();
			tabs(&mut top, s, l);
			p.splice(..old.len(), top);
		}
	}
	adapt(p);
	if s.menu.is_empty()
		&& let Some(sh) = s.shell.as_ref()
	{
		let heading = sh.label.to_uppercase();
		p.retain(|v| !matches!(v,Prim::Text(t) if (120.0..248.).contains(&t.y) && t.text.to_uppercase()==heading));
	}
}

/// Small print of the older pages goes up to 15 as far as its box has room (the boxes were measured at the small size), and first gives
/// up wide letter spacing: no tag or path line may end in dots because it was made larger.
fn larger(t: &mut crate::ui::prim::TextRun) {
	let small = t.px;
	let room = |track: f32| t.max_w / crate::ui::kit::text::run_width(&crate::ui::font::FontMeasure, t.role, 1., &t.text, track).max(0.01);
	let mut px = room(t.track);
	if px < 13. && t.track > 0.08 {
		t.track = 0.08;
		px = room(t.track);
	}
	t.px = px.clamp(small, 15.);
}

/// Replace a contiguous nine-slice as a unit, preserving independent scissor
/// blocks (a preview window can clip the same panel in several directions).
fn panels(v: &mut Vec<Prim>) {
	let mut i = 0;
	while i + 9 <= v.len() {
		if !matches!(v[i], Prim::Art { id: 6, .. }) {
			i += 1;
			continue;
		}
		let mut r = Rect::new(f32::MAX, f32::MAX, 0., 0.);
		let mut n = 0;
		for q in &v[i..i + 9] {
			if let Prim::Art { id: 6, rect, .. } = q {
				r.x = r.x.min(rect.x);
				r.y = r.y.min(rect.y);
				r.w = r.w.max(rect.right());
				r.h = r.h.max(rect.bottom());
				n += 1;
			} else {
				break;
			}
		}
		if n != 9 {
			i += 1;
			continue;
		}
		r.w -= r.x;
		r.h -= r.y;
		let mut glass_panel = Vec::new();
		glass(&mut glass_panel, r);
		let count = glass_panel.len();
		v.splice(i..i + 9, glass_panel);
		i += count;
	}
}

/// The source header's artwork has a stable three-slice ID. Retain its localized
/// texts and any buttons outside the strip. Never scan page content for English words.
fn legacy_bar(prims: &mut Vec<Prim>) {
	let Some(bar) = prims.iter().find_map(|p| match p {
		Prim::Art { id: 3, rect, .. } if rect.y < 145. => Some(*rect),
		_ => None,
	}) else {
		return;
	};
	let mut words = Vec::new();
	prims.retain(|p| match p {
		Prim::Art { id: 3..=5 | 7, rect, .. } if (rect.cy() - bar.cy()).abs() < 42. => false,
		Prim::Chamfer { rect, .. } if rect.h < 30. && (rect.cy() - bar.cy()).abs() < bar.h * 0.48 => false,
		Prim::Text(t) if (t.y - bar.cy()).abs() < bar.h * 0.47 => {
			words.push(t.clone());
			false
		}
		_ => true,
	});
	let mut top = Vec::new();
	header(&mut top, "", "");
	symbol(&mut top, 61., 56., 39., 5, GOLD);
	for mut t in words {
		let right = t.align == Align::Right;
		t.x = if right { 1224. } else { 105. };
		t.y = 56.;
		t.track = 0.03;
		t.px = if right { 19. } else { 27. };
		t.max_w = if right { 385. } else { 716. };
		t.role = FontRole::Condensed;
		t.colour = if right { PALE } else { WHITE };
		if !right {
			t.text = t.text.to_uppercase();
		}
		top.push(Prim::Text(t));
	}
	prims.splice(0..0, top);
}
