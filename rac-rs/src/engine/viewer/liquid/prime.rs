//! Walk referenced corners directly, including duplicates in original order.
//! Loose vertices do not contribute. Preserve min/max tie and NaN behaviour.
use super::frame;

pub(super) fn limits(points: &[[f32; 3]], faces: &[(u32, [u32; 3])]) -> ([f32; 3], [f32; 3]) {
	let mut lo = [f32::MAX; 3];
	let mut hi = [f32::MIN; 3];
	for &(_, face) in faces {
		for i in face {
			let Some(&point) = points.get(i as usize) else { continue };
			let p = frame(point);
			for k in 0..3 {
				lo[k] = lo[k].min(p[k]);
				hi[k] = hi[k].max(p[k]);
			}
		}
	}
	(lo, hi)
}

#[cfg(feature = "scene-winner")]
pub(super) mod selection;
