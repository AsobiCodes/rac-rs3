//! A small BC7 encoder (mode 6 only: one line through RGBA per block, 16 steps, 7 bits + 1 shared bit per end) for pages the game makes while it
//! runs and that go into an array whose other layers are BC7 already (`studio/winner/pages.rs`). Not for making art: that is done beforehand
//! with a full encoder. Fast: 512 x 512 with its levels in a few milliseconds over the worker threads (test `speed`, ignored).
use rayon::prelude::*;

const WEIGHT: [i32; 16] = [0, 4, 9, 13, 17, 21, 26, 30, 34, 38, 43, 47, 51, 55, 60, 64];

type P = [f32; 4];

fn dot(a: P, b: P) -> f32 {
	a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3]
}

/// An end as 8 bits a channel whose lowest bits are all `p` (7 bits + the shared one).
fn quantise(v: P, p: u8) -> [u8; 4] {
	v.map(|x| (((x - f32::from(p)) * 0.5).round().clamp(0., 127.) as u8) << 1 | p)
}

/// The better of the two shared bits.
fn end(v: P) -> [u8; 4] {
	let off = |q: [u8; 4]| (0..4).map(|k| (f32::from(q[k]) - v[k]).powi(2)).sum::<f32>();
	let (a, b) = (quantise(v, 0), quantise(v, 1));
	if off(a) <= off(b) { a } else { b }
}

/// The steps of the 16 pixels between two ends, and the squared error.
fn steps(px: &[P; 16], a: [u8; 4], b: [u8; 4]) -> ([u8; 16], f32) {
	let table: [P; 16] = std::array::from_fn(|i| std::array::from_fn(|k| ((i32::from(a[k]) * (64 - WEIGHT[i]) + i32::from(b[k]) * WEIGHT[i] + 32) >> 6) as f32));
	let mut idx = [0u8; 16];
	let mut err = 0.;
	for (i, p) in px.iter().enumerate() {
		let mut best = f32::MAX;
		for (n, t) in table.iter().enumerate() {
			let d: P = std::array::from_fn(|k| p[k] - t[k]);
			let e = dot(d, d);
			if e < best {
				(best, idx[i]) = (e, n as u8);
			}
		}
		err += best;
	}
	(idx, err)
}

/// The ends that fit the chosen steps best (least squares); None: all pixels on one step.
fn refit(px: &[P; 16], idx: &[u8; 16]) -> Option<(P, P)> {
	let (mut aa, mut ab, mut bb) = (0f32, 0f32, 0f32);
	let (mut pa, mut pb) = ([0f32; 4], [0f32; 4]);
	for (p, &i) in px.iter().zip(idx) {
		let w = WEIGHT[i as usize] as f32 / 64.;
		let v = 1. - w;
		aa += v * v;
		ab += v * w;
		bb += w * w;
		for k in 0..4 {
			pa[k] += v * p[k];
			pb[k] += w * p[k];
		}
	}
	let det = aa * bb - ab * ab;
	(det.abs() > 1e-4).then(|| {
		(std::array::from_fn(|k| ((pa[k] * bb - pb[k] * ab) / det).clamp(0., 255.)), std::array::from_fn(|k| ((pb[k] * aa - pa[k] * ab) / det).clamp(0., 255.)))
	})
}

pub fn encode_block(rgba: &[[u8; 4]; 16]) -> [u8; 16] {
	let px: [P; 16] = rgba.map(|p| p.map(f32::from));
	let mid: P = std::array::from_fn(|k| px.iter().map(|p| p[k]).sum::<f32>() / 16.);
	// The direction the pixels spread in: a few turns of the power method, begun with the widest channel's row.
	let mut cov = [[0f32; 4]; 4];
	for p in &px {
		let d: P = std::array::from_fn(|k| p[k] - mid[k]);
		for r in 0..4 {
			for c in 0..4 {
				cov[r][c] += d[r] * d[c];
			}
		}
	}
	let widest = (0..4).max_by(|&a, &b| cov[a][a].total_cmp(&cov[b][b])).unwrap_or(0);
	let mut axis = cov[widest];
	for _ in 0..6 {
		let v: P = std::array::from_fn(|r| dot(cov[r], axis));
		let l = dot(v, v).sqrt();
		if l < 1e-6 {
			break;
		}
		axis = v.map(|x| x / l);
	}
	let l = dot(axis, axis).sqrt();
	let (mut lo, mut hi) = (0f32, 0f32);
	if l > 1e-6 {
		axis = axis.map(|x| x / l);
		for p in &px {
			let t = dot(std::array::from_fn(|k| p[k] - mid[k]), axis);
			(lo, hi) = (lo.min(t), hi.max(t));
		}
	}
	let at = |t: f32| -> P { std::array::from_fn(|k| (mid[k] + axis[k] * t).clamp(0., 255.)) };
	let (mut a, mut b) = (end(at(lo)), end(at(hi)));
	let (mut idx, mut err) = steps(&px, a, b);
	for _ in 0..2 {
		let Some((na, nb)) = refit(&px, &idx) else { break };
		let (na, nb) = (end(na), end(nb));
		let (ni, ne) = steps(&px, na, nb);
		if ne >= err {
			break;
		}
		(a, b, idx, err) = (na, nb, ni, ne);
	}
	// The first pixel's step has only three bits: its highest must be 0.
	if idx[0] & 8 != 0 {
		std::mem::swap(&mut a, &mut b);
		idx = idx.map(|i| 15 - i);
	}
	let mut bits = 1u128 << 6;
	let mut at = 7;
	let mut put = |v: u8, n: u32| {
		bits |= u128::from(v) << at;
		at += n;
	};
	for k in 0..4 {
		put(a[k] >> 1, 7);
		put(b[k] >> 1, 7);
	}
	put(a[0] & 1, 1);
	put(b[0] & 1, 1);
	for (i, &v) in idx.iter().enumerate() {
		put(v, if i == 0 { 3 } else { 4 });
	}
	bits.to_le_bytes()
}

/// One level, `w` x `h` pixels (a side under 4 repeats its last pixel). Blocks row by row.
pub fn encode_level(w: usize, h: usize, px: &[[u8; 4]]) -> Vec<u8> {
	assert_eq!(px.len(), w * h);
	let (bw, bh) = (w.div_ceil(4), h.div_ceil(4));
	let mut out = vec![0u8; bw * bh * 16];
	out.par_chunks_mut(bw * 16).with_min_len(8).enumerate().for_each(|(y, row)| {
		for (x, o) in row.chunks_exact_mut(16).enumerate() {
			let b = std::array::from_fn(|i| px[(y * 4 + i / 4).min(h - 1) * w + (x * 4 + i % 4).min(w - 1)]);
			o.copy_from_slice(&encode_block(&b));
		}
	});
	out
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::texpack::bc7dec::decode_level;

	fn worst(w: usize, h: usize, px: &[[u8; 4]]) -> (u8, f64) {
		let back = decode_level(w as u32, h as u32, &encode_level(w, h, px)).unwrap();
		let d: Vec<u8> = px.iter().flatten().zip(&back).map(|(a, b)| a.abs_diff(*b)).collect();
		(*d.iter().max().unwrap(), d.iter().map(|&x| f64::from(x).powi(2)).sum::<f64>() / d.len() as f64)
	}

	#[test]
	fn flat_and_smooth_pages_come_back() {
		assert!(worst(16, 16, &[[200, 17, 90, 255]; 256]).0 <= 1);
		let ramp: Vec<[u8; 4]> = (0..64 * 64).map(|i| [(i % 64 * 4) as u8, (i / 64 * 4) as u8, 128, 255]).collect();
		let (most, mean) = worst(64, 64, &ramp);
		assert!(most <= 8 && mean < 6., "{most} {mean}");
	}

	#[test]
	fn a_cutout_keeps_its_edge() {
		let px: Vec<[u8; 4]> = (0..64 * 64).map(|i| if (i % 64 + i / 64) % 7 < 3 { [40, 120, 30, 255] } else { [40, 120, 30, 0] }).collect();
		let back = decode_level(64, 64, &encode_level(64, 64, &px)).unwrap();
		assert!(px.iter().zip(back.chunks_exact(4)).all(|(a, b)| (a[3] >= 128) == (b[3] >= 128)));
	}

	#[test]
	fn small_levels_have_one_block() {
		for n in [1usize, 2, 4] {
			assert_eq!(encode_level(n, n, &vec![[9, 9, 9, 9]; n * n]).len(), 16);
		}
	}

	#[test]
	#[ignore = "a measurement"]
	fn speed() {
		let px: Vec<[u8; 4]> = (0..512 * 512u32).map(|i| i.wrapping_mul(2_654_435_761).to_le_bytes()).collect();
		let t = std::time::Instant::now();
		std::hint::black_box(encode_level(512, 512, &px));
		eprintln!("512 x 512: {:.2} ms", t.elapsed().as_secs_f64() * 1000.);
	}
}
