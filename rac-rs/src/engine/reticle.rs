//! World-space assistance for third-person aiming. The pack supplies living
//! targets. The camera and the shot origin both need a clear line of sight.
use crate::modcam_pose::{Pose, Probe, V3, dot3, len3, sub};

pub fn strength(mode: u8, keyboard: bool, pct: u8) -> Option<u8> {
	let active = match mode { 1 => true, 2 => false, _ => !keyboard };
	(active && pct != 0).then_some(pct.min(100))
}

fn clear(walls: &mut dyn Probe, from: V3, to: V3) -> bool {
	walls.seg_hard(from, to).is_none_or(|(hit, hard)| !hard || len3(sub(hit,to)) < 0.12)
}

/// Use angular error at the crosshair, then range. Bound the work on a
/// crowded screen. An occluded target cannot attract a shot.
pub fn select(view: Pose, origin: V3, pct: u8, points: impl Iterator<Item=V3>, walls: &mut dyn Probe) -> Option<V3> {
	if pct == 0 { return None; }
	let limit = (20.0f32.to_radians() * pct.min(100) as f32 * 0.01).cos();
	const COUNT: usize = 12;
	let mut nearest = [(f32::NEG_INFINITY, f32::INFINITY, [0.;3]); COUNT];
	let mut count = 0usize;
	for point in points {
		let delta = sub(point, origin);
		let range2 = dot3(delta, delta);
		if !(1.0..=900.0).contains(&range2) || dot3(delta, view.rows[0]) <= 0.0 { continue; }
		let ray = sub(point, view.eye);
		let cos = dot3(ray, view.rows[0]) / len3(ray);
		if !cos.is_finite() || cos < limit { continue; }
		let i = nearest[..count].partition_point(|&(c, r, _)| c > cos || (c == cos && r <= range2));
		if i >= COUNT { continue; }
		count = (count + 1).min(COUNT);
		nearest.copy_within(i..count-1, i+1);
		nearest[i] = (cos, range2, point);
	}
	for &(_, _, p) in &nearest[..count] {
		if clear(walls, origin, p) && clear(walls, view.eye, p) { return Some(p); }
	}
	None
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::modcam_pose::{NoWalls, rows};
	fn pose() -> Pose { Pose { eye: [-4., 0., 1.], rows: rows(0.,0.) } }
	const GUN: V3 = [0.,0.,1.];

	#[test]
	fn auto_follows_input_and_zero_disables() {
		assert_eq!(strength(0,false,100), Some(100));
		assert_eq!(strength(0,true,100), None);
		assert_eq!(strength(1,true,70), Some(70));
		assert_eq!(strength(2,false,100), None);
		assert_eq!(strength(1,false,0), None);
	}
	#[test]
	fn narrow_cone_favours_alignment_over_range() {
		let points = [[-2.,0.,1.], [32.,0.,1.], [3.,1.,1.], [15.,0.4,1.], [f32::NAN,0.,1.]];
		assert_eq!(select(pose(), GUN, 100, points.into_iter(), &mut NoWalls), Some(points[3]));
		assert_eq!(select(pose(), GUN, 30, [points[2]].into_iter(), &mut NoWalls), None);
		assert_eq!(select(pose(), GUN, 100, [points[2]].into_iter(), &mut NoWalls), Some(points[2]));
	}
	struct Wall;
	impl Probe for Wall {
		fn seg(&mut self, a: V3, b: V3) -> Option<V3> {
			((a == GUN && b[1] == 0.) || (a != GUN && b[1] < 0.)).then_some([2.,0.,1.])
		}
	}
	#[test]
	fn skips_walls_from_either_origin() {
		let p = [[10.,0.,1.], [12.,-1.,1.], [8.,1.,1.]];
		assert_eq!(select(pose(), GUN, 100, p.into_iter(), &mut Wall), Some(p[2]));
		assert!(select(pose(), GUN, 100, p[..2].iter().copied(), &mut Wall).is_none());
	}
}
