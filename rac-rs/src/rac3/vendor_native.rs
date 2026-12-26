//! Weapon shop input handler. PAL Marcadia 0x4cd690, Florana 0x493b70.
//! The menu, item database, text table and callbacks relocate with level code.
//! Decode the game's own operands once and check the shape before installing.
use crate::nm3_hand as nh;
use crate::pause_root::rd;
use crate::modern2_vendor::{self as shop, Req};
use ee_oracle::cpu::Cpu;
use std::sync::Mutex;

mod bulk;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Site {
	pub handler: u32,
	pub base: u32,
	pub items: u32,
	pub bank: u32,
	pub len: u32,
	pub timer: u32,
	pub quantity: u32,
	answer: u32,
	close: u32,
	refresh: u32,
	stop: u32,
	bulk: Option<bulk::Dispatch>,
}

impl Site {
	pub(crate) fn supports_bulk(self) -> bool { self.bulk.is_some() }
}

static ACTIVE: Mutex<Option<Site>> = Mutex::new(None);

pub fn current() -> Option<Site> {
	*ACTIVE.lock().unwrap()
}

pub fn decode(ram: &[u8], h: u32) -> Option<Site> {
	let r = |a| rd(ram, a).unwrap_or_default();
	if h < 0x401520 || r(h) != 0x27bdffd0 || r(h + 8) != 0xffb00000 || r(h + 12) != 0xffb20010
		|| r(h + 32) != 0x8e020084 || r(h + 0x8c) != 0x8e020740 || r(h + 0xac) != 0xae020080
		|| r(h - 0x1520) != 0x27bdffb0 || r(h - 0xf64) != 0x92050000
		|| r(h - 0x12c) >> 16 != 0x2784 || r(h - 0x147c) != 0x244c2ca0
		|| r(h - 0x1478) != 0x246b25c0 || r(h - 0x1464) != 0x246627f0 { return None; }
	let jump = |a| (r(a) >> 26 == 3).then(|| nh::jal_of(&r, a)).filter(|&p| (0x100000..0x1fff000).contains(&p));
	let msg = jump(h - 0x1380)?;
	let find = jump(msg + 8)?;
	let base = nh::hi_lo(&r, h + 4, h + 16);
	let items = nh::hi_lo(&r, h + 0x310, h + 0x320);
	let timer = nh::hi_lo(&r, h - 0x13bc, h - 0x13b8);
	let quantity = nh::hi_lo(&r, h - 0x12c0, h - 0x12bc);
	let bank = nh::hi_lo(&r, msg + 32, msg + 36);
	let len = nh::hi_lo(&r, find, find + 12).checked_add(44)?;
	if ![base, items, timer, quantity, bank, len].iter().all(|v| (0x100000..0x400000).contains(v)) { return None; }
	Some(Site { handler: h, base, items, timer, quantity, bank, len, answer: r(h - 0x12c) & 65535,
		bulk: bulk::decode(&r, h, base, jump(h - 0x1370)?),
		close: jump(h + 0x4b4)?, refresh: jump(h - 0x1350)?, stop: jump(h + 0x108)? })
}

/// The shop is up: +8 from entry through the closing animation; +0 = 2 stays after it.
pub fn open(ram: &[u8], s: Site) -> bool {
	rd(ram, s.base + 8) == Some(1) && rd(ram, s.base).is_some_and(|v| v <= 2)
}

pub fn discover(ram: &[u8]) -> Option<Site> {
	let lo = 0x400000;
	let range = ram.get(lo..ram.len().min(0x1000000))?;
	range.chunks_exact(4).enumerate().find_map(|(i, b)| {
		(b == 0x27bdffd0u32.to_le_bytes()).then(|| decode(ram, (lo + i*4) as u32)).flatten()
	})
}

pub fn flushed(c: &mut Cpu, site: Option<Site>) {
	let valid = site.filter(|s| decode(&c.mem.ram, s.handler) == Some(*s));
	*ACTIVE.lock().unwrap() = valid;
	if let Some(s) = valid {
		nh::install(c, s.handler, "rc3_vendor", hand);
		crate::vendor_past::flushed(c, s);
		if let Some(d) = s.bulk { nh::install(c, d.callback, "rc3_vendor_bulk", bulk::hand); }
	}
}

fn hand(c: &mut Cpu) -> bool {
	let Some(s) = current().filter(|s| s.handler == c.pc) else { return false };
	if crate::vendor_exit::dead() { return false; }
	crate::vendor_exit::ran();
	crate::vendor_past::tidy(c, s);
	let Some((req, expected)) = shop::take() else { return false };
	let a = s.base;
	let Some(f) = shop::read(&c.mem.ram, s) else {
		eprintln!("rac3: vendor: {req:?} refused by our page: no offer to read any more (step {})", c.mem.rd32(a+0x84));
		return false
	};
	// [P91] A Back needs no matching offer, only the same question or none. It stays asked for (vendor_exit.rs) until it is done below.
	let differs = f.sel != expected.sel || f.confirm != expected.confirm || f.name != expected.name
		|| f.free != expected.free || f.ammo != expected.ammo || f.armor != expected.armor
		|| f.model != expected.model || (f.armor && f.models != expected.models);
	if differs && !(req == Req::Leave && shop::question(&f) == shop::question(&expected)) {
		eprintln!("rac3: vendor: {req:?} refused by our page: drawn {} \"{}\" question {}, now {} \"{}\" question {}", expected.sel, expected.name, expected.confirm, f.sel, f.name, f.confirm);
		return false;
	}
	let (r, pc, npc) = (c.r, c.pc, c.npc);
	let phase = c.mem.rd32(a+0x84);
	match req {
		Req::Tile(i) if phase == 0 && i < f.count && i != f.sel => {
			let old = c.mem.rd32(a + 0x78);
			c.mem.wr32(a+0x80, i as u32);
			c.mem.wr32(a+0x6c, 0);
			if c.mem.rd8(a+0x88) != 0 { c.mem.wr32(a+0x8c, 1); }
			if old != u32::MAX && !f.armor {
				nh::call(c, s.stop, &[old, 0]);
				c.mem.wr32(a+0x78, u32::MAX);
			}
			nh::call(c, s.refresh, &[]);
		}
		Req::Leave if phase == 0 => {
			nh::call(c, s.close, &[]);
			shop::left();
		}
		Req::Buy if phase == 0 && f.can_buy() && expected.cost == f.cost => c.mem.wr32(a+0x84, 1),
		Req::Buy | Req::Leave if f.confirm => {
			let yes = req == Req::Buy;
			if yes && (!f.can_buy() || expected.cost != f.cost) {
				eprintln!("rac3: vendor: Buy refused by our page: price {} (drawn {}), bolts {}", f.cost, expected.cost, f.bolts);
				return false;
			}
			if f.armor {
				// The armor callback consumes the same result byte in phase 3.
				// It rechecks funds, debits the price, equips and closes the shop.
				let answer = (c.g(28) as u32).wrapping_add(s.answer as i16 as i32 as u32);
				c.mem.wr8(answer, u8::from(yes));
				c.mem.wr32(a+0x84, 3);
				shop::left();
			} else if f.ammo {
				bulk::answer(c, s, &f, yes, nh::call);
				shop::left();
			} else if phase == 2 {
				shop::left();
				// Phase 4 is the game's normal validation, payment and unlock path.
				let answer = (c.g(28) as u32).wrapping_add(s.answer as i16 as i32 as u32);
				c.mem.wr8(answer, u8::from(yes));
				c.mem.wr32(a+0x84, 4);
			}
		}
		Req::Tile(_) => {}
		_ => eprintln!("rac3: vendor: {req:?} refused by our page: step {phase}, question {}, price {} (drawn {}), bolts {}", f.confirm, f.cost, expected.cost, f.bolts),
	}
	(c.r, c.pc, c.npc) = (r, pc, npc);
	if nh::log_on() { eprintln!("rac3: native vendor {req:?} tile={} phase={phase} bolts={}", f.sel, f.bolts); }
	false
}
