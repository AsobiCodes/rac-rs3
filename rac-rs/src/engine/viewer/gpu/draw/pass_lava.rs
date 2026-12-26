//! Collect the pack's explicit liquid patches. The post effect also works
//! with Waves off, so use the frame geometry independently of WaterDraw.
use super::*;
use crate::looks::Liquid;

impl Gpu {
	pub(super) fn hot_patches(&self, eye: [f32;3]) -> (Vec<[f32;6]>, bool) {
		let Some(surface) = crate::looks::get().quad_surface else { return Default::default() };
		if self.scene.as_ref().is_none_or(|s| s.warp_shown) { return Default::default(); }
		let cover = water_cover::Cover::of(self.level, &self.water_quads, eye);
		let (mut lava,mut sludge) = (Vec::new(),Vec::new());
		for q in &self.water_quads {
			let out = match surface(self.level, q) {
				Some(Liquid::Lava) => &mut lava,
				Some(Liquid::Sludge) => &mut sludge,
				_ => continue,
			};
			if !self.fx_tex.contains_key(&crate::prims::plain_tex(q.tex)) ||
				cover.as_ref().is_some_and(|c| c.hides(q)) { continue; }
			let low = q.pos.iter().map(|p|p[2]).fold(f32::INFINITY,f32::min);
			if q.pos.iter().all(|p| p[2]-low <= 0.35) { out.extend_from_slice(&q.pos); }
		}
		let toxic = lava.is_empty() && !sludge.is_empty();
		(super::waterfx::place_boxes(if toxic { &sludge } else { &lava }, 2.0),toxic)
	}
}
