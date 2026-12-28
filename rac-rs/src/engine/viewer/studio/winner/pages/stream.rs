//! The caller enables parallel rows only outside pending entries. Keep source
//! footprints contiguous when both axes shrink, including noninteger ratios.
use super::{Taps, pixel};

type Rgba = [u8; 4];

pub(super) fn resample<const DATA: bool>(src: &[Rgba], w: usize, h: usize, smooth: bool, image: &mut [Rgba], parallel: bool) {
	if w >= 512 && h >= 512 {
		match (w, h) {
			(1536, 1536) => return fixed::<3, 3, DATA>(src, image, parallel),
			(2048, 2048) => return fixed::<4, 4, DATA>(src, image, parallel),
			(2560, 2560) => return fixed::<5, 5, DATA>(src, image, parallel),
			(4096, 4096) => return fixed::<8, 8, DATA>(src, image, parallel),
			(512, 1024) if parallel => return fixed::<1, 2, DATA>(src, image, parallel),
			(1024, 2048) if parallel => return fixed::<2, 4, DATA>(src, image, parallel),
			(2048, 4096) if parallel => return fixed::<4, 8, DATA>(src, image, parallel),
			_ => {}
		}
		let cols: Vec<_> = (0..512).map(|i| i*w/512..(i+1)*w/512).collect();
		super::rows(image, 512, parallel, |y, dst| {
			let rows = y*h/512..(y+1)*h/512;
			for (out, xs) in dst.iter_mut().zip(&cols) {
				let mut sum = [0u32; 4];
				for r in rows.clone() {
					for &p in &src[r*w+xs.start..r*w+xs.end] {
						let q = pixel::<DATA>(p);
						for c in 0..4 { sum[c] += u32::from(q[c]); }
					}
				}
				let n = (rows.len() * xs.len()) as u32;
				*out = sum.map(|v| ((v + n/2) / n) as u8);
			}
		});
		return;
	}
	// A repeated edge on the small axis may wrap. Reuse Taps rather than
	// clamping that edge. Sum all products before the single rounding.
	let axis = |n: usize| {
		let taps = Taps::of(n, smooth);
		let mut items = Vec::with_capacity(n.max(1024));
		let mut offsets = [0usize; 513];
		for i in 0..512 {
			items.extend(taps.at(i));
			offsets[i+1] = items.len();
		}
		(items, offsets)
	};
	let ((xs, x), (ys, y)) = (axis(w), axis(h));
	super::rows(image, 512, parallel, |j, dst| {
		for (i, out) in dst.iter_mut().enumerate() {
			let (mut sum, mut n) = ([0u32; 4], 0);
			for &(row, b) in &ys[y[j]..y[j+1]] {
				for &(col, a) in &xs[x[i]..x[i+1]] {
					let q = pixel::<DATA>(src[row*w+col]);
					n += a*b;
					for c in 0..4 { sum[c] += u32::from(q[c]) * (a*b); }
				}
			}
			*out = sum.map(|v| ((v + n/2) / n) as u8);
		}
	});
}

// A fixed footprint makes the divisor constant. At most 64 * 255 per lane.
fn fixed<const N: usize, const H: usize, const DATA: bool>(src: &[Rgba], image: &mut [Rgba], parallel: bool) {
	let w = 512 * N;
	let n = (N * H) as u16;
	super::rows(image, 512, parallel, |y, dst| {
		let strip = &src[y * w * H..][..w * H];
		for (x, out) in dst.iter_mut().enumerate() {
			let mut sum = [0u16; 4];
			for r in 0..H {
				let start = r*w + x*N;
				for &p in &strip[start..start+N] {
					let q = pixel::<DATA>(p);
					for c in 0..4 { sum[c] += u16::from(q[c]); }
				}
			}
			*out = sum.map(|v| ((v + n/2) / n) as u8);
		}
	});
}
