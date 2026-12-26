//! The liquid windows of the two weapons in the big change (`viewer/liquid.rs`): which faces are one, and how much of the liquid's light
//! falls on the frame beside it. The shader reads both from numbers of the corner that such a face does not need.
use super::cut::Tri;
use super::gpu::Weapon;
use crate::viewer::liquid::Fill;
use rac_formats::level::Texture;
use rac_formats::mobies::KEY_MASK;
use std::collections::HashMap;

/// The light on the frame falls to a third within this share of the window's long side.
const REACH: f32 = 0.15;
const SPOTS: usize = 160;

pub struct Wet {
	fill: Fill,
	/// The pages, small enough to ask: texture key to page.
	pages: HashMap<u32, Texture>,
	/// Places all over the window.
	spots: Vec<[f32; 3]>,
}

impl Wet {
	pub fn of(w: &Weapon) -> Option<Self> {
		let m = &w.mesh;
		let fill = Fill::find((w.class, 0), &m.positions, &m.uvs, &m.faces, &w.textures)?;
		let pages: HashMap<u32, Texture> = w.textures.iter().map(|(&k, t)| (k, Texture { w: t.w, h: t.h, rgba: t.rgba.clone() })).collect();
		let mut spots: Vec<[f32; 3]> = m.faces.iter().filter_map(|&(key, t)| {
			let p = t.map(|i| crate::viewer::liquid::frame(m.positions.get(i as usize).copied().unwrap_or_default()));
			let uv = t.map(|i| m.uvs.get(i as usize).copied().unwrap_or_default());
			fill.takes(pages.get(&(key & KEY_MASK))?, uv, p).then(|| fill.place(std::array::from_fn(|k| (p[0][k] + p[1][k] + p[2][k]) / 3.)))
		}).collect();
		let step = spots.len().div_ceil(SPOTS).max(1);
		spots = spots.into_iter().step_by(step).collect();
		Some(Self { fill, pages, spots })
	}

	pub fn takes(&self, t: &Tri, key: u32) -> bool {
		self.pages.get(&(key & KEY_MASK)).is_some_and(|p| self.fill.takes(p, t.c.map(|c| c.uv), t.c.map(|c| c.p)))
	}

	/// Fourth number of the normal = (look + light on this corner) / 64; on the glass `bend` = the place in the liquid.
	pub fn mark(&self, n: &mut i16, bend: &mut [i16; 4], p: [f32; 3], glass: bool) {
		let q = self.fill.place(p);
		let s = |v: f32| (v.clamp(-1., 1.) * 32767.) as i16;
		let light = if glass {
			*bend = [s(q[0]), s(q[1]), s(q[2]), 0];
			0.1
		} else if q.iter().any(|v| !(-0.4..=1.4).contains(v)) {
			0.
		} else {
			let d = self.spots.iter().map(|a| (0..3).map(|k| (a[k] - q[k]).powi(2)).sum::<f32>()).fold(f32::MAX, f32::min).sqrt();
			0.9 * (-d / REACH).exp()
		};
		*n = s((self.fill.look as f32 + 0.02 + light) / 64.);
	}
}
