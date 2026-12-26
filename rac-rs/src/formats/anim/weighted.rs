//! The ordinary LOD vertex evaluator, shared by serial and indexed batches.
//! Preserve the three contribution steps and original quantisation order.
#[inline]
pub fn skin_vertex(p:&[f32;3],n:&[f32;3],s:&crate::mobies::Skin,mats:&[[f32;12]],unit:f32)
    -> ([f32;3],[f32;3]) {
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
