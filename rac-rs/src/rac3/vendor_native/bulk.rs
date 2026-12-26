//! Max out Ammo is instant in retail. Its phase-one callback rebuilds the
//! list and plays sound 7 even on a neutral pad.
use super::{current, nh, rd, shop, Cpu, Site};
use rac_engine::vendor_page::Facts;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Dispatch {
	pub(super) callback: u32,
	rebuild: u32,
	sound: u32,
}

pub(super) fn decode(r: &impl Fn(u32) -> u32, h: u32, base: u32, rebuild: u32) -> Option<Dispatch> {
	let callback = nh::jal_of(r, h - 0x124);
	let sound = nh::jal_of(r, h - 0x1360);
	if !nh::top_ok(r(h - 0x124), nh::JAL) || callback != h - 0x1520
		|| nh::hi_lo(r, callback + 4, callback + 12) != base
		|| r(h - 0x138) != 0x90440153 || r(h - 0x14e0) != 0x8cc30084
		|| r(h - 0x14c4) != 0x90620152 || r(h - 0x14b8) != 0x8cc20754
		|| r(h - 0x1490) != 0x30620040 || r(h - 0x134c) != 0xae200084
		|| r(h - 0x1368) != 0x8e260028 || r(h - 0x1364) != 0x24040007
		|| r(h - 0x135c) != 0x24050011 || !nh::top_ok(r(h - 0x1360), nh::JAL)
		|| r(h - 0x138c) != r(h - 0x1360) || !(0x100000..0x1fff000).contains(&sound) {
		return None;
	}
	Some(Dispatch { callback, rebuild, sound })
}

// The first field of a click has a pre-click offer. Check the actual phase
// in RAM, so this covers that field as well as a restored confirmation.
fn pending(ram: &[u8], s: Site, f: &Facts) -> bool {
	let a = s.base;
	if !f.ammo || f.armor || f.cost == 0 || f.sel >= f.count || f.count > 66
		|| rd(ram, a) != Some(1) || rd(ram, a+8) != Some(1) || rd(ram, a+0x50) != Some(0)
		|| rd(ram, a+0x84) != Some(1) || rd(ram, a+0x80) != Some(f.sel as u32)
		|| rd(ram, a+0x740) != Some(f.count as u32) || rd(ram, a+0x754) != Some(f.cost) {
		return false;
	}
	let row = a + 0x140 + 20 * f.sel as u32;
	rd(ram, row+16).is_some_and(|tags| tags >> 16 == 1) // bulk, not the extra action
}

fn owns(c: &Cpu, s: Site, offer: Option<&Facts>) -> bool {
	s.bulk.is_some_and(|d| d.callback == c.pc) && c.g(31) as u32 == s.handler - 0x11c
		&& offer.is_some_and(|f| pending(&c.mem.ram, s, f))
}

pub(super) fn hand(c: &mut Cpu) -> bool {
	let Some(s) = current() else { return false };
	// This dispatch ignores the return value. A handled callback returns
	// to its caller without touching the pad, inventory, list or voices.
	owns(c, s, shop::current_offer(s).as_deref())
}

pub(super) fn answer(c: &mut Cpu, s: Site, f: &Facts, yes: bool, mut call: impl FnMut(&mut Cpu, u32, &[u32]) -> u32) {
	let Some(d) = s.bulk else { return };
	if !f.confirm || !pending(&c.mem.ram, s, f) { return; }
	if !yes {
		c.mem.wr32(s.base + 0x84, 0);
		return;
	}
	let balance = c.mem.rd32(shop::BOLTS);
	if !f.can_buy() || f.cost > balance { return; }
	// Same inventory filter and signed capacity comparison as Marcadia
	// 0x4cc20c..2e8. Preserve overfilled slots.
	let limited = c.mem.rd32(s.base + 0x5c) != 0;
	for i in 0..156 {
		if c.mem.rd8(0x142ca0+i) == 0 || limited && matches!(i, 16 | 17 | 19 | 21 | 22) { continue; }
		let row = s.items + u32::from(c.mem.rd8(0x1425c0+i)) * 240;
		if c.mem.rd16(row + 0x84) == 0 { continue; }
		let cap = u32::from(c.mem.rd16(row + 0x8a));
		let slot = 0x1427f0 + 4*i;
		if (c.mem.rd32(slot) as i32) < cap as i32 { c.mem.wr32(slot, cap); }
	}
	c.mem.wr32(shop::BOLTS, balance - f.cost);
	c.mem.wr32(s.timer, 100);
	call(c, d.rebuild, &[0]);
	let object = c.mem.rd32(s.base + 0x28);
	call(c, d.sound, &[7, 0x11, object]);
	c.mem.wr32(s.base + 0x84, 0);
	call(c, s.refresh, &[]);
}

#[cfg(test)]
mod tests;
