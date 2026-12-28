//! The ordinary LOD vertex evaluator, shared by serial and indexed batches.
//! Preserve the three contribution steps and original quantisation order.
use crate::mobies::Skin;

impl Skin {
	/// Shell corners use only the position from `skin_vertex`.
	#[inline]
	pub fn skin_position(&self, p: &[f32; 3], mats: &[[f32; 12]], unit: f32) -> [f32; 3] {
		let mut pa = [0.0f32; 3];
		for k in 0..3 {
			let w = self.weights[k];
			if w == 0.0 {
				continue;
			}
			let Some(m) = mats.get(self.joints[k] as usize) else { continue };
			for r in 0..3 {
				pa[r] += w * (m[r * 4] * p[0] + m[r * 4 + 1] * p[1] + m[r * 4 + 2] * p[2] + m[r * 4 + 3]);
			}
		}
		super::vu0_quantise(pa, unit)
	}
}

#[inline]
pub fn skin_vertex(p: &[f32; 3], n: &[f32; 3], s: &Skin, mats: &[[f32; 12]], unit: f32) -> ([f32; 3], [f32; 3]) {
	let (mut pa, mut na) = ([0.0f32; 3], [0.0f32; 3]);
	for k in 0..3 {
		if s.weights[k] == 0.0 {
			continue;
		}
		let w = s.weights[k];
		let Some(m) = mats.get(s.joints[k] as usize) else { continue };
		for r in 0..3 {
			pa[r] += w * (m[r * 4] * p[0] + m[r * 4 + 1] * p[1] + m[r * 4 + 2] * p[2] + m[r * 4 + 3]);
			na[r] += w * (m[r * 4] * n[0] + m[r * 4 + 1] * n[1] + m[r * 4 + 2] * n[2]);
		}
	}
	let len = (na[0] * na[0] + na[1] * na[1] + na[2] * na[2]).sqrt();
	(super::vu0_quantise(pa, unit), if len > 0.0 { na.map(|x| x / len) } else { *n })
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn shell_accumulates_in_slot_order_before_truncating() {
		let mut mats = [[0.; 12]; 3];
		mats[2][3] = 67_108_864.;
		mats[0][3] = -67_108_864.;
		mats[1][3] = 1.;
		mats[2][7] = 1.5;
		mats[0][7] = 1.5;
		let s = Skin { joints: [2, 0, 1], weights: [0.25, 0.25, 0.5] };
		assert_eq!(s.skin_position(&[0.; 3], &mats, 0.5), [0.5, 0.5, 0.]);
	}

	#[test]
	fn shell_positions_match_full_vertices_bit_for_bit() {
		let mats = [
			[1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0.],
			[0., -1., 0.25, 4.5, 1., 0., 0., -2., 0., 0.5, 1., 0.125],
			[0.1, 0.2, 0.3, -0.75, -1., 0., 0., 3., 0., 1., 0., -2.25],
		];
		for s in [
			Skin::single(0),
			Skin { joints: [0, 1, 2], weights: [0.25, 0.5, 0.25] },
			Skin { joints: [2, 255, 0], weights: [0.125, 0.25, 0.5] },
			Skin { joints: [1, 0, 2], weights: [-0., 0., 0.75] },
			Skin { joints: [0; 3], weights: [0.; 3] },
		] {
			for p in [[-0., 1.5, -2.25], [0.99999994, -1.0000001, 32768.], [-20000.2, 2.85, -8.95]] {
				for unit in [0.5, 1. / 1024., 0.003] {
					let want = skin_vertex(&p, &[0., 1., 0.], &s, &mats, unit).0;
					assert_eq!(s.skin_position(&p, &mats, unit).map(f32::to_bits), want.map(f32::to_bits));
				}
			}
		}
	}
}
