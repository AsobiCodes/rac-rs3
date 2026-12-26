//! [b73 Z3] R3-LIQUID-SHADER: liquids R&C3 draws as MOBIES, per level (class id = record u16 +0xaa, kind). The engine draws them as
//! always and also gives their shown faces the Enhanced water pass's look of that kind (`Gpu::set_moby_liquids`,
//! engine viewer/gpu/moby_liquid.rs): kind None = water, Some(l) = lava / mud / sludge (plasma / molten take `Liquid::Lava`, as
//! water_looks.rs `liquid`). Only classes proven by RAM + a picture go here; the census
//! lists the rest with why they are not.
//! - level 27, class 0x19d5 (class block 0x133ed00): the flat translucent teal-green ring round the walkway (8 placements, the big
//!   pair at room centre (170, 640) z 59.872 / 60.0, r 15.6..27.8 m), base texture alpha ~90 normal blend, GEQUAL, no Z write,
//!   plus an env-map pass [C b73 Z1 GSPIX + class RAM, L2 RAC3_MOBYHIDE=19d5]: sludge.

use rac_engine::looks::Liquid;

/// (level, [(class id, kind)]).
pub const MOBY_LIQUIDS: [(usize, &[(u32, Option<Liquid>)]); 1] = [(27, &[(0x19d5, Some(Liquid::Sludge))])];

/// The liquid moby classes of `level` with their kind (empty = none).
pub fn of(level: usize) -> &'static [(u32, Option<Liquid>)] {
	MOBY_LIQUIDS.iter().find(|t| t.0 == level).map_or(&[], |t| t.1)
}

/// Match a retail number to the address used by the current draw. The same
/// overlay can be relocated on the next visit, so never retain a fixed address.
/// Keep separate, posed object parts out of a base surface selection.
pub(super) fn map_draws(g: &rac_engine::viewer::Gpu, records: &[crate::scene::MobyRec]) {
	let ids = of(g.level);
	if ids.is_empty() {
		g.set_moby_liquids(&[]);
		return;
	}
	let mut classes = Vec::with_capacity(ids.len());
	for rec in records.iter().filter(|r| r.class == r.hdr && r.addr != 0) {
		let Some(&(_, kind)) = ids.iter().find(|row| row.0 == u32::from(rec.retail_id)) else { continue };
		if !classes.iter().any(|&(key, _)| key == rec.class) {
			classes.push((rec.class, kind));
		}
	}
	g.set_moby_liquids(&classes);
}

#[cfg(test)]
mod tests {
	#[test]
	fn level_27_sludge_ring_only() {
		assert_eq!(super::of(27), &[(0x19d5, Some(super::Liquid::Sludge))]);
		assert!(super::of(28).is_empty() && super::of(usize::MAX).is_empty());
	}
}
