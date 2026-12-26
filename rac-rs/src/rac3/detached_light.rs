//! PAL 19. The pieces of class 0x1d61 can detach with empty lighting.
//! In q204 each has the same source record at +0xb8. In q205 the
//! source has retired, but the newer siblings still carry its light.
//! Only consult this frame's validated records. Never read a retired
//! source or carry lighting across a level change or a slot reuse.
use crate::{addrs_moby as am, scene::MobyRec};

const EMPTY: ([u8; 3], u32) = ([0; 3], 0);
const BREAKABLE: u16 = 0x1d61;

fn piece(ram: &[u8], m: &MobyRec) -> Option<(u32, u16)> {
	let mask = am::part_mask(ram, m.addr)?;
	if mask & 0x8000 == 0 || (mask & 0x7fff).count_ones() != 1
		|| am::flags(ram, m.addr) != Some(0x140) || am::class_id(ram, m.addr) != Some(BREAKABLE) {
		return None;
	}
	Some((am::piece_source(ram, m.addr)?, mask & 0x7fff))
}

pub fn inherit(ram: &[u8], records: &mut [MobyRec]) {
	// Snapshot just the lit units of this model when the first unlit
	// piece appears. A repaired unit cannot become evidence for the next.
	let mut lit = None;
	let mut updates = Vec::new();
	for (i, m) in records.iter().enumerate() {
		if m.light != EMPTY || m.additive || m.tint.is_some() { continue; }
		let Some((source, bit)) = piece(ram, m) else { continue };
		let candidates = lit.get_or_insert_with(|| records.iter().filter(|p| {
			p.light != EMPTY && !p.additive && p.tint.is_none()
				&& am::class_id(ram, p.addr) == Some(BREAKABLE)
		}).collect::<Vec<_>>());
		let original = candidates.iter().find(|p| {
			p.hdr == m.hdr && p.addr == source
				&& am::part_mask(ram, p.addr).is_some_and(|mask| mask & 0x8000 == 0 && mask & bit == 0)
		}).map(|p| p.light);
		let inherited = original.or_else(|| {
			let mut siblings = candidates.iter().filter(|p| p.hdr == m.hdr)
				.filter(|p| piece(ram, p).is_some_and(|(parent, other)| parent == source && other != bit))
				.map(|p| p.light);
			let light = siblings.next()?;
			siblings.all(|l| l == light).then_some(light)
		});
		if let Some(light) = inherited { updates.push((i, light)); }
	}
	for (i, light) in updates { records[i].light = light; }
}

