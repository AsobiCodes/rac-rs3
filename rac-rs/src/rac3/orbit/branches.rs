//! Pack-owned exhibit choices. All labels, prices and lock flags come from the normal page.
use super::ui::{
	orbit::{Page, exhibits::*, pages, paint},
	prim::{Align, Prim, Rect},
};
use crate::{modern2_ms as ms, modern2_sp as sp};
pub fn list(page: &mut Page, prims: &mut Vec<Prim>, id: u32, topic: Option<(crate::modern2_help::Kind, usize)>) {
	let asset = match id {
		2 | 61 | 91 => TROPHY,
		41 => CONSOLE,
		42 => AUDIO,
		43 => match topic {
			Some((crate::modern2_help::Kind::Special, i)) => [CHIP, CONSOLE, TROPHY, REEL][i.min(3)],
			Some((_, 1)) => PAD,
			_ => BOOK,
		},
		44 => SHIP,
		51 => PAD,
		63 => REEL,
		65 => CHIP,
		_ => return,
	};
	let area = Rect::new(825., 175., 294., 294.);
	place(page, asset, area);
	let bounds = prims
		.iter()
		.filter_map(|p| match p {
			Prim::Chamfer { rect, .. }
				if rect.x < 300. && rect.w > 360. && rect.w < 725. && rect.h > 28. && rect.h < 115. && rect.y > 140. =>
			{
				Some(*rect)
			}
			_ => None,
		})
		.fold(None::<Rect>, |a, r| {
			Some(if let Some(a) = a {
				Rect::new(a.x, a.y.min(r.y), a.w.max(r.w), a.bottom().max(r.bottom()) - a.y.min(r.y))
			} else {
				r
			})
		});
	if let Some(r) = bounds {
		let area = Rect::new(r.x - 12., r.y - 48., r.w + 24., r.h + 61.);
		pages::tray(prims, area);
		if id == 43 && !matches!(topic, Some((crate::modern2_help::Kind::Special, _))) {
			page.center_short(prims, (359. - area.cy()).clamp(0., 95.));
		}
	}
}
// Side content is appended after the final interactive list row by both PAL builders.
// Replace that suffix as a unit, including its paired preview scissor rectangles.
fn trim(v: &mut Vec<Prim>) {
	if let Some(i) = v.iter().position(|p| match p {
		Prim::Art { id: 6, rect, .. } => rect.x >= 750. && rect.y >= 180.,
		Prim::ClipPush { rect, .. } => rect.w >= 9900.,
		_ => false,
	}) {
		v.truncate(i);
	}
}
pub fn special(p: &mut Page, out: &mut Vec<Prim>, f: &sp::Facts, photo: Option<u32>) {
	use sp::Kind::*;
	let Some(name) = f.names.get(f.cur) else {
		return;
	};
	if f.kind == Skills && f.locked.get(f.cur).copied().unwrap_or(true) {
		return;
	}
	trim(out);
	let mut body = if f.desc.trim() == name.trim() {
		String::new()
	} else {
		f.desc.clone()
	};
	if f.kind == Skills && !f.planet.is_empty() {
		body = format!("{}  ·  {}", f.planet, body);
	}
	if f.kind == Skins
		&& let Some(n) = f.price.filter(|_| !f.currency.is_empty())
	{
		body = format!("{}   {}  {}", body, n, f.currency);
	}
	let model = match f.kind {
		Skins => f.model,
		Skills => Some(TROPHY),
		Cinema if f.pal_title.is_some() => None,
		Cinema | Movies => Some(REEL),
		Cheats => Some(CHIP),
		Moves => Some(PAD),
		Log => f.model.or(Some(BOOK)),
	};
	let count = f.names.len().clamp(1, 6) as f32;
	pages::tray(out, Rect::new(91., 183., 643., 75. + count * 62.));
	pages::showcase(p, out, model, name, &body, photo, matches!(f.kind, Skills | Skins));
	if f.kind == Skins {
		p.fallback = rac_engine::vendor_page::thumbnail(f.model);
	}
}
pub fn mission(p: &mut Page, out: &mut Vec<Prim>, f: &ms::Facts, pic: Option<u32>) {
	let Some(row) = f.missions.get(f.selected) else { return };
	trim(out);
	let banner = out
		.iter()
		.any(|q| matches!(q, Prim::Image {rect,..} if rect.x < 740. && (185. ..220.).contains(&rect.y) && rect.w > 450.));
	let top = if banner { 182. } else { 207. };
	pages::tray(out, Rect::new(91., top, 644., 298. - top + f.missions.len().min(5) as f32 * 68.));
	pages::showcase(p, out, Some(MAP), &row.title, &f.desc, pic, false);
	if !f.place.is_empty() && !out.iter().any(|q| matches!(q,Prim::Text(t) if t.y<270. && !t.text.is_empty())) {
		paint::label(out, 109., 238., 595., 27., paint::ICE, Align::Left, &f.place);
	}
}
