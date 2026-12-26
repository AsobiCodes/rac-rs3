//! A live screen-space icon supplied by the game. Keep the four corners so
//! rotated strips preserve their artwork even on non-square display pixels.
//! The GPU samples the original texture directly at display resolution.

use super::{Quad, Texture};
use crate::viewer::Gpu;
use std::sync::Arc;

#[derive(Clone)]
pub struct Icon {
	pub texture: Arc<Texture>,
	/// Relative to the active picture, in UV order TL, TR, BR, BL.
	pub corners: [[f32; 2]; 4],
	pub uv: [f32; 4],
	pub colour: [f32; 4],
}

impl Icon {
	/// The sharp HUD shader reconstructs hard edges but deliberately leaves
	/// shaded texels smooth. Recover contrast on the soft shoulders of a
	/// magnified alpha mask once, before upload. A bounded four-neighbour
	/// unsharp mask keeps flat fills, holes, peaks and the UV gutter intact.
	pub fn mask_for_upload(&self) -> Option<Texture> {
		let Texture { w, h, rgba } = self.texture.as_ref();
		let (w, h) = (*w, *h);
		if !(3..=256).contains(&w) || !(3..=256).contains(&h) || rgba.len() != w * h {
			return None;
		}
		let mut out = rgba.clone();
		let a = |i: usize| i32::from(rgba[i][3]);
		for y in 1..h - 1 {
			for x in 1..w - 1 {
				let i = y * w + x;
				let c = a(i);
				let neighbours = [a(i - 1), a(i + 1), a(i - w), a(i + w)];
				let lo = neighbours.into_iter().fold(c, i32::min);
				let hi = neighbours.into_iter().fold(c, i32::max);
				if c == lo || c == hi { continue; }
				let edge = 4 * c - neighbours.into_iter().sum::<i32>();
				out[i][3] = (c + (edge * 3 + edge.signum() * 8) / 16).clamp(lo, hi) as u8;
			}
		}
		Some(Texture { w, h, rgba: out })
	}

	fn quad(&self, tex: usize, rect: [f32; 4]) -> Quad {
		let [x, y, w, h] = rect;
		let corners = self.corners.map(|[u, v]| [x + w * u, y + h * v]);
		Quad { tex, rect, uv: self.uv, colour: self.colour, angle: 0.0, corners: Some(corners) }
	}
}

/// One reusable GPU slot. Animation can change tint, orientation or size
/// every field without re-uploading the texture or growing the slot list.
#[derive(Default)]
pub struct Slot(Option<(Arc<Texture>, usize, u32)>);

impl Slot {
	pub fn draw(&mut self, g: &mut Gpu, icon: &Icon, rect: [f32; 4]) {
		// A new set of HUD art (a mod's images, published again once a weapon is bought) cuts the slot list: our number then names one of ITS
		// pictures. So a slot of an older set is not ours any more, neither to draw nor to write into.
		let era = g.hud_era();
		let tex = match self.0.as_ref().filter(|s| s.2 == era) {
			Some((art, tex, _)) if Arc::ptr_eq(art, &icon.texture) => *tex,
			old => {
				let mask = icon.mask_for_upload();
				let tex = g.hud_texture(old.map(|s| s.1), mask.as_ref().unwrap_or(&icon.texture));
				crate::viewer::hudsharp::icon(tex);
				self.0 = Some((icon.texture.clone(), tex, era));
				tex
			}
		};
		g.hud.push(icon.quad(tex, rect));
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	#[test]
	fn mask_keeps_clear_gutter_fills_and_tint_but_steepens_soft_edges() {
		let row = [0, 0, 20, 108, 128, 128, 128, 108, 20, 0, 0];
		let icon = Icon {
			texture: Arc::new(Texture { w: row.len(), h: 3, rgba: row.into_iter().cycle().take(row.len() * 3).map(|a| [4, 150, 6, a]).collect() }),
			corners: [[0.; 2]; 4], uv: [0.; 4], colour: [1.; 4],
		};
		let tex = icon.mask_for_upload().unwrap();
		let line = &tex.rgba[row.len()..row.len() * 2];
		assert!(line.iter().all(|p| p[..3] == [4, 150, 6] && p[3] <= 128));
		assert!(line[2][3] < 20 && line[3][3] > 108);
		assert_eq!(line[1][3], 0);
		assert_eq!(line[5][3], 128);
		assert!(line.iter().eq(line.iter().rev()));
		assert_eq!(tex.rgba[..row.len()], icon.texture.rgba[..row.len()]);
	}

	#[test]
	fn rotated_corners_use_the_picture_rectangle() {
		let icon = Icon {
			texture: Arc::new(Texture { w: 1, h: 1, rgba: vec![[255; 4]] }),
			corners: [[0.75, 0.75], [0.75, 0.25], [0.25, 0.25], [0.25, 0.75]],
			uv: [0., 0., 1., 1.],
			colour: [0.1, 1., 0.2, 0.5],
		};
		let q = icon.quad(5, [160., 32., 1280., 720.]);
		assert_eq!(q.corners.unwrap(), [[1120., 572.], [1120., 212.], [480., 212.], [480., 572.]]);
		assert_eq!(q.colour, icon.colour);
		assert_eq!(q.tex, 5);
	}
}
