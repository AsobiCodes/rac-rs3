//! Write only the suffix after the last matching body.
use super::{Crowd, Laid, Times, backend};
use std::num::NonZeroU64;

impl Crowd {
	pub(super) fn write_views(
		&mut self,
		q: &wgpu::Queue,
		r: &backend::Renderer,
		times: Times,
		before: usize,
	) -> Option<()> {
		let keep = self.laid.len();
		let (from, ray_from) = self.laid.last().map_or((0, 0), |l| (l.end, l.rays));
		let (mut end, mut rays) = (from, ray_from);
		let suffix = &self.live[keep..];
		{
			let _picture = times.span("cast_picture");
			for &slot in suffix {
				let e = &self.slots[&slot];
				end += e.indices.len();
				if r.ray_indices.is_some() {
					rays += e.indices.len().checked_sub(3 * e.hair.len())?;
				}
				self.laid.push(Laid {
					slot,
					stamp: e.stamp,
					end,
					rays,
				});
			}
		}
		let base = self.base_i as usize;
		if end > from {
			write(
				q,
				r.skin_indices.as_ref()?,
				base + from,
				end - from,
				times,
				|dst| {
					let _picture = times.span("cast_picture");
					picture(dst, suffix.iter().map(|s| self.slots[s].indices.as_slice()));
				},
			)?;
		}
		if let Some(b) = &r.ray_indices {
			let count = rays.max(before) - ray_from;
			if count > 0 {
				write(q, b, base + ray_from, count, times, |dst| {
					let _rays = times.span("cast_rays");
					let entries = suffix.iter().map(|s| {
						let e = &self.slots[s];
						(e.indices.as_slice(), e.hair.as_slice())
					});
					ray_list(dst, entries, rays - ray_from);
				})?;
			}
		}
		Some(())
	}
}

pub(super) fn write(
	q: &wgpu::Queue,
	buffer: &wgpu::Buffer,
	first: usize,
	count: usize,
	times: Times,
	fill: impl FnOnce(wgpu::WriteOnly<'_, [u8]>),
) -> Option<()> {
	let size = NonZeroU64::new(count as u64 * 4)?;
	let mut view = {
		let _queue = times.span("cast_queue");
		q.write_buffer_with(buffer, first as u64 * 4, size)?
	};
	fill(view.slice(..));
	let _queue = times.span("cast_queue");
	drop(view);
	Some(())
}

pub(super) fn picture<'a>(mut dst: wgpu::WriteOnly<'_, [u8]>, entries: impl Iterator<Item = &'a [u32]>) {
	for indices in entries {
		let (mut body, tail) = dst.split_at(indices.len() * 4);
		body.copy_from_slice(bytemuck::cast_slice(indices));
		dst = tail;
	}
	assert!(dst.is_empty());
}

pub(super) fn ray_list<'a>(
	dst: wgpu::WriteOnly<'_, [u8]>,
	entries: impl Iterator<Item = (&'a [u32], &'a [u32])>,
	used: usize,
) {
	let (mut out, mut unused) = dst.split_at(used * 4);
	for (indices, hair) in entries {
		let mut at = 0;
		for &t in hair {
			let skip = t as usize * 3;
			if skip != at {
				let (mut part, tail) = out.split_at((skip - at) * 4);
				part.copy_from_slice(bytemuck::cast_slice(&indices[at..skip]));
				out = tail;
			}
			at = skip + 3;
		}
		let (mut part, tail) = out.split_at((indices.len() - at) * 4);
		part.copy_from_slice(bytemuck::cast_slice(&indices[at..]));
		out = tail;
	}
	assert!(out.is_empty());
	unused.fill(0);
}

#[cfg(test)]
mod tests {
	use super::*;
	use wgpu::WriteOnly;

	#[test]
	fn picture_keeps_opaque_material_runs_then_sorted_fades() {
		let opaque = [9u32, 4, 5, 6, 8, 7];
		let fade_a = [31u32, 32, 33];
		let fade_b = [11u32, 12, 13];
		let mut out = [42u32; 15];
		let dst = WriteOnly::from_mut(bytemuck::cast_slice_mut(&mut out[3..]));
		picture(dst, [&opaque[..], &fade_a[..], &fade_b[..]].into_iter());
		assert_eq!(out, [42, 42, 42, 9, 4, 5, 6, 8, 7, 31, 32, 33, 11, 12, 13]);
	}

	#[test]
	fn every_hair_mask_matches_the_buffered_list() {
		let indices: Vec<u32> = (1..=24).collect();
		for mask in 0..256 {
			let hair: Vec<u32> = (0..8).filter(|&t| mask & (1 << t) != 0).collect();
			let mut expected = Vec::new();
			super::super::append_rays(&mut expected, &indices, &hair);
			let used = expected.len();
			expected.resize(indices.len(), 0);
			let mut out = [u32::MAX; 24];
			let dst = WriteOnly::from_mut(bytemuck::cast_slice_mut(&mut out));
			ray_list(
				dst,
				std::iter::once((indices.as_slice(), hair.as_slice())),
				used,
			);
			assert_eq!(out.as_slice(), expected.as_slice());
		}
	}

	#[test]
	fn hair_is_local_to_each_body_and_old_tail_is_zero() {
		let a = [1u32, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
		let b = [31u32, 32, 33, 34, 35, 36];
		let mut out = [42u32; 15];
		let dst = WriteOnly::from_mut(bytemuck::cast_slice_mut(&mut out[3..]));
		ray_list(
			dst,
			[(&a[..], &[0, 2, 3][..]), (&b[..], &[1][..])].into_iter(),
			6,
		);
		assert_eq!(out, [42, 42, 42, 4, 5, 6, 31, 32, 33, 0, 0, 0, 0, 0, 0]);
		ray_list(
			WriteOnly::from_mut(bytemuck::cast_slice_mut(&mut out)),
			std::iter::empty(),
			0,
		);
		assert_eq!(out, [0; 15]);
	}
}
