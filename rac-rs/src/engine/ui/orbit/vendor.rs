//! The vendor consumes exactly the same offer, price quote and decision controls.
use super::*;
use crate::ui::orbit::{Page, pages, paint};
pub fn build(f: &Facts, look: Look) -> (Page, Built) {
	let lang = look.lang.min(4);
	let mut p = Page::new(if f.armor { 32 } else { 31 });
	let mut out = Vec::new();
	let title = word(if f.armor { &ARMOR } else { &TITLE }, lang);
	paint::header(&mut out, "", &commas(i64::from(f.bolts)));
	paint::label(&mut out, 105., 56., 800., 28., paint::WHITE, Align::Left, &title.to_uppercase());
	paint::symbol(&mut out, 61., 56., 42., 11, paint::GOLD);
	let items = f
		.names
		.iter()
		.enumerate()
		.map(|(i, name)| {
			let model = f.models.get(i).copied().flatten();
			let cost = f.prices.get(i).copied().flatten().or_else(|| (i == f.sel).then_some(f.cost));
			let detail = cost.map(|n| commas(n as i64)).unwrap_or_default();
			let id = if f.armor {
				silhouette(model).or(Some(paint::BADGE))
			} else {
				// The ammo sign belongs to the ammo row alone.
				silhouette(model).or(model.is_none().then_some(paint::BADGE + 10))
			};
			pages::Item {
				name: name.clone(),
				detail,
				id,
				dim: cost.is_none_or(|n| i64::from(n) > i64::from(f.bolts)),
				live: true,
				model,
			}
		})
		.collect::<Vec<_>>();
	let rows = pages::list(
		&mut p,
		&mut out,
		pages::List {
			caption: &word(&COST, lang),
			items: &items,
			selected: f.sel,
			total: f.count,
		},
	);
	if f.count == 0 {
		paint::paragraph(&mut out, Rect::new(65., 215., 254., 333.), &f.empty);
	}
	let mut buy = None;
	if f.count != 0 {
		let msg = if let Some(p) = &f.pal_bulk {
			let suffix = if f.maxed() { &p[5] } else if !f.can_buy() { &p[8] } else { "" };
			format!("{}  {}", f.quote(lang), suffix)
		} else if f.maxed() { word(&MAXED, lang) } else { f.quote(lang) };
		let labels = [format!("{}   {}", word(&COST, lang), msg)];
		let bottom = pages::details(
			&mut out,
			pages::Detail {
				title: "",
				name: &f.name,
				description: &f.desc,
				stats: &labels,
				fraction: None,
			},
		);
		let r = Rect::new(937., bottom + 12., 292., 48.);
		if f.can_buy() {
			paint::focus(&mut out, r);
			buy = Some(r);
		} else {
			paint::glass(&mut out, r);
		}
		paint::label(
			&mut out,
			r.cx(),
			r.cy(),
			r.w - 20.,
			20.,
			if buy.is_some() { paint::INK } else { paint::PALE.tint(0.65) },
			Align::Center,
			&word(&BUY, lang),
		);
	}
	p.model(f.model, thumbnail(f.model).or(f.model.is_none().then_some(paint::BADGE + 10)));
	if f.ammo && f.model.is_none() {
		p.model = Some(crate::ui::orbit::exhibits::AMMO);
	}
	p.heading = pages::angle(f.model);
	if f.armor {
		p.grounded = true;
		p.heading = 0.4;
		p.body = Rect::new(419., 101., 442., 442.);
	}
	if f.confirm {
		p.model = None;
		p.stand = false;
		p.list = None;
	}
	let ask = f.confirm.then(|| confirm(&mut out, f, lang, look));
	let hints = [
		Hint {
			kind: HintKind::Change,
			text: word(&BUY, lang),
		},
		Hint {
			kind: HintKind::Back,
			text: word(&EXIT, lang),
		},
	];
	let boxes = k::hint_boxes(
		&FontMeasure,
		&hints[usize::from(f.count == 0)..],
		look.device,
		look.glyphs,
		640.,
		k::grid::HINT_Y_LOW,
	);
	k::draw_hints(&mut out, &boxes, look.glyphs);
	if f.confirm {
		paint::adapt(&mut out);
	}
	let (rows, buy) = if ask.is_some() { (Vec::new(), None) } else { (rows, buy) };
	(
		p,
		Built {
			yes: ask.map(|a| a.0),
			no: ask.map(|a| a.1),
			prims: out,
			rows,
			buy,
			hints: boxes.iter().map(|b| (b.kind, b.rect)).collect(),
		},
	)
}
