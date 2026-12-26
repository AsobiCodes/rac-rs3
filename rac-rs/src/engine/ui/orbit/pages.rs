//! Content comes from the active page model. Indices always refer to the unfiltered data.
use super::{Page, paint::*};
use crate::ui::{
	kit::{
		page::{PageLayout, PageScreen},
		skin2 as k,
	},
	prim::*,
};

#[derive(Default, Clone)]
pub struct Item {
	pub name: String,
	pub detail: String,
	pub id: Option<u32>,
	pub live: bool,
	pub dim: bool,
	pub model: Option<u16>,
}
pub struct List<'a> {
	pub caption: &'a str,
	pub items: &'a [Item],
	pub selected: usize,
	pub total: usize,
}

/// [b159 P12a-1] The line below (`down`) or above `selected` in the one column `list` draws: its live lines only, wrapping at the ends.
/// A `selected` that is no line gives the first / last line, no line at all gives `selected`.
pub fn list_step(live: impl IntoIterator<Item = bool>, selected: usize, down: bool) -> usize {
	let ids: Vec<_> = live.into_iter().enumerate().filter(|(_, l)| *l).map(|(i, _)| i).collect();
	let n = ids.len();
	if n == 0 {
		return selected;
	}
	match (ids.iter().position(|i| *i == selected), down) {
		(Some(at), true) => ids[(at + 1) % n],
		(Some(at), false) => ids[(at + n - 1) % n],
		(None, true) => ids[0],
		(None, false) => ids[n - 1],
	}
}

#[cfg(test)]
#[test]
fn the_keys_walk_the_lines_of_the_list() {
	let live = [true, false, true, true, false];
	assert_eq!([0, 2, 3].map(|s| list_step(live, s, true)), [2, 3, 0]);
	assert_eq!([0, 2, 3].map(|s| list_step(live, s, false)), [3, 0, 2]);
	assert_eq!((list_step(live, 1, true), list_step(live, 1, false)), (0, 3), "an empty cell: back into the list");
	assert_eq!(list_step([false; 3], 1, true), 1);
}

/// The hit rectangles returned are the same ones used for drawing, including overscroll at the end.
pub fn list(p: &mut Page, out: &mut Vec<Prim>, data: List<'_>) -> Vec<(usize, Rect)> {
	let ids: Vec<_> = data.items.iter().enumerate().filter(|(_, r)| r.live).map(|(i, _)| i).collect();
	let at = ids.iter().position(|i| *i == data.selected).unwrap_or_default();
	let start = at.saturating_sub(3).min(ids.len().saturating_sub(8));
	let r = Rect::new(44., 132., 304., 81. + ids.len().clamp(1, 8) as f32 * 49.7);
	glass(out, r);
	label(out, 63., 160., 189., 19., ICE, Align::Left, &data.caption.to_uppercase());
	label(
		out,
		327.,
		160.,
		73.,
		16.,
		PALE,
		Align::Right,
		&format!("{} / {}", ids.len(), data.total),
	);
	k::fade_line(out, 62., 330., 183.);
	let mut hits = Vec::new();
	for (j, &i) in ids.iter().skip(start).take(8).enumerate() {
		let row = &data.items[i];
		let selected = i == data.selected;
		let y = 213. + j as f32 * 49.7;
		let target = Rect::new(55., y - 22.5, 281., 45.);
		if selected && row.dim {
			k::chamfer(
				out,
				target,
				7.,
				Rgba::rgb(0x5b5949),
				Rgba::rgb(0x243249),
				Some((1.6, GOLD)),
				Some((GOLD.tint(0.35), 8.)),
			);
		} else if selected {
			focus(out, target);
		}
		let c = if selected && row.dim {
			PALE
		} else if selected {
			INK
		} else if row.dim {
			PALE.tint(0.46)
		} else {
			WHITE
		};
		k::plate(out, 82., y, 42., k::Look::Owned);
		icon(out, 82., y, 36., row.id, &row.name);
		let money = row.detail.len() > 3;
		let width = if row.detail.is_empty() {
			211.
		} else if money {
			134.
		} else {
			170.
		};
		label(out, 110., y, width, 18.5, c, Align::Left, &row.name);
		label(
			out,
			325.,
			y,
			if money { 78. } else { 43. },
			17.,
			if selected && row.dim {
				GOLD
			} else if selected {
				INK
			} else if row.dim {
				PALE.tint(0.46)
			} else {
				PALE
			},
			Align::Right,
			&row.detail,
		);
		hits.push((i, target));
	}
	if ids.len() > 8 {
		let h = 377. * 8. / ids.len() as f32;
		k::glow_bar(
			out,
			Rect::new(340., 194. + (377. - h) * start as f32 / (ids.len() - 8) as f32, 2., h),
			ICE,
			3.,
		);
	}
	p.list = Some((r, ids, data.selected));
	hits
}
pub fn pause(
	out: &mut Vec<Prim>,
	s: &PageScreen,
	l: &mut PageLayout,
	rows: &[(String, String)],
	picture: Option<u32>,
	mission: (&str, &str),
	status: &str,
) {
	tabs(out, s, l);
	footer(out, s, l);
	let Some(sh) = s.shell.as_ref() else { return };
	let has_mission = !mission.0.is_empty();
	let left = Rect::new(
		46.,
		if has_mission { 153. } else { 196. },
		295.,
		if has_mission { 393. } else { 287. },
	);
	glass(out, left);
	label(
		out,
		66.,
		left.y + 32.,
		250.,
		17.,
		ICE,
		Align::Left,
		&if has_mission {
			sh.site.to_uppercase()
		} else {
			sh.site_label.to_uppercase()
		},
	);
	label(
		out,
		66.,
		left.y + 78.,
		255.,
		30.,
		WHITE,
		Align::Left,
		if has_mission { mission.0 } else { &sh.site },
	);
	if let Some(id) = picture {
		out.push(Prim::Image {
			rect: Rect::new(66., left.y + 108., 255., 147.),
			id,
			radius: 6.,
			tint: WHITE,
		});
	} else {
		symbol(out, 193., left.y + 179., 110., 3, ICE);
	}
	if has_mission {
		paragraph(out, Rect::new(66., left.y + 267., 256., 112.), mission.1);
	}
	let h = 80. + rows.len() as f32 * 62.;
	glass(out, Rect::new(937., 350. - h * 0.5, 297., h));
	let top = 350. - h * 0.5;
	label(out, 958., top + 35., 251., 20., ICE, Align::Left, &status.to_uppercase());
	k::fade_line(out, 957., 1212., top + 63.);
	for (i, (a, b)) in rows.iter().enumerate() {
		let y = top + 96. + i as f32 * 62.;
		if i == 0 && b.contains('/') {
			symbol(out, 970., y, 24., 4, ICE);
			label(out, 991., y, 111., 17., PALE, Align::Left, a);
			let mut numbers = b.split('/').filter_map(|s| s.trim().parse::<f32>().ok());
			if let (Some(hp), Some(max)) = (numbers.next(), numbers.next()) {
				k::bar(out, Rect::new(961., y + 21., 249., 5.), (hp / max.max(1.)).clamp(0., 1.), false);
			}
		} else {
			label(out, 958., y, if b.len() > 10 { 78. } else { 126. }, 17., PALE, Align::Left, a);
		}
		label(out, 1212., y, if b.len() > 10 { 168. } else { 119. }, 18., WHITE, Align::Right, b);
	}
}

pub struct Detail<'a> {
	pub title: &'a str,
	pub name: &'a str,
	pub description: &'a str,
	pub stats: &'a [String],
	pub fraction: Option<f32>,
}
pub fn details(out: &mut Vec<Prim>, d: Detail<'_>) -> f32 {
	let desc = if d.description.is_empty() {
		0.
	} else {
		(55. + d.description.chars().count() as f32 * 0.68).clamp(88., 224.)
	};
	let h = (110. + desc + 33. * d.stats.len() as f32).min(474.);
	let y = 344. - h * 0.5;
	glass(out, Rect::new(931., y, 304., h));
	label(out, 951., y + 40., 264., 33., WHITE, Align::Left, d.name);
	k::fade_line(out, 951., 1215., y + 66.);
	paragraph(out, Rect::new(951., y + 78., 263., desc), d.description);
	let stats_y = y + h - 24. - d.stats.len() as f32 * 33.;
	for (i, word) in d.stats.iter().enumerate() {
		label(
			out,
			952.,
			stats_y + i as f32 * 33. + 14.,
			263.,
			18.,
			if i == 0 { GOLD } else { WHITE },
			Align::Left,
			word,
		);
	}
	if let Some(k) = d.fraction {
		k::bar(out, Rect::new(952., y + h - 22., 260., 7.), k.clamp(0., 1.), false);
	}
	y + h
}
pub fn wheel(out: &mut Vec<Prim>, rows: &[Item], slot: usize, p: &mut Page) {
	p.wheel = Some(slot);
	p.body = Rect::new(559., 253., 162., 162.);
	p.tilt = false;
	for i in 0..8 {
		let t = i as f32 * std::f32::consts::FRAC_PI_4;
		// Inverse of wheel() in stage.wgsl, at the midpoint of the two wedge rims.
		let radius = (125. + 252.) * 0.5;
		let y = -radius * 0.945 * t.cos();
		let x = 640. + radius * t.sin() + 0.036 * y;
		let y = 360. + y;
		let item = rows.get(i).filter(|v| v.live);
		let look = if i == slot {
			k::Look::Selected
		} else if item.is_some() {
			k::Look::Owned
		} else {
			k::Look::Empty
		};
		k::plate(out, x, y, 105., look);
		if let Some(row) = item {
			if row.id.is_none() && !row.name.is_empty() {
                // A missing disc model and an unfinished thumbnail must
                // still identify the equipped item. Use its localized name.
                let ink=if i==slot {Rgba::rgb(0x184367)} else {WHITE};
                let (a,b)=row.name.split_once(' ').unwrap_or((&row.name,""));
                label(out,x,y-if b.is_empty(){0.}else{9.},82.,15.,ink,Align::Center,a);
                if !b.is_empty(){label(out,x,y+9.,82.,15.,ink,Align::Center,b);}
            } else { icon(out, x, y, 86., row.id, &row.name); }
			if i == slot
				&& let Some(Prim::Image { tint, .. }) = out.last_mut()
			{
				*tint = Rgba::rgb(0x184367);
			}
		}
	}
	if let Some(row) = rows.get(slot).filter(|r| r.live) {
		p.model(row.model, row.id);
		p.heading = angle(row.model);
		label(out, 640., 419., 192., 22., WHITE, Align::Center, &row.name);
		label(out, 640., 447., 166., 16., GOLD, Align::Center, &row.detail);
	}
}

/// Set a secondary stage only on a list page with an unused right column.
pub fn companion(p: &mut Page, model: Option<u16>) {
	if model.is_none() {
		return;
	}
	p.model(model, None);
	p.grounded = true;
	p.heading = 0.36;
	p.body = Rect::new(814., 185., 305., 305.);
}

pub fn title(out: &mut Vec<Prim>, p: &mut Page, words: [&str; 2], model: Option<u16>, mark: u32) {
	p.model(model, Some(mark));
	p.grounded = true;
	p.heading = 0.25;
	p.body = Rect::new(627., 171., 380., 380.);
	let r = Rect::new(357., 45., 780., 104.);
	k::chamfer(out, r, 28., Rgba::rgb(0x496a82), INK, Some((2., ICE)), Some((ICE.tint(0.35), 12.)));
	k::chamfer(out, r.inset(6.), 22., Rgba::rgb(0x183048), INK, Some((1., PALE)), None);
	for (x, y, color) in [(766., 102., INK), (764., 99., Rgba::rgb(0x628ca0)), (763., 95., WHITE)] {
		k::text(out, x, y, FontRole::Condensed, 68., color, Align::Center, 495., 0.02, words[0]);
	}
	k::plate(out, 1062., 95., 123., k::Look::Owned);
	label(out, 1065., 99., 75., 91., INK, Align::Center, words[1]);
	label(out, 1062., 94., 75., 91., GOLD, Align::Center, words[1]);
	k::glow_bar(out, Rect::new(506., 71., 1., 51.), ICE.tint(0.55), 2.);
	k::glow_bar(out, Rect::new(562., 147., 388., 2.), ICE, 7.);
	out.push(Prim::Image {
		rect: Rect::new(373., 34., 126., 126.),
		id: mark,
		tint: WHITE,
		radius: 0.,
	});
}
pub fn front_slots(out: &mut Vec<Prim>, p: &mut Page) {
	let mut title = String::new();
	out.retain(|v| match v {
		Prim::Text(t) if t.x > 440. && t.y < 160. && t.track > 0.15 => {
			title = t.text.clone();
			false
		}
		_ => true,
	});
	if !title.is_empty() {
		header(out, "", "");
		symbol(out, 61., 56., 39., 5, GOLD);
		label(out, 103., 56., 1080., 26., WHITE, Align::Left, &title);
	}
	super::exhibits::place(p, super::exhibits::SHIP, Rect::new(172., 88., 99., 99.));
}
pub fn progression(out: &mut Vec<Prim>, level: usize, count: usize) {
	let step = 264. / count.max(1) as f32;
	glass(out, Rect::new(931., 553., 304., 64.));
	for i in 0..count {
		let x = 950. + (i as f32 + 0.5) * step;
		let active = i + 1 == level;
		k::plate(
			out,
			x,
			585.,
			step.min(44.),
			if active {
				k::Look::Selected
			} else if i < level {
				k::Look::Owned
			} else {
				k::Look::Empty
			},
		);
		label(
			out,
			x,
			585.,
			step - 4.,
			15.,
			if active { INK } else { WHITE },
			Align::Center,
			&format!("V{}", i + 1),
		);
	}
}

/// Framed list surface uses the existing layout's hit targets.
pub fn tray(out: &mut Vec<Prim>, r: Rect) {
	let mut shell = Vec::new();
	glass(&mut shell, r);
	out.splice(0..0, shell);
}

pub fn showcase(p: &mut Page, out: &mut Vec<Prim>, model: Option<u16>, name: &str, body: &str, photo: Option<u32>, grounded: bool) {
	let text_h = if body.is_empty() {
		0.
	} else {
		(55. + body.chars().count() as f32 * 0.47).clamp(67., 197.)
	};
	let h = 79. + text_h;
	let y = 628. - h;
	let r = Rect::new(758., y, 454., h);
	glass(out, r);
	label(out, 782., y + 36., 405., 30., WHITE, Align::Left, name);
	if text_h > 0. {
		k::fade_line(out, 781., 1187., y + 61.);
		paragraph(out, Rect::new(782., y + 72., 404., text_h), body);
	}
	if let Some(id) = photo {
		let ph = (y - 130.).min(280.);
		let area = Rect::new(750., y - ph - 15., 474., ph);
		glass(out, area);
		out.push(Prim::Image {
			rect: area.inset(9.),
			id,
			tint: WHITE,
			radius: 7.,
		});
	} else if let Some(id) = model {
		let size = ((y - 135.) / 1.39).min(302.);
		super::exhibits::place(p, id, Rect::new(985. - size * 0.5, 118., size, size));
		p.grounded = grounded;
	}
}
pub fn angle(model: Option<u16>) -> f32 {
	if model.is_some() { -0.72 } else { 0. }
}

pub fn comic(p: &mut Page, out: &mut Vec<Prim>) {
	let mut name = String::new();
	out.retain(|v| match v {
		Prim::Text(t) if t.y > 190. && t.y < 250. && t.px > 25. => {
			name = t.text.clone();
			false
		}
		_ => true,
	});
	if !name.is_empty() {
		header(out, &name, "");
		super::exhibits::place(p, super::exhibits::BOOK, Rect::new(925., 211., 228., 228.));
		symbol(out, 640., 234., 45., 5, GOLD);
	}
}
pub fn issue(p: &mut Page, out: &mut Vec<Prim>) {
	// Leave prompts and decision rectangles where the input controller put them.
	let occupied = out.iter().any(|v| matches!(v,Prim::Text(t) if (280.0..490.).contains(&t.y)));
	if occupied {
		return;
	}
	out.retain(|v| !matches!(v,Prim::Chamfer{rect,..} if rect.y==154. && rect.w>460.));
	tray(out, Rect::new(82., 160., 595., 123.));
	tray(out, Rect::new(82., 508., 1115., 114.));
	for v in out.iter_mut() {
		if let Prim::Text(t) = v
			&& (200.0..245.).contains(&t.y)
		{
			t.max_w = 498.;
			t.px = 36.;
		}
	}
	out.retain(|v| !matches!(v,Prim::RRect{rect,..} if (250.0..265.).contains(&rect.y) && rect.h<=2.));
	super::exhibits::place(p, super::exhibits::BOOK, Rect::new(782., 118., 269., 269.));
}

/// Use empty space in an editor's right column only when its localized help fits above it.
pub fn editor(page: &mut Page, out: &mut Vec<Prim>) -> bool {
	let editor = out
		.iter()
		.any(|v| matches!(v,Prim::ClipPush{rect,..} if (rect.y-205.).abs()<1. && rect.w>650. && rect.w<665.));
	if !editor {
		return false;
	}
	let mut bottom = 240_f32;
	let mut clear = true;
	for v in out.iter_mut() {
		match v {
			Prim::Text(t) if t.x > 755. && (392.0..557.).contains(&t.y) => clear = false,
			Prim::Chamfer { rect, .. } if rect.x > 90. && rect.x < 125. && rect.w > 590. && rect.h >= 25. => {
				bottom = bottom.max(rect.bottom())
			}
			_ => {}
		}
	}
	let area = Rect::new(89., 151., 647., (bottom - 130.).clamp(170., 483.));
	tray(out, area);
	if bottom < 410. {
		page.center_short(out, (363. - area.cy()).clamp(0., 128.));
	}
	clear
}
