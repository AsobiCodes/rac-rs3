//! [R3W13] Water layers that read the frame alpha of the mask pass before them, drawn exactly (`rac_engine::prims::GAIN`).
//!
//! [C, RAC_GSPIX + RAC2_WATERLOG on levels 7 and 21] R&C3's lava (level 7) and plasma (level 21) are water patches
//! (VU1 program 10) of a flat base pass (ALPHA 0x44, a white texel, the colour is the vertex colour x 2) and one or two rounds of
//! a mask pass (ALPHA 0x6a: the colour stays, the frame alpha becomes Ad = texel alpha x vertex alpha >> 7; TEST 0x513f1) and a
//! gain pass (ALPHA 0x51: (Cd - Cs) Ad >> 7 + Cd, vertex alpha 0). Level 7, pixel (64, 441): base 0x00347f, mask alpha 0x33,
//! gain -> 0x0045a9, mask alpha 0x7d, gain -> 0x0080ff: the bright moving pattern of the lava is the gain alone. Mask and gain use
//! the same texture (level 7 TEX0 0x80062ba5dd30b161, level 21 0x8005fec5dd30affa) with their own coordinates. Level 28's sludge
//! and some level 21 patches have ALPHA 0x58 (Cs Ad + Cd) in the place of the gain.
//! The native picture has no frame alpha: mask and layer go to the engine as one pair per triangle, and its water pass samples
//! the texture at both coordinates (viewer/water_gain.wgsl). A layer whose mask is another texture or another mesh keeps the old
//! way (water.rs `quad`: `AddDst` with the mean texel alpha; a `Gain` layer then draws nothing).

use crate::water::{blend, triangles, Blend};
use rac_engine::gsfull::water::{WVert, WaterBatch};
use rac_engine::prims::{WorldQuad, GAIN, GAIN_ADD, GAIN_SRC};

/// The quads of the layer batch `b` (number `i` of its field) under its mask: per triangle the mask's quad and the layer's.
/// None: `b` reads no frame alpha, or `mask` is not its mask (another texture, another mesh).
pub(crate) fn pairs(mask: Option<&WaterBatch>, b: &WaterBatch, key: usize, i: usize) -> Option<Vec<WorldQuad>> {
	let kind = match blend(b.alpha) {
		Blend::Gain => GAIN,
		Blend::AddDst => GAIN_ADD,
		_ => return None,
	};
	let m = mask.filter(|m| m.tex0 == b.tex0 && m.take == b.take && m.prim & 7 == b.prim & 7 && m.verts.len() == b.verts.len())?;
	if !m.verts.iter().zip(&b.verts).all(|(x, y)| x.xyz == y.xyz) {
		return None;
	}
	// Rounds of one patch lie on each other: `additive` keeps two batches in a row out of one draw.
	let odd = i & 1 != 0;
	let quad = |t: [&WVert; 3], tex: usize, colour: fn(&WVert) -> [f32; 4]| {
		let c = [t[0], t[1], t[2], t[2]];
		WorldQuad { pos: c.map(|w| w.xyz), uv: c.map(uv), colour: c.map(colour), tex, additive: odd }
	};
	Some(triangles(m).zip(triangles(b)).flat_map(|(tm, tb)| [quad(tm, key | kind, |w| [0.0, 0.0, 0.0, w.rgba[3] as f32 / 128.0]), quad(tb, key | GAIN_SRC, |w| [w.rgba[0] as f32 / 128.0, w.rgba[1] as f32 / 128.0, w.rgba[2] as f32 / 128.0, 0.0])]).collect())
}

fn uv(w: &WVert) -> [f32; 2] {
	let q = if w.st[2] != 0.0 { w.st[2] } else { 1.0 };
	[w.st[0] / q, w.st[1] / q]
}

#[cfg(test)]
mod tests {
	use super::*;

	fn batch(alpha: u64, tex0: u64, s: f32, rgba: [u8; 4]) -> WaterBatch {
		let verts = (0..4).map(|i| WVert { xyz: [i as f32, 0.0, 1.0], st: [i as f32 + s, 2.0, 2.0], rgba, ..Default::default() }).collect();
		WaterBatch { prim: 4, alpha, tex0, verts, ..Default::default() }
	}

	#[test]
	fn a_gain_layer_goes_out_as_mask_and_layer_quads() {
		let mask = batch(0x6a, 9, 0.0, [95, 32, 16, 237]);
		let gain = batch(0x51, 9, 1.0, [64, 32, 16, 0]);
		let q = pairs(Some(&mask), &gain, 0x1_0003, 2).unwrap();
		assert_eq!(q.len(), 4, "two triangles of the strip, a pair each");
		assert_eq!((q[0].tex, q[1].tex), (0x1_0003 | GAIN, 0x1_0003 | GAIN_SRC));
		assert_eq!((q[0].colour[0], q[1].colour[0]), ([0.0, 0.0, 0.0, 237.0 / 128.0], [0.5, 0.25, 0.125, 0.0]));
		assert_eq!((q[0].uv[1], q[1].uv[1]), ([0.5, 1.0], [1.0, 1.0]));
		assert_eq!(q[0].pos, q[1].pos);
		assert!(!q[0].additive && pairs(Some(&mask), &gain, 0x1_0003, 3).unwrap()[0].additive);
		let add = batch(0x58, 9, 1.0, [128, 128, 128, 0]);
		assert_eq!(pairs(Some(&mask), &add, 7, 0).unwrap()[0].tex, 7 | GAIN_ADD);
	}

	#[test]
	fn only_a_layer_under_its_own_mask() {
		let mask = batch(0x6a, 9, 0.0, [0, 0, 0, 255]);
		assert!(pairs(Some(&mask), &batch(0x44, 9, 0.0, [0; 4]), 7, 0).is_none(), "an over pass reads no frame alpha");
		assert!(pairs(None, &batch(0x51, 9, 0.0, [0; 4]), 7, 0).is_none());
		assert!(pairs(Some(&mask), &batch(0x51, 8, 0.0, [0; 4]), 7, 0).is_none(), "another texture");
		let mut moved = batch(0x51, 9, 0.0, [0; 4]);
		moved.verts[2].xyz[1] = 3.0;
		assert!(pairs(Some(&mask), &moved, 7, 0).is_none(), "another mesh");
	}
}
