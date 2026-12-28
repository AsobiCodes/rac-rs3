//! Keep complete bodies up to the first changed slot or allocation.
use super::super::actors::{Times, Uploads};
use super::{Crowd, backend};
use std::panic::{AssertUnwindSafe, catch_unwind};

mod vacant;
mod views;
mod runs;

pub(super) struct Laid {
	slot: usize,
	stamp: u64,
	end: usize,
	rays: usize,
}

fn prefix(laid: &[Laid], live: &[usize], stamp: impl Fn(usize) -> u64) -> usize {
	laid.iter()
		.zip(live)
		.take_while(|&(l, &slot)| l.slot == slot && l.stamp == stamp(slot))
		.count()
}

fn append_rays(out: &mut Vec<u32>, indices: &[u32], hair: &[u32]) {
	let mut at = 0;
	for &t in hair {
		let skip = t as usize * 3;
		out.extend_from_slice(&indices[at..skip]);
		at = skip + 3;
	}
	out.extend_from_slice(&indices[at..]);
}

impl Crowd {
	pub(super) fn next_stamp(&mut self) -> u64 {
		self.stamps += 1;
		self.stamps
	}

	pub(super) fn write_lists(
		&mut self,
		q: &wgpu::Queue,
		r: &backend::Renderer,
		uploads: &mut Uploads,
	) {
		let times = uploads.times;
		let tail = crate::devtune::f32("cast_tail", 1.) > 0.5;
		let keep = {
			let _picture = times.span("cast_picture");
			if tail {
				prefix(&self.laid, &self.live, |s| self.slots[&s].stamp)
			} else {
				0
			}
		};
		let before = uploads.rays;
		if uploads.enabled && crate::devtune::f32("cast_views", 1.) > 0.5 {
			let runs = tail && keep < self.live.len() && crate::devtune::f32("cast_runs", 0.) > 0.5;
			let result = catch_unwind(AssertUnwindSafe(|| {
				if runs { return self.write_runs(q, r, times, before, keep); }
				self.laid.truncate(keep);
				self.write_views(q, r, times, before)
			}));
			if matches!(result, Ok(Some(()))) {
				uploads.rays = self.laid.last().map_or(0, |l| l.rays);
				self.indices.clear();
				self.rays.clear();
				return;
			}
			// Dropping a partial view enqueues it. Overwrite the same suffix.
		}
		self.laid.truncate(keep);
		self.buffered_lists(q, r, times, before);
		uploads.rays = self.rays.len();
	}

	fn buffered_lists(
		&mut self,
		q: &wgpu::Queue,
		r: &backend::Renderer,
		times: Times,
		before: usize,
	) {
		let (from, ray_from) = self.laid.last().map_or((0, 0), |l| (l.end, l.rays));
		// A previous direct write left no CPU copy of the prefix.
		if self.indices.len() < from || self.rays.len() < ray_from {
			self.laid.clear();
		}
		let keep = self.laid.len();
		{
			let _picture = times.span("cast_picture");
			self.indices.truncate(if keep == 0 { 0 } else { from });
			self.rays.truncate(if keep == 0 { 0 } else { ray_from });
			for &slot in &self.live[keep..] {
				let e = &self.slots[&slot];
				self.indices.extend_from_slice(&e.indices);
				if !times.active() && r.ray_indices.is_some() {
					append_rays(&mut self.rays, &e.indices, &e.hair);
				}
				self.laid.push(Laid {
					slot,
					stamp: e.stamp,
					end: self.indices.len(),
					rays: self.rays.len(),
				});
			}
		}
		if from < self.indices.len() {
			times.write(
				q,
				r.skin_indices.as_ref().unwrap(),
				(self.base_i as usize + from) as u64 * 4,
				bytemuck::cast_slice(&self.indices[from..]),
			);
		}
		if let Some(list) = &r.ray_indices {
			let rays = times.span("cast_rays");
			// Time each stream once, without a clock read for each body.
			if times.active() {
				for l in &mut self.laid[keep..] {
					let e = &self.slots[&l.slot];
					append_rays(&mut self.rays, &e.indices, &e.hair);
					l.rays = self.rays.len();
				}
			}
			let used = self.rays.len();
			self.rays.resize(used.max(before), 0);
			drop(rays);
			if ray_from < self.rays.len() {
				times.write(
					q,
					list,
					(self.base_i as usize + ray_from) as u64 * 4,
					bytemuck::cast_slice(&self.rays[ray_from..]),
				);
			}
			self.rays.truncate(used);
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn reorder_replacement_and_shrink_stop_at_the_last_matching_body() {
		let old = [
			Laid {
				slot: 2,
				stamp: 4,
				end: 9,
				rays: 3,
			},
			Laid {
				slot: 1,
				stamp: 5,
				end: 12,
				rays: 6,
			},
			Laid {
				slot: 3,
				stamp: 6,
				end: 15,
				rays: 6,
			},
		];
		let stamp = |s: usize| [0, 5, 4, 6][s];
		assert_eq!(prefix(&old, &[2, 1, 3], stamp), 3);
		assert_eq!(prefix(&old, &[2, 3, 1], stamp), 1);
		assert_eq!(
			prefix(&old, &[2, 1, 3], |s| if s == 1 { 7 } else { stamp(s) }),
			1
		);
		assert_eq!(prefix(&old, &[2, 1], stamp), 2);
		assert_eq!(prefix(&old, &[], stamp), 0);
	}
}
