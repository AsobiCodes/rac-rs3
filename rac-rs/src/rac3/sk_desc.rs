//! Read the same row, skin and localized text tables as the Special menu.
//! The list allocation and text bank move between levels. In particular,
//! the old Phoenix scratch slots contain floating point data on Aquatos.
use crate::modern2_sp::{Facts, Kind, SKILLS_OFF};
use crate::modern2_vendor::{armor_shop, label};
use crate::nm3_hand::{hi_lo, jal_of};
use crate::pause_root::rd;

fn ptr(a: u32) -> bool {
	(0x10_0000..0x200_0000).contains(&a)
}

fn handler(root: u32) -> Option<u32> {
	ptr(root).then_some(())?;
	Some(root + SKILLS_OFF + 0x548)
}

/// The page asks for list 0. Its accessor walks slots of 0xb4 bytes.
/// The window row lives two words into the list structure.
pub fn widget(ram: &[u8], root: u32) -> Option<u32> {
	let r = |a| rd(ram, a).unwrap_or_default();
	let h = handler(root)?;
	if r(h+0x20)>>26 != 3 || r(h+0x24) != 0x202d { return None; }
	let g = jal_of(&r, h+0x20);
	if !ptr(g) || r(g+0x10)>>16 != 0x3c13 || r(g+0x4c) != 0x263100b4
		|| r(g+0x58) != 0x240200b4 || r(g+0x5c)>>16 != 0x2663 { return None; }
	let base = hi_lo(&r, g+0x10, g+0x5c);
	ptr(base).then(|| base+8)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Tables {
	bank: u32,
	n: u32,
	points: u32,
	skills: u32,
	locations: u32,
}

impl Tables {
	pub fn read(ram: &[u8], root: u32) -> Option<Self> {
		let h = handler(root)?;
		let r = |a| rd(ram, a).unwrap_or_default();
		if r(h+0x210)>>26 != 3 || r(h+0x210) != r(h+0x248) || r(h+0x24c) != 0x8c440008
			|| r(h+0x338) != 0x2e22001e || r(h+0x94)>>16 != 0x3c04 || r(h+0x98)>>16 != 0x2484
			|| r(h+0xb8) != 0x24030014 || r(h+0xc0)>>16 != 0x3c02 || r(h+0xc8)>>16 != 0x2442
			|| r(h+0xd0) != 0x8c650000 || r(h+0x154)>>16 != 0x3c03 || r(h+0x160)>>16 != 0x2463 {
			return None;
		}
		let (bank,n) = crate::menu_sites::bank_for_get(ram, jal_of(&r,h+0x210))?;
		let points = hi_lo(&r, h+0x94, h+0x98);
		let skills = hi_lo(&r, h+0xc0, h+0xc8);
		let locations = hi_lo(&r, h+0x154, h+0x160);
		if ![points, skills, locations].into_iter().all(ptr) { return None; }
		Some(Self { bank, n, points, skills, locations })
	}

	pub fn sources(self, ram: &[u8], buf: u32, kind: Kind) -> Option<[&[u8]; 3]> {
		let slice = |p: u32, n: usize| ram.get(p as usize..p as usize+n);
		match kind {
			Kind::Skins => Some([slice(buf+0x320, 176)?, &[], &[]]),
			Kind::Skills => Some([slice(self.skills, 20*30)?, slice(self.locations, 8*60)?, slice(self.points, 64)?]),
			_ => None,
		}
	}

	fn text(self, ram: &[u8], id: u32) -> String {
		if id == 0 || id >= 0x10000 { return String::new(); }
		label(ram, self.bank, self.n, id)
	}

	fn skin(self, ram: &[u8], buf: u32, f: &mut Facts) -> Option<()> {
		let table = buf + 0x320;
		let config = table + 10*16;
		if rd(ram, config)? != 0x320 || rd(ram, config+4)? != buf || rd(ram, config+8)? != 0x1c
			|| rd(ram, config+12)? as usize != f.names.len() { return None; }
		// The unlock table includes hidden slots interleaved with visible ones.
		let mut visible = (0..10).map(|i| table+16*i).filter(|&p| rd(ram, p+8).is_some_and(|price| price != 0xff));
		let row = visible.nth(f.cur)?;
		if visible.count()+f.cur+1 != f.names.len() || self.text(ram, rd(ram, row)?) != *f.names.get(f.cur)? { return None; }
		let price = rd(ram, row+8)?;
		let index = rd(ram, row+12)?;
		let tier = match index {
			u32::MAX => armor_shop::equipped_tier(ram)?,
			t if (armor_shop::TIERS..armor_shop::SUITS).contains(&(t as usize)) => t,
			_ => return None,
		};
		f.model = Some(armor_shop::FIRST + tier as u16);
		f.desc = self.text(ram, rd(ram, row+4)?);
		// The guest zeroes already purchased prices before creating its list.
		if (1..255).contains(&price) {
			f.price = Some(price);
			f.currency = self.text(ram, 0xbab);
		}
		Some(())
	}

	/// Mission headings use both the site and planet, even before the
	/// three-row Classic animation has updated the formatted location.
	pub fn mission_place(self, ram: &[u8], level: u32) -> Option<String> {
		if !(1..60).contains(&level) { return None; }
		let p = self.locations + 8*level;
		let a = self.text(ram, rd(ram,p)?);
		let b = self.text(ram, rd(ram,p+4)?);
		match (a.is_empty(),b.is_empty()) {
			(true,true) => None,
			(true,_) => Some(b),
			(_,true) => Some(a),
			_ if a == b => Some(a),
			_ => Some(format!("{a}, {b}")),
		}
	}

	pub fn location(self, ram: &[u8], level: u32) -> Option<String> {
		if !(1..60).contains(&level) { return None; }
		let secondary = level >= 30 || matches!(level, 1|2|4|5|8|9|10|13|14|18|23|27|28|29);
		let loc = self.locations + 8*level + if secondary { 4 } else { 0 };
		let s = self.text(ram, rd(ram,loc)?);
		(!s.is_empty()).then_some(s)
	}

	fn skills(self, ram: &[u8], f: &mut Facts) -> Option<()> {
		f.points = crate::modern2_sp::points_at(ram, self.points);
		for i in 0..f.names.len() {
			let row = self.skills + 20*i as u32;
			let level = rd(ram, row)?;
			// The retail page uses the second name for the following locations
			// and for each individual comic episode. Preserve duplicate titles.
			let planet = self.location(ram,level).unwrap_or_default();
			if i == f.cur {
				f.planet = planet.clone();
				if f.locked.get(i) == Some(&false) && self.text(ram, rd(ram, row+4)?) == f.names[i] {
					f.desc = self.text(ram, rd(ram, row+8)?);
				}
			}
			f.extra.push(planet);
		}
		Some(())
	}

	pub fn fill(self, ram: &[u8], buf: u32, f: &mut Facts) {
		if !ptr(buf) { return; }
		match f.kind {
			Kind::Skins => { self.skin(ram, buf, f); }
			Kind::Skills => { self.skills(ram, f); }
			_ => {}
		}
	}
}
