//! Local orbit frame, with an up axis supplied by the game.
use crate::modcam_pose::{V3, Rows, add3, cross3, dot3, len3, rows, scale3, sub, unit3};
use crate::fmath::Fm;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
	pub a: V3,
	pub b: V3,
	pub u: V3,
}

pub const FLAT: Frame = Frame { a: [1.0, 0.0, 0.0], b: [0.0, 1.0, 0.0], u: [0.0, 0.0, 1.0] };

impl Frame {
	pub fn flat(&self) -> bool {
		*self == FLAT
	}

	/// The frame for hero up `u`, carrying the reference axis `a` of the last field (parallel transport: `a` projected onto the new
	/// tangent plane, so the camera turns by the least angle as the wall curves). Returns the frame and the yaw to add (the turn of the
	/// carried axis against world x when `u` came back to world z, folded into the yaw so the heading stays).
	pub fn carry(a: V3, u: V3) -> (Frame, f32) {
		Self::carry_with(a, u, unit3)
	}

	/// Preserve the game's normalization rule. Dividing each component by
	/// the length and multiplying by its reciprocal can round differently.
	pub fn carry_with(a: V3, u: V3, normalize: impl FnOnce(V3) -> V3) -> (Frame, f32) {
		if u == [0.0, 0.0, 1.0] {
			return (FLAT, if a == FLAT.a { 0.0 } else { a[1].fatan2(a[0]) });
		}
		let mut p = sub(a, scale3(u, dot3(a, u)));
		if len3(p) < 1e-3 {
			// a was along u: any axis across it (world x, else world y).
			let t = if u[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
			p = sub(t, scale3(u, dot3(t, u)));
		}
		let a = normalize(p);
		(Frame { a, b: cross3(u, a), u }, 0.0)
	}

	/// Camera rows for yaw / pitch in this frame (`rows` on flat ground): row 0 forward, row 1 left, row 2 up.
	pub fn rows(&self, yaw: f32, pitch: f32) -> Rows {
		if self.flat() {
			return rows(yaw, pitch);
		}
		crate::modcam_pose::math::orbit_rows(self.a, self.b, self.u, yaw, pitch)
	}

	/// The eye for a pivot, yaw / pitch and boom length.
	pub fn eye(&self, pivot: V3, yaw: f32, pitch: f32, len: f32) -> V3 {
		crate::modcam_pose::math::eye_from_forward(pivot, self.rows(yaw, pitch)[0], len)
	}

	/// `p` moved `k` along hero up.
	pub fn lift(&self, p: V3, k: f32) -> V3 {
		if self.flat() {
			[p[0], p[1], p[2] + k]
		} else {
			add3(p, scale3(self.u, k))
		}
	}

	/// The part of `v` along hero up (`v[2]` on flat ground).
	pub fn along(&self, v: V3) -> f32 {
		if self.flat() { v[2] } else { dot3(v, self.u) }
	}

	/// `v` without its part along hero up.
	pub fn across(&self, v: V3) -> V3 {
		if self.flat() { [v[0], v[1], 0.0] } else { sub(v, scale3(self.u, dot3(v, self.u))) }
	}

	/// `(x, y)` of `v` in the frame's tangent plane (world x, y on flat ground).
	pub fn xy(&self, v: V3) -> (f32, f32) {
		if self.flat() { (v[0], v[1]) } else { (dot3(v, self.a), dot3(v, self.b)) }
	}
}

pub use crate::modcam_pose::math::clean_up;

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn flat_is_the_world_frame() {
		let (fr, turn) = Frame::carry(FLAT.a, [0.0, 0.0, 1.0]);
		assert!(fr.flat() && turn == 0.0);
		for (y, p) in [(0.3f32, 0.2f32), (-2.0, 1.0)] {
			assert_eq!(fr.rows(y, p), rows(y, p));
		}
		assert_eq!(fr.lift([1.0, 2.0, 3.0], 0.9), [1.0, 2.0, 3.9]);
	}

	#[test]
	fn a_wall_frame_is_orthonormal_with_the_wall_normal_as_up() {
		// Level 26 state 0120: smoothed up (-0.62, 0.78, 0.05).
		let u = clean_up([-0.62, 0.78, 0.05]);
		let (fr, _) = Frame::carry(FLAT.a, u);
		assert!(!fr.flat());
		let r = fr.rows(0.4, 0.3);
		for i in 0..3 {
			assert!((len3(r[i]) - 1.0).abs() < 1e-5);
		}
		assert!(dot3(r[0], r[1]).abs() < 1e-5 && dot3(r[0], r[2]).abs() < 1e-5);
		// Pitch 0: forward lies in the wall plane; the up row is hero up.
		let r0 = fr.rows(0.4, 0.0);
		assert!(dot3(r0[0], u).abs() < 1e-5 && len3(sub(r0[2], u)) < 1e-5);
		// The eye is behind the pivot along forward.
		let e = fr.eye([1.0, 1.0, 1.0], 0.4, 0.3, 5.0);
		assert!(len3(sub(add3(e, scale3(r[0], 5.0)), [1.0, 1.0, 1.0])) < 1e-4);
	}

	#[test]
	fn the_frame_returns_to_world_and_keeps_the_heading() {
		let (wall, _) = Frame::carry(FLAT.a, clean_up([0.0, 0.7, 0.714]));
		let (back, turn) = Frame::carry(wall.a, [0.0, 0.0, 1.0]);
		assert!(back.flat());
		assert!(turn.abs() < 1e-5, "a tilt about x keeps world x as the carried axis: turn {turn}");
	}

	#[test]
	fn bad_ups_are_world_z() {
		assert_eq!(clean_up([0.0; 3]), [0.0, 0.0, 1.0]);
		assert_eq!(clean_up([f32::NAN, 0.0, 0.0]), [0.0, 0.0, 1.0]);
		assert_eq!(clean_up([0.00001, 0.0, 1.0]), [0.0, 0.0, 1.0]);
	}
}
