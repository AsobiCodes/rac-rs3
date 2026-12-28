//! The held weapon's body as a box, for effect sprites that sit inside it (gas or a glow deep in the muzzle). A sprite is pulled towards
//! the eye by up to its own radius so that it clears the surface that emits it (`Projection::offsets`). Inside a barrel that lifted it
//! through the wall: the gas lay on the outside. The PS2 tests such a sprite at its own depth: seen into the muzzle, hidden from the side.

pub struct Held {
	/// World place of the body's own origin, and where its own axes point (with its size).
	pub at: [f32; 3],
	pub axes: [[f32; 3]; 3],
	/// The body's ends along its own axes.
	pub lo: [f32; 3],
	pub hi: [f32; 3],
}

impl Held {
	/// From the shape's points in its own axes.
	pub fn new(at: [f32; 3], axes: [[f32; 3]; 3], points: &[[f32; 3]]) -> Option<Self> {
		let first = *points.first()?;
		let (lo, hi) = points.iter().fold((first, first), |(a, b), p| (std::array::from_fn(|k| a[k].min(p[k])), std::array::from_fn(|k| b[k].max(p[k]))));
		Some(Self { at, axes, lo, hi })
	}

	/// Is this place of the world inside the body? A muzzle flash at the very end of the barrel (`MOUTH`) is not.
	pub fn holds(&self, p: [f32; 3]) -> bool {
		/// Share of the body's length at its ends that counts as outside.
		const MOUTH: f32 = 0.04;
		(0..3).all(|k| {
			let a = self.axes[k];
			let along = (0..3).map(|j| (p[j] - self.at[j]) * a[j]).sum::<f32>() / a.iter().map(|x| x * x).sum::<f32>().max(1e-9);
			let rim = MOUTH * (self.hi[k] - self.lo[k]);
			(self.lo[k] + rim..=self.hi[k] - rim).contains(&along)
		})
	}
}

/// Keep only the last local bounds. The weak owner prevents address reuse,
/// while world placement and axes always come from the current record.
#[derive(Default)]
pub struct HeldBounds {
	class: std::sync::Weak<rac_formats::mobies::MobyClass>,
	pose: Option<std::sync::Arc<Vec<[f32; 12]>>>,
	ends: Option<[[f32; 3]; 2]>,
}

impl HeldBounds {
	pub fn place(&mut self, at: [f32; 3], axes: [[f32; 3]; 3], class: &std::sync::Arc<rac_formats::mobies::MobyClass>,
		pose: Option<&std::sync::Arc<Vec<[f32; 12]>>>) -> Option<Held> {
		use std::sync::Arc;
		let same = self.class.as_ptr() == Arc::as_ptr(class) && match (&self.pose, pose) {
			(None, None) => true,
			(Some(a), Some(b)) => Arc::ptr_eq(a, b) || crate::viewer::pose_cache::same_mats(a, b),
			_ => false,
		};
		if !same {
			let ends = if let Some(mats) = pose {
				// Exactly the zip length and order of anim::skin. Only the
				// position affects the bounds. Keep the same first-point fold.
				let unit = class.scale / 1024.;
				let points = class.mesh.positions.iter().zip(&class.normals).zip(&class.skin)
					.map(|((p, _), s)| s.skin_position(p, mats, unit));
				let mut points = points.peekable();
				let first = *points.peek()?;
				let (lo, hi) = points.fold((first, first), |(a, b), p|
					(std::array::from_fn(|k| a[k].min(p[k])), std::array::from_fn(|k| b[k].max(p[k]))));
				[lo, hi]
			} else {
				let h = Held::new(at, axes, &class.mesh.positions)?;
				[h.lo, h.hi]
			};
			self.class = Arc::downgrade(class);
			self.pose = pose.cloned();
			self.ends = Some(ends);
		}
		let [lo, hi] = self.ends?;
		Some(Held { at, axes, lo, hi })
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn inside_is_the_turned_box_without_its_ends() {
		let points = [[-0.2, -1.0, -0.2], [0.2, 0.0, 0.2]];
		// The body's own y points along the world's -x, twice as long.
		let h = Held::new([5., 0., 1.], [[0., 2., 0.], [-2., 0., 0.], [0., 0., 2.]], &points).unwrap();
		assert!(h.holds([6.6, 0.1, 1.1]));
		assert!(!h.holds([6.98, 0., 1.]), "the mouth");
		assert!(!h.holds([6., 0.5, 1.]) && !h.holds([4.5, 0., 1.]));
	}
}
