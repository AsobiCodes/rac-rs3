//! [PC] speed: no mirrors and no water bed (the level drawn up to four times more) in a picture whose water needs none of them. The game
//! lists its water in view or not; a level's pools behind the camera cost as much as a lake in front of it.
//! Exact: only `fs_water` reads the mirrors and the bed, and only on a pixel the "water positions" pass wrote. A draw writes none when its
//! box, or every quad of it (`WaterDraw::behind_eye`), lies outside one clip half-space under the very matrix of that pass. A surface the
//! eye is under is either left as the game drew it or drawn by `under_side`, which reads the scene and its depth only.
//! Kept as they are: the geometric sea (its shore map is made from the bed and kept over pictures; its grid moves pixels off the draws),
//! waterfalls, draws without a box. Where only sludge, lava or still pools are left in view the mirrors go and the bed's depth is the scene's own
//! (`live_depth`, pass_post.rs), as in every picture whose list holds no other water. The pick of the mirrors goes on, so nothing changes when the water comes into view.
//! `RAC_TUNE bed_unseen=0` = as before.
use super::{geo_look, WaterDraw, WaterFrame, WaterFx, LAVA_SLOT, MUD_SLOT, SLUDGE_SLOT, STILL_DEEP_SLOT, STILL_SLOT};

/// The box (min x, y, z, max x, y, z) lies outside one clip half-space of `vp` (column-major, as the shader's `project`).
fn outside(vp: &[[f32; 4]; 4], b: [f32; 6]) -> bool {
	let mut common = 31u8;
	for i in 0..8 {
		let p: [f32; 3] = std::array::from_fn(|k| b[k + if i >> k & 1 == 1 { 3 } else { 0 }]);
		let row = |r: usize| {
			let t = [vp[0][r] * p[0], vp[1][r] * p[1], vp[2][r] * p[2], vp[3][r]];
			(t.iter().sum::<f32>(), t.iter().map(|v| v.abs()).sum::<f32>())
		};
		let ((x, sx), (y, sy), (w, sw)) = (row(0), row(1), row(3));
		let eps = 0.01 + (sx + sy + sw) * 1e-5;
		if !(x.is_finite() && y.is_finite() && w.is_finite() && eps.is_finite()) {
			return false;
		}
		common &= [w, w + x, w - x, w + y, w - y].iter().enumerate().fold(0, |m, (k, d)| m | ((*d < -eps) as u8) << k);
	}
	common != 0
}

/// No pixel of this water reads the mirrors or the bed: out of the picture (`gone` = already proven by its quads), or over the eye.
fn needless(vp: &[[f32; 4]; 4], eye: [f32; 3], bounds: Option<[f32; 6]>, gone: bool) -> bool {
	gone || bounds.is_some_and(|b| b[2] > eye[2] + 0.1 || outside(vp, b))
}

/// What this picture's water reads.
pub(in crate::viewer) struct Wants {
	/// The mirrors.
	pub(in crate::viewer) mirrors: bool,
	/// Mirrors or bed.
	pub(in crate::viewer) any: bool,
}

/// These looks end in `fs_water` before it comes to the mirrors.
fn dull(flow: u32) -> bool {
	matches!(flow, LAVA_SLOT | MUD_SLOT | SLUDGE_SLOT | STILL_SLOT | STILL_DEEP_SLOT)
}

impl WaterFx {
	/// This draw needs neither the mirrors nor the bed (never a sea that the waves may take: `positions`, `geo_look`).
	pub(in crate::viewer) fn idle(&self, f: &WaterFrame, d: &WaterDraw) -> bool {
		on() && !(d.sea() && f.waves && geo_look(f.level).is_some()) && needless(&f.vp, f.eye, d.bounds, d.behind_eye)
	}

	pub(in crate::viewer) fn wants(&self, f: &WaterFrame, draws: &[WaterDraw]) -> Wants {
		let all = !on() || self.has_falls();
		Wants { mirrors: all || draws.iter().any(|d| !dull(d.flow) && !self.idle(f, d)), any: all || draws.iter().any(|d| !self.idle(f, d)) }
	}
}

fn on() -> bool {
	crate::devtune::f32("bed_unseen", 1.0) > 0.5
}

#[cfg(test)]
mod tests {
	use super::{needless, outside};

	/// The eye at the origin looking along +y: clip x = x, y = z, w = y.
	const VP: [[f32; 4]; 4] = [[1.0, 0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]];

	#[test]
	fn a_box_is_out_only_when_one_side_holds_it_all() {
		assert!(!outside(&VP, [-2.0, 5.0, -2.0, 2.0, 9.0, -2.0]), "in front");
		assert!(outside(&VP, [-2.0, -9.0, -2.0, 2.0, -5.0, -2.0]), "behind");
		assert!(outside(&VP, [20.0, 5.0, -2.0, 30.0, 9.0, -2.0]), "right");
		assert!(outside(&VP, [-2.0, 5.0, -30.0, 2.0, 9.0, -20.0]), "below");
		assert!(!outside(&VP, [-2.0, -9.0, -2.0, 2.0, 9.0, -2.0]), "through the eye's plane");
		assert!(!outside(&VP, [-50.0, 5.0, -2.0, 50.0, 9.0, -2.0]), "corners left and right, the middle in the picture");
		assert!(!outside(&VP, [f32::NAN, 5.0, -2.0, 2.0, 9.0, -2.0]));
	}

	#[test]
	fn water_over_the_eye_or_out_of_view_needs_no_bed() {
		let front = [-2.0, 5.0, -2.0, 2.0, 9.0, -2.0];
		assert!(!needless(&VP, [0.0; 3], Some(front), false));
		assert!(needless(&VP, [0.0; 3], Some(front), true), "its quads are proven out");
		assert!(needless(&VP, [0.0, 0.0, -3.0], Some(front), false), "seen from below");
		assert!(!needless(&VP, [0.0, 0.0, -2.05], Some(front), false), "at the surface");
		assert!(!needless(&VP, [0.0; 3], None, false), "no box, no proof");
	}
}
