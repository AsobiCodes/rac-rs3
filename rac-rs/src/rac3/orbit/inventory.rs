use super::*;
use crate::{modern2_grid as mg, modern2_grid_page as gp};
use ui::{
	kit::skin2 as k,
	orbit::{pages::*, paint::*},
	prim::Align,
};

pub fn item(c: &mg::Cell, icon: Option<u32>, ammo: bool) -> Item {
	let mut detail = if c.item != 0 { c.label() } else { String::new() };
	if let Some((n, max)) = c.ammo.filter(|_| ammo) {
		detail.push_str(&format!("    {n} / {max}"));
	}
	Item {
		name: if c.name.starts_with('#') { String::new() } else { c.title().to_owned() },
		live: c.item != 0,
		dim: false,
		model: c.model,
		id: silhouette(c.model).or(icon),
		detail,
	}
}
pub fn page(f: &mg::Facts, b: &gp::Built, l: &mut PageLayout, sel: usize) -> (Page, Vec<Prim>) {
	let s = &b.screen;
	let mut p = Page::new(10 + f.kind as u32);
	let mut out = Vec::new();
	tabs(&mut out, s, l);
	footer(&mut out, s, l);
	for m in &l.menu {
		p.map(m.rect, m.rect);
	}
	for h in &l.hints {
		p.map(h.rect, h.rect);
	}
	let rows = f
		.cells
		.iter()
		.enumerate()
		.map(|(i, c)| {
			let icon = if c.model.is_none() {
				if f.kind == mg::Kind::Items {
					vp::prepare(suit().into_iter());
					silhouette(suit().filter(|_| i == 0)).or(Some(BADGE + i as u32))
				} else {
					crate::icons::grid(f.kind, i)
				}
			} else {
				None
			};
			let mut r = item(c, icon, false);
			if matches!(f.kind, mg::Kind::Items | mg::Kind::Gadgets) {
				r.detail.clear();
			}
			r
		})
		.collect::<Vec<_>>();
	let title = s.menu.iter().find(|t| t.selected).map_or("", |t| &t.text);
	for (i, r) in list(
		&mut p,
		&mut out,
		List {
			caption: title,
			items: &rows,
			selected: sel,
			total: f.kind.cells(),
		},
	) {
		if let Some((_, target)) = b.cells.get(i) {
			p.map(r, *target);
		}
	}
	let c = rows.get(sel).filter(|r| r.live);
	let armor = f.kind == mg::Kind::Items && sel == 0 && c.is_some();
	let model = if armor { suit() } else { c.and_then(|c| c.model) };
	p.model(model, rac_engine::vendor_page::thumbnail(model).or(c.and_then(|x| x.id)));
	p.heading = super::gear::angle(model);
	if f.kind == mg::Kind::Weapons && rac_engine::devtune::f32("weapon_upright", 0.) > 0.5 {
		p.model_basis = model.and_then(super::show::weapon_basis);
		if c.is_some() && rac_engine::devtune::f32("weapon_fit", 1.) > 0.5 {
			// Leave room for the label at y=122 and the optional XP bar ending at y=149.
			p.model_top = Some(if gp::frac_of(&f.next).is_some() { 159. } else { 142. });
		}
	}
	if f.kind == mg::Kind::Items && !armor && c.is_some_and(|c| c.model.is_none()) {
		use ui::orbit::exhibits::*;
		p.model = Some(match sel {
			1 => CHIP,
			2 => BOLT,
			3 => MAP,
			4 => CONSOLE,
			_ => BOOK,
		});
		p.heading = 0.36;
	}
	if armor {
		p.grounded = true;
		p.still = true;
		p.heading = 0.22;
		p.body = Rect::new(418., 98., 444., 444.);
	}
	if f.kind == mg::Kind::Quick {
		let mut side = Vec::new();
		gp::side_quick(&mut side, f, f.cells.get(sel));
		// Replace the eight legacy thumbnails and their initials without changing assignment targets.
		let s = k::grid::SIDE_PANEL;
		let hub = (s.cx(), s.y + 150.);
		side.retain(|v| {
			!matches!(v,Prim::Text(t) if (t.y-hub.1).abs()<130.) && !matches!(v,Prim::Image{rect,..} if (rect.cy()-hub.1).abs()<130.)
		});
		for (i, key) in f.ring.iter().take(8).enumerate() {
			if let Some(cell) = f.cells.iter().find(|c| c.item == *key && *key != 0) {
				let (x, y) = gp::ring_slot(hub, 92., i);
				paint::icon(&mut side, x, y, 55., silhouette(cell.model), &cell.name);
				if i == f.slot
					&& let Some(Prim::Image { tint, .. }) = side.last_mut()
				{
					*tint = INK;
				}
			}
		}
		out.extend(side);
		paint::adapt(&mut out);
		// Keep the original eight assignment targets and ring toggle together.
		let panel = k::grid::SIDE_PANEL;

		p.body = Rect::new(369., 163., 350., 350.);
		let centre = (panel.cx(), panel.y + 150.);
		for (x, y) in std::iter::once(centre).chain((0..8).map(|i| gp::ring_slot(centre, 92., i))) {
			let r = Rect::new(x - 32., y - 32., 64., 64.);
			p.map(r, r);
		}
	} else {
		readout(&mut out, f, sel, c, title);
	}
	if gp::upgrade_slot(f).is_some() {
		let r = crate::hero_tree::WEAPON;
		let key = if s.device == ui::Device::Keyboard { "U" } else { "R3" };
		let lang = crate::host_screens::look().lang.min(4);
		k::button(
			&mut out,
			r,
			true,
			key,
			["Upgrade", "Améliorer", "Aufwerten", "Mejorar", "Potenzia"][lang],
		);
		p.map(r, gp::UPGRADE);
	}
	if f.kind == mg::Kind::Weapons {
		crate::hero_tree::weapons(&mut p, &mut out);
	}
	(p, out)
}

fn readout(out: &mut Vec<Prim>, f: &mg::Facts, sel: usize, c: Option<&Item>, title: &str) {
	let mut stats = Vec::new();
	if let Some(it) = &f.items {
		for i in 0..2 {
			stats.push(it.labels[i].clone());
			let labels = [crate::l10n::FOUND, crate::l10n::REMAIN, crate::l10n::USED];
			stats.push(
				labels
					.iter()
					.enumerate()
					.map(|(j, l)| format!("{} {}", crate::l10n::word(l), it.counters[3 * i + j]))
					.collect::<Vec<_>>()
					.join("   "),
			);
		}
	} else {
		if let Some((n, max)) = f.cells.get(sel).and_then(|c| c.ammo).filter(|_| f.kind == mg::Kind::Weapons) {
			let prefix = f.ammo.split_once(':').map_or("Ammo", |(label, _)| label); // the game's own text is empty while a mod sets the magazine
			stats.push(format!("{prefix}  {n} / {max}"));
		}
		if let Some(label) = &f.mods_label {
			stats.push(label.clone());
		}
		if !f.power.is_empty() {
			stats.push(f.power.clone());
		}
	}
	let name = c.map_or("", |v| v.name.as_str());
	let description = if f.kind == mg::Kind::Items {
		f.items.as_ref().map_or(f.desc.as_str(), |it| &it.desc)
	} else {
		&f.desc
	};
	details(
		out,
		Detail {
			title,
			name,
			description,
			stats: &stats,
			fraction: f
				.cells
				.get(sel)
				.and_then(|c| c.ammo)
				.filter(|_| f.kind == mg::Kind::Weapons)
				.map(|(n, m)| n as f32 / m.max(1) as f32),
		},
	);
	// No row of V1 to V5 here any more: the list on the left says the level.
	if f.kind == mg::Kind::Weapons && c.is_some() {
		let lv = if let Some(own) = &f.cells[sel].level {
			own.clone()
		} else if f.level_txt.is_empty() {
			format!("{} {}", crate::l10n::word(&crate::l10n::LV), u32::from(f.cells[sel].tier) + 1)
		} else {
			f.level_txt.clone()
		};
		label(out, 492., 122., 143., 19., GOLD, Align::Left, &lv);
		label(out, 788., 122., 151., 17., WHITE, Align::Right, &f.next);
		if let Some(frac) = gp::frac_of(&f.next) {
			k::bar(out, Rect::new(492., 143., 296., 6.), frac, true);
		}
	}
}
