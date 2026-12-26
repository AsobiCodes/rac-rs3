//! What a picture's water tells the thrown water (viewer/waterspray.rs): where something came down into it (`Wakes`), and the waters
//! themselves (`Waters`), on which a drop can fall back. Both water passes write into the same one; `Gpu::post_frame` takes it.

use super::surfaces::Waters;
use super::WaterFx;

#[derive(Default)]
pub(in crate::viewer) struct Thrown {
	/// (point on the surface, size: 1 = the hero jumps in).
	pub(in crate::viewer) splashes: Vec<([f32; 3], f32)>,
	pub(in crate::viewer) waters: Waters,
}

impl Thrown {
	pub(super) fn note(&mut self, waters: Waters, splashes: &[([f32; 3], f32)]) {
		self.splashes.extend_from_slice(splashes);
		self.waters.join(waters);
	}
}

impl WaterFx {
	/// Drops that fell back into the water leave small rings.
	pub(in crate::viewer) fn fallen(&mut self, now: f32, at: &[[f32; 3]], dived: &[([f32; 3], f32)]) {
		for &(p, size) in dived {
			self.rings.splash(now, p, size);
			self.touch.splash(now, p, size);
		}
		for &p in at {
			self.rings.drop(now, p);
			self.touch.drop(now, p);
		}
	}
}
