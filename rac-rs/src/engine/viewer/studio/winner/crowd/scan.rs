//! Count glass and sampled holes together. The sampling grid starts at texel zero.
use super::{
	Live, Texture,
	cover::{Cover, SOLID},
};
use crate::viewer::gpu::pixels::{self, Entry, Store};
use rayon::prelude::*;
use std::sync::Arc;

type Answer = (Cover, f32);
pub(super) type ResultSet = Vec<(u32, Arc<Entry<Answer>>)>;
static ANSWERS: Store<Answer> = Store::new(48 << 20);

fn scan(src: &[[u8; 4]], thin: bool, framed: bool) -> Answer {
	let n = src.len();
	let step = (n / 16384) | 1;
	let samples = n.div_ceil(step);
	let mut hist = [0usize; 256];
	let (mut solid, mut holes) = (0, 0);
	let mut next = 0;
	for (i, p) in src.iter().enumerate() {
		let a = p[3];
		hist[a as usize] += 1;
		solid += usize::from(a > SOLID);
		if i == next {
			holes += usize::from(a < 8);
			next += step;
		}
		// Neither kind of pane can have this many opaque pixels.
		if solid > 0 && (!thin || solid * 10 >= n) && (!framed || solid * 5 > n) {
			let left = n.saturating_sub(next).div_ceil(step);
			if (holes + left) as f32 / samples as f32 <= 0.02 {
				return (Cover::Solid, 0.);
			}
			holes += src.get(next..).unwrap_or_default().iter().step_by(step).filter(|p| p[3] < 8).count();
			break;
		}
	}
	if solid == 0 {
		return (if hist[0] == n { Cover::Solid } else { Cover::Soft }, 0.);
	}
	let glass = hist[16..=235].iter().sum::<usize>();
	if thin && solid * 10 < n && glass * 5 >= n && hist[..16].iter().sum::<usize>() * 10 >= n * 3 {
		return (Cover::Soft, 0.);
	}
	if framed && solid * 5 <= n && glass * 20 >= n * 9 {
		let mut band = hist[12..37].iter().sum::<usize>();
		for start in 12..=188 {
			if band * 20 >= n * 9 {
				return (Cover::Soft, 0.);
			}
			band = band - hist[start] + hist[start + 25];
		}
	}
	let gap = holes as f32 / samples as f32;
	if gap > 0.02 { (Cover::Cut, gap) } else { (Cover::Solid, 0.) }
}

fn read(at: pixels::Epoch, w: usize, h: usize, src: &[[u8; 4]]) -> Arc<Entry<Answer>> {
	ANSWERS.get(at, w, h, src, || {
		let thin = crate::devtune::f32("thin_pane", 0.) > 0.5;
		let framed = crate::devtune::f32("framed_panes", 1.) >= 0.5;
		(scan(src, thin, framed), 0)
	})
}

pub(crate) fn warm(at: pixels::Epoch, w: usize, h: usize, src: &[[u8; 4]]) -> Option<Arc<pixels::Pixels>> {
	if !pixels::enabled("cover_batch") || at != pixels::epoch() {
		return None;
	}
	pixels::attempt(|| read(at, w, h, src).pixels.clone())
}

pub(super) fn one(t: &Texture) -> Option<Answer> {
	if !pixels::enabled("cover_batch") {
		return None;
	}
	pixels::attempt(|| read(pixels::epoch(), t.w, t.h, &t.rgba).value)
}

pub(super) fn batch(a: &Live<'_>) -> ResultSet {
	if !pixels::enabled("cover_batch") || !pixels::local() {
		return Vec::new();
	}
	let stamp = pixels::epoch();
	let mut todo = Vec::new();
	for &(mat, _) in &a.class.mesh.faces {
		let key = mat & rac_formats::mobies::KEY_MASK;
		if !todo.iter().any(|&(k, _)| k == key)
			&& let Some(t) = a.textures.get(&key)
		{
			todo.push((key, t));
		}
	}
	pixels::attempt(|| {
		let unique = pixels::groups(todo.iter().map(|&(_, t)| (false, Some(t))));
		unique
			.par_iter()
			.with_max_len(1)
			.flat_map_iter(|indices| {
				let t = todo[indices[0]].1;
				let answer = read(stamp, t.w, t.h, &t.rgba);
				let todo = &todo;
				indices.iter().map(move |&i| (todo[i].0, answer.clone()))
			})
			.collect()
	})
	.filter(|_| stamp == pixels::epoch())
	.unwrap_or_default()
}

#[cfg(test)]
mod tests {
	use super::*;
	#[test]
	fn same_as_panes_and_odd_grid() {
		for n in [0, 1, 49, 50, 51, 32767, 32768, 65539, 262144] {
			for alphas in [
				&[0][..],
				&[250],
				&[255],
				&[251, 0, 7, 8],
				&[255, 99, 99, 98, 103, 0],
				&[12, 36, 36, 0, 0, 251],
			] {
				let t = Texture {
					w: n,
					h: 1,
					rgba: (0..n).map(|i| [alphas[i % alphas.len()]; 4]).collect(),
				};
				let expected = if super::super::veil::pane(&t) {
					(Cover::Soft, 0.)
				} else {
					super::super::cover::sampled(&t.rgba)
				};
				assert_eq!(
					scan(
						&t.rgba,
						crate::devtune::f32("thin_pane", 0.) > 0.5,
						crate::devtune::f32("framed_panes", 1.) >= 0.5
					),
					expected
				);
			}
		}
	}
	#[test]
	fn pane_and_hole_boundaries() {
		let mut src = [[0; 4]; 100];
		src[30..91].fill([200; 4]);
		src[91..].fill([255; 4]);
		assert_eq!(scan(&src, true, false), (Cover::Soft, 0.));
		src[90] = [255; 4];
		assert_eq!(scan(&src, true, false), (Cover::Cut, 0.3));
		assert_eq!(scan(&src, false, true), (Cover::Soft, 0.));
		src.fill([255; 4]);
		src[98..].fill([7; 4]);
		assert_eq!(scan(&src, true, true), (Cover::Solid, 0.));
	}
}
