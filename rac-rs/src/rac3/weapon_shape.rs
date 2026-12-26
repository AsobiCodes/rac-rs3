//! [PC] A weapon keeps its first shape until the level of its big transformation.
//! [C, PAL, held weapon updates] The body changes at V5 (class word +0x10 of the item record). Before that most weapons grow PARTS of
//! the same body: their update writes the part mask of the held record (+0x7c) from the level every field. Shock Blaster 0x35fb90:
//! V2 = 2, V3 and above = 3, part 1 = the two side barrels, part 0 comes at V3. Here those parts are left out of our picture only: the record,
//! the shot, its muzzle point and every number stay the game's.
//! The same update hangs a soft light on each of its lamps, a particle of kind 59 for one field ([C] map 3 0x4d1978: held record at +0x20, place
//! on the weapon at +0x30): rear end always; both barrel tips and the top at the levels that have these parts. A light whose part is left out
//! goes with it (`note`, `filter`); without that it stands loose in the air over his head. The rear end keeps its light at every level.
use crate::fx_motion::Billboard;
use crate::scene::MobyRec;
use rac_engine::viewer::gpu::layer_fx::WorldTri;

/// (item family, class of its first body, level that brings the new shape).
const FIRST_SHAPE: [(u8, u16, u8); 1] = [(0x27, 0x1863, 5)];
/// The buffer the game puts the class of the weapon in his hand into (weapon_stamp.rs): the same weapon anywhere else keeps its parts.
const IN_HAND: u32 = 0x19_1ed0;

/// Places on the weapon of the lights that belong to its later parts: (class of the first body, places).
const PART_LIGHTS: [(u16, [[f32; 3]; 3]); 1] = [(0x1863, [[0.27, -1.1, 0.2], [0.27, -1.1, -0.15], [0.5, -0.4, 0.0]])];
const LIGHT: u8 = 0x59;

/// A live pool slot (64 bytes): the place of a light whose part our picture leaves out.
pub(crate) fn note(ram: &[u8], out: &mut Vec<[f32; 3]>, s: &[u8]) {
	if s[0] != LIGHT || rac_engine::devtune::f32("shape_v5", 1.) < 0.5 || rac_engine::devtune::f32("part_lights", 1.) < 0.5 {
		return;
	}
	let f = |at: usize| -> [f32; 3] { std::array::from_fn(|k| f32::from_le_bytes(s[at + 4 * k..at + 4 * k + 4].try_into().unwrap())) };
	let Some(held) = crate::addrs::u32_at(s, 0x20).filter(|m| *m < 0x200_0000).and_then(|m| crate::addrs_moby::class_id(ram, m)) else { return };
	let on = f(0x30);
	let part = PART_LIGHTS.iter().any(|(c, l)| *c == held && l.iter().any(|p| (0..3).all(|k| (p[k] - on[k]).abs() < 0.01)));
	if part && FIRST_SHAPE.iter().any(|(base, c, level)| *c == held && crate::arsenal::current(ram, (*base).into()).is_some_and(|(_, v)| v < *level)) {
		out.push(f(16));
	}
}

/// Takes the pictures of these lights out of a field's layers (three parallel lists).
pub(crate) fn filter<S>(loose: &[[f32; 3]], w: &mut Vec<WorldTri>, boards: &mut Vec<Option<Billboard>>, sources: &mut Vec<S>) {
	if loose.is_empty() || boards.len() != w.len() || sources.len() != w.len() {
		return;
	}
	// The lights of one weapon stand 0.3 m and more apart.
	let keep: Vec<bool> = w.iter().zip(boards.iter()).map(|(t, b)| !(t.additive && b.as_ref().is_some_and(|b| loose.iter().any(|p| (0..3).all(|k| (p[k] - b.centre[k]).abs() < 0.06))))).collect();
	let (mut a, mut b, mut c) = (keep.iter(), keep.iter(), keep.iter());
	w.retain(|_| a.next() == Some(&true));
	boards.retain(|_| b.next() == Some(&true));
	sources.retain(|_| c.next() == Some(&true));
}

/// Takes the parts out of the list. Returns their units: their packets count as drawn, or the overlay would paint them.
pub(crate) fn hold(ram: &[u8], list: &mut Vec<MobyRec>) -> Vec<u32> {
	let mut left = Vec::new();
	if rac_engine::devtune::f32("shape_v5", 1.) < 0.5 {
		return left;
	}
	for (base, class, level) in FIRST_SHAPE {
		if !crate::arsenal::current(ram, base.into()).is_some_and(|(_, v)| v < level) {
			continue;
		}
		list.retain(|m| {
			let part = m.retail_id == class && m.hdr == IN_HAND && crate::moby_parts::split(m.class).1.is_some();
			if part && !left.contains(&m.class) {
				left.push(m.class);
			}
			!part
		});
	}
	left
}
