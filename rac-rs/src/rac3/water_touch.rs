//! Who touches the water: Ratchet's feet and the mobies the game drew, once a field, for the engine's wakes and rings
//! (viewer/waterfx/touch.rs and `Wakes` / `Rings`).
use rac_engine::viewer::Gpu;

/// scene_draw.rs `frame`, after ground.rs `frame` has found the hero. Nothing while Water is Original.
pub fn frame(g: &mut Gpu, field: u64, list: &[crate::scene::MobyRec], radius: impl Fn(&crate::scene::MobyRec) -> Option<f32>) {
	if rac_engine::gfx::graphics().water_q == 0 {
		return;
	}
	crate::water_fx::dives(g);
	let hero = crate::ground::hero();
	let id = crate::ground::hero_at(list.iter().map(|m| (m.addr, m.class, m.hdr, m.pos))).map(|h| h.0);
	let id = crate::ground::record(id);
	g.water_movers(field as u32, hero, &crate::ground::movers(list, id, radius));
}
