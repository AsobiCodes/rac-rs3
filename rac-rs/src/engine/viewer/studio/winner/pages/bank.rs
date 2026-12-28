//! Reuse an exact source across keys, early batches and late layer assignments.
use super::{Taps, prepared::Levels};
use crate::viewer::gpu::pixels::{self, Store};
use rayon::prelude::*;
use std::sync::{Arc, OnceLock};

static BANK: Store<OnceLock<Arc<Levels>>> = Store::new(96 << 20);

#[path = "stream.rs"]
mod stream;

pub(super) fn streaming() -> bool {
	pixels::enabled("page_batch") && crate::devtune::f32("page_stream", 0.) > 0.5
}

pub(super) fn arrive() -> bool {
	streaming() && crate::devtune::f32("page_arrive", 0.) > 0.5
}

pub(super) fn demand() -> bool {
	pixels::enabled("page_batch") && crate::devtune::f32("page_demand", 0.) > 0.5
}

pub(super) fn ready(at: pixels::Epoch, src: &[[u8; 4]], w: usize, h: usize, parallel: bool) -> Option<Arc<Levels>> {
	if !pixels::enabled("page_batch") || w == 0 || h == 0 || w.checked_mul(h)? != src.len() {
		return None;
	}
	let fast = streaming();
	// Deferred assignment can hit this ordinary-page path more often too.
	let parallel = parallel && (arrive() || (!fast && !demand()));
	pixels::attempt(|| cached::<false>(at, src, w, h, parallel, fast).value.clone())
}

// The store copies a source once on a miss. Share that immutable copy with the
// one-frame list, so an exact hit needs no second copy for validation.
pub(super) struct Item {
	pub(super) pixels: Arc<pixels::Pixels>,
	pub(super) value: Arc<Levels>,
}

pub(super) fn whole(at: pixels::Epoch, t: &rac_formats::level::Texture) -> Option<Item> {
	if t.w == 0 || t.h == 0 || t.w.checked_mul(t.h)? != t.rgba.len() { return None; }
	pixels::attempt(|| cached::<false>(at, &t.rgba, t.w, t.h, true, true))
}

fn cached<const DATA: bool>(at: pixels::Epoch, src: &[[u8; 4]], w: usize, h: usize, parallel: bool, fast: bool) -> Item {
	// Height zero is invalid for a normal page. Reserve (w, 0) solely for a
	// square raw companion, whose alpha follows a different conversion.
	let detached = parallel || (fast && arrive());
	let build = || Arc::new(convert::<DATA>(src, w, h, parallel, crate::devtune::f32("smooth_pages", 1.) > 0.5, fast));
	let entry = BANK.get(at, w, if DATA { 0 } else { h }, src, || {
		// Charge all eight levels, 512 square down through 4 square, even
		// while empty. Neither the store nor a OnceLock may wrap a join.
		let bytes = 349_520 * 4 + 8 * std::mem::size_of::<pixels::Pixels>() + 32;
		let cell = if detached { OnceLock::new() } else { OnceLock::from(build()) };
		(cell, bytes)
	});
	let value = entry.value.get().cloned().unwrap_or_else(|| {
		// A decoder may be making the same image on an idle thread.
		// Race it rather than wait. Only commit the finished handle.
		let made = build();
		entry.value.get_or_init(|| made).clone()
	});
	Item { pixels: entry.pixels.clone(), value }
}

pub(super) fn companion(at: pixels::Epoch, src: &[[u8; 4]], w: usize) -> Option<Item> {
	if w == 0 || w.checked_mul(w)? != src.len() { return None; }
	pixels::attempt(|| cached::<true>(at, src, w, w, false, true))
}

pub(super) fn planes(at: pixels::Epoch, t: &rac_formats::level::Texture) -> Option<[Item; 2]> {
	let w = t.w;
	if w == 0 || w.checked_mul(2)? != t.h || w.checked_mul(t.h)? != t.rgba.len() { return None; }
	let (colour, data) = t.rgba.split_at(w * w);
	// Row work starts only after the store has published an empty cell.
	let parallel = arrive();
	pixels::attempt(|| {
		let (a, b) = rayon::join(
			|| cached::<false>(at, colour, w, w, parallel, true),
			|| cached::<true>(at, data, w, w, parallel, true),
		);
		[a, b]
	})
}

pub(super) fn private(src: &[[u8; 4]], w: usize, h: usize, data: bool, smooth: bool) -> Levels {
	if data { convert::<true>(src, w, h, false, smooth, true) }
	else { convert::<false>(src, w, h, false, smooth, true) }
}

#[inline(always)]
fn pixel<const DATA: bool>(mut p: [u8; 4]) -> [u8; 4] {
	p[3] = if DATA { p[3] / 2 * 2 } else { p[3].saturating_mul(2) };
	p
}

fn rows(dst: &mut [[u8; 4]], n: usize, parallel: bool, row: impl Fn(usize, &mut [[u8; 4]]) + Sync) {
	if parallel && n >= 256 {
		dst.par_chunks_mut(n).with_min_len(32).enumerate().for_each(|(y, d)| row(y, d));
	} else {
		for (y, d) in dst.chunks_mut(n).enumerate() {
			row(y, d);
		}
	}
}

// Build the tap lists once per axis. Round only after both axes have been summed.
fn convert<const DATA: bool>(src: &[[u8; 4]], w: usize, h: usize, parallel: bool, smooth: bool, fast: bool) -> Levels {
	if parallel && fast && src.len() <= 512 * 512 && src.iter().all(|p| *p == src[0]) {
		// Every averaging or interpolation footprint yields this same texel.
		let p = pixel::<DATA>(src[0]);
		return (0..8).map(|k| vec![p; (512usize >> k).pow(2)]).collect();
	}
	let mut image = vec![[0; 4]; 512 * 512];
	if (w, h) == (512, 512) {
		for (q, &p) in image.iter_mut().zip(src) {
			*q = pixel::<DATA>(p);
		}
	} else if (w, h) == (1024, 1024) {
		rows(&mut image, 512, parallel, |y, dst| {
			let (a, b) = src[2048 * y..][..2048].split_at(1024);
			for ((p, x), z) in dst.iter_mut().zip(a.chunks_exact(2)).zip(b.chunks_exact(2)) {
				let [l, r, s, t] = [x[0], x[1], z[0], z[1]].map(pixel::<DATA>);
				*p = std::array::from_fn(|c| ((l[c] as u16 + r[c] as u16 + s[c] as u16 + t[c] as u16 + 2) / 4) as u8);
			}
		});
	} else if w < 512 && h < 512 && smooth {
		let pair = |n, i| {
			let mut taps = Taps::Blend(n).at(i);
			let (a, x) = taps.next().unwrap();
			(a, taps.next().unwrap().0, x, 1024 - x)
		};
		let xs: Vec<_> = (0..512).map(|i| pair(w, i)).collect();
		rows(&mut image, 512, parallel, |y, dst| {
			let (a, b, u, v) = pair(h, y);
			let (a, b) = (&src[a * w..][..w], &src[b * w..][..w]);
			for (p, &(i, j, x, z)) in dst.iter_mut().zip(&xs) {
				let (l, r, s, t) = (pixel::<DATA>(a[i]), pixel::<DATA>(a[j]), pixel::<DATA>(b[i]), pixel::<DATA>(b[j]));
				*p = std::array::from_fn(|c| {
					let top = l[c] as u32 * x + r[c] as u32 * z;
					let bottom = s[c] as u32 * x + t[c] as u32 * z;
					((top * u + bottom * v + (1 << 19)) >> 20) as u8
				});
			}
		});
	} else if fast && w.max(h) <= 8192 {
		stream::resample::<DATA>(src, w, h, smooth, &mut image, parallel);
	} else {
		let (x, y) = (Taps::of(w, smooth), Taps::of(h, smooth));
		rows(&mut image, 512, parallel, |j, dst| {
			for (i, p) in dst.iter_mut().enumerate() {
				let (mut sum, mut n) = ([0u32; 4], 0);
				for (row, b) in y.at(j) {
					for (col, a) in x.at(i) {
						let q = pixel::<DATA>(src[row * w + col]);
						n += a * b;
						for c in 0..4 {
							sum[c] += u32::from(q[c]) * (a * b);
						}
					}
				}
				*p = sum.map(|v| ((v + n / 2) / n) as u8);
			}
		});
	}
	let mut levels = Levels::with_capacity(8);
	levels.push(image);
	for k in 1..8 {
		let n = 512 >> k;
		let src = levels.last().unwrap();
		let mut next = vec![[0; 4]; n * n];
		rows(&mut next, n, parallel, |y, dst| {
			let (a, b) = src[4 * n * y..][..4 * n].split_at(2 * n);
			for ((p, x), z) in dst.iter_mut().zip(a.chunks_exact(2)).zip(b.chunks_exact(2)) {
				*p = std::array::from_fn(|c| ((x[0][c] as u16 + x[1][c] as u16 + z[0][c] as u16 + z[1][c] as u16 + 2) / 4) as u8);
			}
		});
		levels.push(next);
	}
	levels
}

#[cfg(test)]
mod tests {
	use super::*;
	#[test]
	fn exact_at_wrap_edges_and_all_levels() {
		for (w, h) in [(1, 1), (7, 13), (512, 512), (513, 255), (1024, 1024)] {
			let src: Vec<_> = (0..w * h).map(|i| [i as u8, (i / 7) as u8, 241, (i * 37) as u8]).collect();
			let got = convert::<false>(&src, w, h, true, crate::devtune::f32("smooth_pages", 1.) > 0.5, false);
			super::super::generate(&src, w, h, |k, px| assert!(got[k as usize] == px, "{w}x{h} mip {k}"));
		}
	}
}
