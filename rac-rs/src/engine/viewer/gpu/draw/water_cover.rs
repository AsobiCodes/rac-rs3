//! [R3 b72 W3] An opaque water surface hides the fogged effect quads beneath it.
//! [C, runs b72W3_*, level 2 q274] R&C3's swamp lake (class 0xb37, drawn native as the fogged run's water quads, `rac3/lake.rs`)
//! lies about 270 m above the lava pools of a lower part of the level (program-10 gain pairs at z 21..43). The PS2's lake is
//! opaque, so looking down from above the swamp the pools never show; the native fogged run (alpha blend, depth test, no depth
//! write: `part_pipes.rs` pipeline 2) drew them over the lake and through the Enhanced water. Only when the pack says the
//! level's water quads are ONE flat opaque surface (`Looks::water_covers_below`; default off, R&C1 / R&C2 unchanged): a
//! non-water quad whose four corners all lie under that plane and whose eye rays all cross it inside the surface is not drawn.
//! Tested per redraw with the shown camera (frame smoothing safe). A quad the surface hides only in part is drawn whole.
use crate::prims::{plain_tex, WorldQuad};

pub(super) struct Cover {
	/// The water quads' texture key (`Looks::water_quad_texture`): those quads are the surface itself, never hidden.
	pub key: usize,
	z: f32,
	lo: [f32; 2],
	hi: [f32; 2],
	eye: [f32; 3],
}

/// Two water quads further apart in height than this are not one plane (no cover).
const FLAT: f32 = 0.01;

impl Cover {
	/// The surface of the fogged run `quads` of `level` seen from `eye`, if the pack asks for it, the water quads are one flat
	/// plane and the eye is above it.
	pub(super) fn of(level: usize, quads: &[WorldQuad], eye: [f32; 3]) -> Option<Cover> {
		let looks = crate::looks::get();
		if !(looks.water_covers_below)(level) {
			return None;
		}
		let key = (looks.water_quad_texture)(level)?;
		Self::of_key(key, quads, eye)
	}

	fn of_key(key: usize, quads: &[WorldQuad], eye: [f32; 3]) -> Option<Cover> {
		let mut it = quads.iter().filter(|q| plain_tex(q.tex) == key).flat_map(|q| q.pos.iter());
		let first = it.next()?;
		let mut c = Cover { key, z: first[2], lo: [first[0], first[1]], hi: [first[0], first[1]], eye };
		for p in it {
			if (p[2] - c.z).abs() > FLAT {
				return None;
			}
			c.lo = [c.lo[0].min(p[0]), c.lo[1].min(p[1])];
			c.hi = [c.hi[0].max(p[0]), c.hi[1].max(p[1])];
		}
		(eye[2] > c.z + FLAT).then_some(c)
	}

	/// The surface hides all of `q` (a water quad never).
	pub(super) fn hides(&self, q: &WorldQuad) -> bool {
		plain_tex(q.tex) != self.key && q.pos.iter().all(|p| self.hides_point(*p))
	}

	fn hides_point(&self, p: [f32; 3]) -> bool {
		if !(p[2] < self.z - FLAT) {
			return false;
		}
		// Where the eye ray to p crosses the plane: t in (0, 1) because the eye is above the plane and p below it.
		let t = (self.eye[2] - self.z) / (self.eye[2] - p[2]);
		let x = self.eye[0] + (p[0] - self.eye[0]) * t;
		let y = self.eye[1] + (p[1] - self.eye[1]) * t;
		(self.lo[0]..=self.hi[0]).contains(&x) && (self.lo[1]..=self.hi[1]).contains(&y)
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn quad(tex: usize, z: f32, x0: f32, y0: f32, s: f32) -> WorldQuad {
		let pos = [[x0, y0, z], [x0 + s, y0, z], [x0 + s, y0 + s, z], [x0, y0 + s, z]];
		WorldQuad { pos, uv: [[0.0; 2]; 4], colour: [[1.0; 4]; 4], tex, additive: false }
	}

	#[test]
	fn lake_hides_what_lies_under_it_only() {
		let (lake, lava) = (0xfffe, 7);
		let quads = [quad(lake, 314.0, 0.0, 0.0, 600.0), quad(lava, 30.0, 290.0, 290.0, 20.0)];
		let c = Cover::of_key(lake, &quads, [300.0, 300.0, 330.0]).unwrap();
		assert!(c.hides(&quads[1]));
		assert!(!c.hides(&quads[0]), "the surface itself");
		assert!(!c.hides(&quad(lava, 320.0, 290.0, 290.0, 20.0)), "above the water");
		// Far outside the lake: the eye ray crosses the plane beyond its edge.
		// (eye 16 above the plane, lava 284 under it: the crossing is 16 / 300 of the way, x 300 + 19700 * 0.053 = 1351 > 600)
		assert!(!c.hides(&quad(lava, 30.0, 20000.0, 300.0, 20.0)));
		// An eye under the water: no cover.
		assert!(Cover::of_key(lake, &quads, [300.0, 300.0, 300.0]).is_none());
		// Not one plane: no cover.
		assert!(Cover::of_key(lake, &[quads[0], quad(lake, 200.0, 0.0, 0.0, 10.0)], [0.0, 0.0, 400.0]).is_none());
	}
}
