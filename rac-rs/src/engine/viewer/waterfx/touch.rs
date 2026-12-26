//! What touches the water the fast renderer draws itself (its flat lake and the open sea): the same wakes and rings as in the water pass
//! (`Wakes`, `Rings`), on that water's own plane, handed to `hero_water.wgsl` as one block a picture. The two passes never own the same
//! water, so each keeps its own paths. The pack hands the hero and the movers once a field (`Gpu::water_movers`).

use super::contacts::Rings;
use super::wakes::{Wakes, TRAIL};

/// Rings at most here (the shader's `rings` holds two rows each).
const RINGS_FAST: usize = 64;

/// `HeroWater` of hero_water.wgsl.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(in crate::viewer) struct Rows {
	count: [f32; 4],
	wake_box: [f32; 4],
	ring_box: [f32; 4],
	trail: [[f32; 4]; 2 * TRAIL],
	rings: [[f32; 4]; 2 * RINGS_FAST],
}

#[derive(Default)]
pub(in crate::viewer) struct Touch {
	rings: Rings,
	wakes: Wakes,
	/// The pack hands the hero and the movers itself: the particle feed (`set_particles`) leaves the water alone.
	pub(in crate::viewer) fed: bool,
}

impl Touch {
	pub(super) fn feed(&mut self, frame: u32, hero: Option<[f32; 3]>, movers: &[(u32, [f32; 3], f32)], parts: &[[f32; 3]]) {
		self.rings.most = RINGS_FAST;
		self.rings.feed(frame, hero, parts.iter().copied());
		self.wakes.feed(frame, hero, movers, parts);
	}

	pub(super) fn splash(&mut self, now: f32, p: [f32; 3], size: f32) {
		self.rings.splash(now, p, size);
	}

	/// A drop falls back into the water.
	pub(super) fn drop(&mut self, now: f32, p: [f32; 3]) {
		self.rings.drop(now, p);
	}

	/// This picture's rows on the flat water `b` (min x, y, z, max x, y, z) at the water's time `now`.
	pub(in crate::viewer) fn rows(&mut self, now: f32, b: [f32; 6], out: &mut super::thrown::Thrown) -> Rows {
		let (wake, splashes) = self.wakes.update(now, &[b], &[], &[]);
		let mut own = super::surfaces::Waters::default();
		own.add_flat(b);
		out.note(own, &splashes);
		for (p, size) in splashes {
			self.rings.splash(now, p, size);
		}
		self.rings.place(now, std::iter::once([b[2], b[0], b[1], b[3], b[4]]));
		let ring = self.rings.rows(now);
		let n = (ring.len() / 2).min(RINGS_FAST);
		let mut r = Rows { count: { let h = self.wakes.hero.unwrap_or([1.0e6; 3]); [wake.n as f32, n as f32, h[0], h[1]] }, wake_box: wake.wbox, ring_box: [0.0; 4], trail: wake.trail, rings: [[0.0; 4]; 2 * RINGS_FAST] };
		r.rings[..2 * n].copy_from_slice(&ring[..2 * n]);
		if n > 0 {
			let mut bx = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
			for q in ring[..2 * n].chunks_exact(2) {
				let far = q[0][3] + 3.0 * q[1][1];
				bx = [bx[0].min(q[0][0] - far), bx[1].min(q[0][1] - far), bx[2].max(q[0][0] + far), bx[3].max(q[0][1] + far)];
			}
			r.ring_box = bx;
		}
		if log_on() {
			use std::sync::atomic::{AtomicU32, Ordering};
			static N: AtomicU32 = AtomicU32::new(0);
			if N.fetch_add(1, Ordering::Relaxed).is_multiple_of(60) {
				eprintln!("water touch: plane {:.2}, hero {:?}, wake points {}, rings {n}", b[2], self.wakes.hero, wake.n);
			}
		}
		r
	}
}

/// RAC_WATER_TOUCH_LOG=1: once a second what the water got.
fn log_on() -> bool {
	static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*ON.get_or_init(|| std::env::var("RAC_WATER_TOUCH_LOG").is_ok_and(|v| v == "1"))
}

impl crate::viewer::Gpu {
	/// The pack's own feed: the field count, the hero's feet and the drawn mobys (id, place, bounding radius).
	pub fn water_movers(&mut self, field: u32, hero: Option<[f32; 3]>, movers: &[(u32, [f32; 3], f32)]) {
		self.waterfx.touch.fed = true;
		self.waterfx.contacts(field, hero, std::iter::empty(), movers);
		self.waterspray.hero(field, hero);
	}
}
