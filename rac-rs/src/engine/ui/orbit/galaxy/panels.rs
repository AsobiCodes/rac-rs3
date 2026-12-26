use super::super::super::{
	kit::skin2 as k,
	prim::{Align, FontRole, Rgba},
};
use super::super::paint::*;
use super::{Chart, Flight, Hit, Prim, Rect};
pub(super) fn paint(f: &mut Flight, c: &Chart, keys: Option<&super::Controls>) -> Vec<Prim> {
	let mut out = vec![];
	let o = &mut out;
	k::frame_window(o);
	let slide = (1. - super::smooth(f.intro)) * 26.;
	let x = 34. - slide;
	let n = c.rows.len();
	let top = c.selected.saturating_sub(4).min(n.saturating_sub(9));
	let h = 72. + n.min(9) as f32 * 49.;
	let y = 350. - h * 0.5;
	glass(o, Rect::new(x, y, 270., h));
	k::text(
		o,
		x + 15.,
		y + 30.,
		FontRole::Condensed,
		24.,
		ICE,
		Align::Left,
		177.,
		0.035,
		c.title,
	);
	label(
		o,
		x + 253.,
		y + 31.,
		64.,
		17.,
		PALE,
		Align::Right,
		&format!("{} / {}", c.selected + 1, n),
	);
	k::fade_line(o, x + 14., x + 255., y + 51.);
	for (i, d) in c.rows.iter().enumerate().skip(top).take(9) {
		let r = Rect::new(x + 10., y + 60. + (i - top) as f32 * 49., 248., 44.);
		f.hits.push((r, Hit::Destination(i), false));
		let sel = i == c.selected;
		if sel {
			focus(o, r);
		} else {
			k::chamfer(
				o,
				r,
				6.,
				Rgba::rgba(28, 66, 99, 0.65),
				Rgba::rgba(3, 19, 42, 0.82),
				Some((0.7, ICE.tint(0.27))),
				None,
			);
		}
		let available = keys.is_none_or(|k| k.enabled(i));
		let color = if sel {
			INK
		} else if d.done || !available {
			PALE
		} else {
			WHITE
		};
		let mark = if sel { INK } else { ICE };
		if c.here == Some(i) {
			k::plate(o, r.x + 20., r.cy(), 29., k::Look::Owned);
			k::glow_bar(o, Rect::new(r.x + 17., r.cy() - 3., 6., 6.), GOLD, 4.);
		} else {
			label(o, r.x + 20., r.cy(), 28., 15., mark, Align::Center, &format!("{:02}", i + 1));
		}
		label(o, r.x + 41., r.cy(), if available { 197. } else { 173. }, 18., color, Align::Left, d.name);
		if !available { super::actions::lock(o, r, mark); }
	}
	if n > 9 {
		let dy = 436. / n as f32;
		k::glow_bar(o, Rect::new(x + 263., y + 60. + dy * top as f32, 2., dy * 9.), ICE, 3.);
	}
	let x = 967. + slide;
	let here = c.here == Some(c.selected);
	let photo = if c.photo.is_some() { 154. } else { 0. };
	let body = if c.note.is_empty() {
		0.
	} else if c.note.chars().count() < 26 {
		43.
	} else {
		87.
	};
	let price = if c.amount.is_empty() { 0. } else { 39. };
	let h = 178. + photo + body + price;
	let mut y = 350. - h * 0.5;
	glass(o, Rect::new(x, y, 278., h));
	k::text(
		o,
		x + 15.,
		y + 32.,
		FontRole::Condensed,
		29.,
		GOLD,
		Align::Left,
		246.,
		0.012,
		c.rows[c.selected].name,
	);
	k::fade_line(o, x + 14., x + 263., y + 55.);
	y += 67.;
	if let Some(id) = c.photo {
		let rect = Rect::new(x + 13., y, 252., 142.);
		k::art_box(o, rect);
		o.push(Prim::Image {
			rect: rect.inset(3.),
			id,
			tint: WHITE,
			radius: 3.,
		});
		y += photo;
	}
	paragraph(o, Rect::new(x + 16., y, 246., body), c.note);
	y += body;
	if price > 0. {
		k::fade_line(o, x + 15., x + 262., y + 1.);
		if let Some(keys) = keys {
            super::actions::amount(o, keys, x, y, c.amount);
        } else {
            label(o, x + 16., y + 19., 245., 19., ICE, Align::Left, c.amount);
        }
		y += price;
	}
	if let Some(keys) = keys {
		super::actions::paint(f, c, keys, o, x, y);
		return out;
	}
	for (i, (act, key, t)) in [
		(Hit::Secondary, c.leads[0].as_str(), c.secondary),
		(
			Hit::Travel,
			c.leads[1].as_str(),
			if here { c.local } else { c.travel },
		),
	]
	.into_iter()
	.enumerate()
	{
		let r = Rect::new(x + 13., y + i as f32 * 47., 252., 42.);
		f.hits.push((r, act, false));
		if i == 1 && here {
			k::chamfer(o, r, 8., Rgba::rgb(0x14435c), INK, Some((1., ICE)), None);
			label(o, r.cx(), r.cy(), 223., 19., ICE, Align::Center, t);
		} else {
			k::button(o, r, i == 1, key, t);
		}
	}
	out
}
