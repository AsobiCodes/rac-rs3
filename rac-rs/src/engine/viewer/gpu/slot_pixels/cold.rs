//! Claim an exact source first. Independent products can then run beside
//! one another, with no pending Store entry or Rayon job held across a wait.
use super::{Arc, Base, Mips, Texture, base};
use crate::viewer::{metalfx, profile, targets};
use std::sync::OnceLock;

#[derive(Default)]
pub(super) struct Parts {
	levels: OnceLock<Arc<Mips>>,
	alpha: OnceLock<(bool, Option<(u8, u8)>)>,
	rgb: OnceLock<u64>,
}

// Charge the entire mip chain before publication, including empty cells.
// targets::mip_chain_on uses the same floor division and one-pixel tail.
pub(super) fn reserve(t: &Texture) -> (Parts, usize) {
	let (mut w, mut h) = (t.w, t.h);
	let (mut bytes, mut count) = (48usize, 0usize);
	while w > 1 || h > 1 {
		w = (w / 2).max(1);
		h = (h / 2).max(1);
		bytes += w * h * 4;
		count += 1;
	}
	// The outer Vec starts empty and doubles from four descriptors.
	bytes += count.next_power_of_two().max(4) * std::mem::size_of::<(u32, u32, Vec<[u8; 4]>)>();
	(Parts::default(), bytes)
}

impl Parts {
	// Work outside the OnceLock. A redraw arriving mid-hash must be able to
	// run the normal path without waiting for the low-priority worker.
	pub(super) fn speculate(&self, at: super::pixels::Epoch, t: &Texture) {
		let live = || at == super::pixels::epoch();
		if live() && self.rgb.get().is_none() {
			let value = metalfx::slot_hash(t);
			if live() { let _ = self.rgb.set(value); }
		}
		if live() && self.levels.get().is_none() {
			let value = Arc::new(targets::mip_chain_on(t, false));
			if live() { let _ = self.levels.set(value); }
		}
		if live() && self.alpha.get().is_none() {
			let value = scan(t);
			if live() { let _ = self.alpha.set(value); }
		}
	}

	#[cfg(feature = "scene-winner")]
	pub(super) fn ready(&self) -> Option<Base> {
		let (clear, alpha) = *self.alpha.get()?;
		Some(Base { levels: self.levels.get()?.clone(), rgb: *self.rgb.get()?, clear, alpha })
	}

	pub(super) fn read(&self, t: &Texture, parallel: bool, fast: bool) -> Base {
		let hash = || *self.rgb.get_or_init(|| {
			let _span = profile::span("slot_rgb");
			metalfx::slot_hash(t)
		});
		let alpha = || *self.alpha.get_or_init(|| {
			let _span = profile::span("slot_alpha");
			if fast { scan(t) } else { base(t) }
		});
		let mips = || self.levels.get_or_init(|| {
			let _span = profile::span("slot_mips");
			Arc::new(targets::mip_chain_on(t, false))
		}).clone();

		// All OnceLock initializers are serial leaves. A racing decoder can
		// complete any single part without depending on the redraw's pool.
		let cold = self.rgb.get().is_none() || self.alpha.get().is_none() || self.levels.get().is_none();
		let (rgb, (levels, (clear, bounds))) = if fast && cold && parallel && t.rgba.len() >= 65536 {
			rayon::join(hash, || rayon::join(mips, alpha))
		} else {
			// Legacy row parallelism stays outside both the store and the
			// initializer. If a warmer wins the race, keep its identical chain.
			if !fast && parallel && self.levels.get().is_none() {
				let _span = profile::span("slot_mips");
				let _ = self.levels.set(Arc::new(targets::mip_chain_on(t, true)));
			}
			let levels = mips();
			let a = alpha();
			(hash(), (levels, a))
		};
		Base { levels, clear, alpha: bounds, rgb }
	}
}

// Once both extremes have occurred, only the 3/5 clearance test can
// change. Stop at a block boundary when even the remaining texels cannot
// change its answer. The count inside a block fits a 16-bit lane.
pub(super) fn scan(t: &Texture) -> (bool, Option<(u8, u8)>) {
	let n = t.rgba.len();
	if n < 4096 || t.w.checked_mul(t.h) != Some(n) { return base(t); }
	let threshold = (n * 3).div_ceil(5);
	let (mut lo, mut hi, mut clear, mut left) = (255u8, 0u8, 0usize, n);
	for block in t.rgba.chunks(4096) {
		let mut hits = 0u16;
		for p in block {
			lo = lo.min(p[3]);
			hi = hi.max(p[3]);
			hits += u16::from(p[3] < 192);
		}
		clear += hits as usize;
		left -= block.len();
		if (lo, hi) == (0, 255) && (clear >= threshold || clear + left < threshold) {
			return (clear >= threshold, None);
		}
	}
	(clear >= threshold, ((lo, hi) != (0, 255)).then_some((lo, hi)))
}

// moby_chain verifies that level zero equals the source byte for byte.
// The original bounds scan visited it twice. Only inspect the lower levels.
pub(super) fn authored(bounds: Option<(u8, u8)>, chain: &[Texture]) -> Option<(u8, u8)> {
	let (lo, hi) = bounds?;
	let Some((next, rest)) = chain.get(1..)?.split_first() else { return bounds };
	let (a, b) = crate::viewer::tie_alpha::bounds(Some(next), Some(rest))?;
	let combined = (lo.min(a), hi.max(b));
	(combined != (0, 255)).then_some(combined)
}
