//! Independent points share a traversal of the border. For power-of-two
//! footprints, reduce the companion directly using four 16-bit sums.
use super::{LIT, SIDE, painted};
use super::super::{Edge, rim_byte};
use rayon::prelude::*;

pub(super) fn distances(places: &[[f32; 3]], border: &[[[f32; 3]; 2]]) -> Vec<u8> {
	let edges: Vec<_> = border.iter().copied().map(Edge::new).collect();
	let mut values = vec![0; places.len()];
	values.par_chunks_mut(256).zip(places.par_chunks(256)).for_each(|(out, points)| {
		let mut groups = points.chunks_exact(4);
		for (q, dst) in groups.by_ref().zip(out.chunks_exact_mut(4)) {
			let q: &[[f32; 3]; 4] = q.try_into().unwrap();
			let mut best = [f32::MAX; 4];
			// Each point sees the same sequence of scalar divisions and
			// dot products. A NaN cannot replace a finite minimum.
			for edge in &edges {
				for i in 0..4 {
					let d = edge.distance(q[i]);
					if d < best[i] { best[i] = d; }
				}
			}
			for (v, d) in dst.iter_mut().zip(best) { *v = rim_byte(std::iter::once(d)); }
		}
		let tail = groups.remainder();
		let n = out.len() - tail.len();
		for (dst, &q) in out[n..].iter_mut().zip(tail) {
			*dst = rim_byte(edges.iter().map(|edge| edge.distance(q)));
		}
	});
	values
}

type Pixel = [u8; 4];

const LO: u64 = 0x00ff_00ff;
const HI: u64 = LO << 8;

#[inline]
fn lanes(p: Pixel) -> u64 {
	// Keep R/B in their original places. Move G/A to the upper
	// half after the same truncation of alpha as paged::halves.
	let v = u64::from(u32::from_le_bytes(p) & 0xfeff_ffff);
	(v & LO) | ((v & HI) << 24)
}

#[inline]
fn average<const N: usize>(sum: u64) -> Pixel {
	// Even 64 * 255 + 32 fits each lane. The mask removes low
	// bits shifted down from the following lane after rounding.
	let bias = 0x0001_0001_0001_0001 * (N * N / 2) as u64;
	let v = (sum + bias) >> (N * N).trailing_zeros();
	(((v & LO) | ((v >> 24) & HI)) as u32).to_le_bytes()
}

struct Source<'a> {
	colour: &'a [Pixel],
	data: &'a [Pixel],
	cells: &'a [u32],
	values: &'a [u8],
	paint: Option<[u8; 3]>,
}

impl Source<'_> {
	fn scale<const N: usize>(&self, dst: &mut [Pixel]) {
		let width = SIDE * N;
		dst.par_chunks_mut(SIDE).with_min_len(16).enumerate().for_each(|(y, row)| {
			let cells = &self.cells[y * SIDE..][..SIDE];
			let top = y * width * N;
			for (x, (out, &cell)) in row.iter_mut().zip(cells).enumerate() {
				let at = top + x * N;
				let mut sum = 0;
				if cell == u32::MAX {
					// Outside every window there is no colour read and no glow test.
					for dy in 0..N {
						for &p in &self.data[at + dy * width..][..N] { sum += lanes(p); }
					}
				} else {
					let value = self.values[cell as usize];
					for dy in 0..N {
						let first = at + dy * width;
						for (dx, &p) in self.data[first..][..N].iter().enumerate() {
							let mut p = p;
							if self.paint.is_some() && painted(self.colour[first + dx], self.paint) { p[2] = 255; }
							if p[2] > LIT / 2 { p[1] = value; }
							sum += lanes(p);
						}
					}
				}
				*out = average::<N>(sum);
			}
		});
	}
}

pub(super) fn reduce(dst: &mut [Pixel], colour: &[Pixel], data: &[Pixel], cells: &[u32],
	values: &[u8], paint: Option<[u8; 3]>, step: usize) {
	let src = Source { colour, data, cells, values, paint };
	match step {
		1 => src.scale::<1>(dst),
		2 => src.scale::<2>(dst),
		4 => src.scale::<4>(dst),
		8 => src.scale::<8>(dst),
		_ => unreachable!(),
	}
}
