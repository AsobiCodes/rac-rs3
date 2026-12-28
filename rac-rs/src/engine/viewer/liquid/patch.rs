//! A liquid window's companion at the bank resolution. No colour-plane
//! copy or full-size temporary image. All inputs belong to this insertion.
use super::{Fill, LIT, Texture, painted, rim_value};
use crate::viewer::{profile, targets};
use rayon::prelude::*;

mod arrive;
mod prime;

const SIDE: usize = 512;

impl Fill {
	pub(in crate::viewer) fn bank_rim(&self, points: &[[f32; 3]], uvs: &[[f32; 2]], faces: &[(u32, [u32; 3])],
		page: &Texture, key: u32, selected: Option<&[u32]>) -> Option<Vec<Vec<[u8; 4]>>> {
		let w = page.w;
		// Smaller pages may blend across a seam. Leave those to pages::generate.
		if !(SIDE..=4096).contains(&w) || page.h != 2 * w || page.rgba.len() != 2 * w * w {
			return None;
		}
		let fast = crate::devtune::f32("rim_arrive", 0.) > 0.5;
		let step = w / SIDE;
		let pitch = w.div_ceil(step);
		// At most 1023 cells on an axis. The paint and glow decisions depend
		// only on the source pixel. Painting sets blue to 255 every time,
		// and green takes the last distance written if that blue is lit.
		let raster = || {
			let scan = profile::span("cast_raster");
			let mut cells = vec![u32::MAX; pitch * pitch];
			let mut places = Vec::new();
			let border = self.rim_cells(points, uvs, faces, page, key, w, step, selected, |x, y, q, _| {
				let i = &mut cells[y * pitch + x];
				if *i == u32::MAX {
					*i = places.len() as u32;
					places.push(q);
				} else {
					places[*i as usize] = q;
				}
			});
			drop(scan);
			let distances = profile::span("cast_edges");
			let values: Vec<u8> = if fast {
				arrive::distances(&places, &border)
			} else if selected.is_some() {
				let edges: Vec<_> = border.iter().copied().map(super::Edge::new).collect();
				places.par_iter().with_min_len(128).map(|&q| super::rim_byte(edges.iter().map(|e| e.distance(q)))).collect()
			} else {
				places.par_iter().with_min_len(128).map(|&q| rim_value(q, &border)).collect()
			};
			drop(distances);
			(cells, values)
		};
		let (fresh, reused);
		let (cells, values) = if fast && matches!(w, 512 | 1024 | 2048 | 4096)
			&& let Some(ids) = selected.filter(|v| v.len() <= 2048)
			&& crate::devtune::f32("rim_prime", 0.) > 0.5
		{
			reused = prime::reuse(self, points, uvs, faces, key, w, ids, raster);
			reused.as_ref()
		} else {
			fresh = raster();
			&fresh
		};
		let _reduce = profile::span("cast_reduce");
		let (colour, data) = page.rgba.split_at(w * w);
		let mut base = Texture { w: SIDE, h: SIDE, rgba: vec![[0; 4]; SIDE * SIDE] };
		// Same source intervals and integer rounding as pages::Taps for
		// 512 or larger, including widths not divisible by 512.
		let taps = |k: usize| k * w / SIDE..(k + 1) * w / SIDE;
		let aligned = fast && matches!(w, 512 | 1024 | 2048 | 4096);
		if aligned {
			arrive::reduce(&mut base.rgba, colour, data, cells, values, self.paint, step);
		} else {
			base.rgba.par_chunks_mut(SIDE).with_min_len(16).enumerate().for_each(|(y, row)| {
				for (x, dst) in row.iter_mut().enumerate() {
					let mut sum = [0u32; 4];
					// For integral scale the whole output footprint is one rim cell.
					let aligned = w % SIDE == 0;
					let common = cells[y * pitch + x];
					let n = (taps(y).len() * taps(x).len()) as u32;
					for ty in taps(y) {
						for tx in taps(x) {
							let i = ty * w + tx;
							let mut p = data[i];
							// paged::halves halves alpha before pages::generate doubles it.
							p[3] = p[3] / 2 * 2;
							let cell = if aligned { common } else { cells[(ty / step) * pitch + tx / step] };
							if cell != u32::MAX {
								if painted(colour[i], self.paint) { p[2] = 255; }
								if p[2] > LIT / 2 { p[1] = values[cell as usize]; }
							}
							for c in 0..4 { sum[c] += u32::from(p[c]); }
						}
					}
					*dst = sum.map(|v| ((v + n / 2) / n) as u8);
				}
			});
		}
		let mips = targets::mip_chain_on(&base, true);
		Some(std::iter::once(base.rgba).chain(mips.into_iter().take(7).map(|m| m.2)).collect())
	}
}
