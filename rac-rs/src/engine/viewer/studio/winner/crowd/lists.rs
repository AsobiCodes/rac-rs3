//! The triangle lists of the live bodies on the card: one after the other in the order of `live`, for the picture and (without hair) for the rays.
//! The bodies before the first one that is new or changed lie where they lay: only what stands behind them is written again.
//! RAC_TUNE cast_tail=0: everything.
use super::{Crowd, backend};

/// A body as it lies in the lists: `stamp` = this very filling of the entry, then where its triangles end in both lists.
pub(super) struct Laid {
	slot: usize,
	stamp: u64,
	end: usize,
	rays: usize,
}

impl Crowd {
	pub(super) fn next_stamp(&mut self) -> u64 {
		self.stamps += 1;
		self.stamps
	}

	pub(super) fn write_lists(&mut self, q: &wgpu::Queue, r: &backend::Renderer) {
		let keep = if crate::devtune::f32("cast_tail", 1.) > 0.5 {
			self.laid.iter().zip(&self.live).take_while(|&(l, slot)| l.slot == *slot && l.stamp == self.slots[slot].stamp).count()
		} else {
			0
		};
		self.laid.truncate(keep);
		let (from, ray_from) = self.laid.last().map_or((0, 0), |l| (l.end, l.rays));
		let before = self.rays.len();
		self.indices.truncate(from);
		self.rays.truncate(ray_from);
		for slot in &self.live[keep..] {
			let e = &self.slots[slot];
			self.indices.extend_from_slice(&e.indices);
			if r.ray_indices.is_some() {
				let mut at = 0;
				for &t in &e.hair {
					let hair = t as usize * 3;
					self.rays.extend_from_slice(&e.indices[at..hair]);
					at = hair + 3;
				}
				self.rays.extend_from_slice(&e.indices[at..]);
			}
			self.laid.push(Laid { slot: *slot, stamp: e.stamp, end: self.indices.len(), rays: self.rays.len() });
		}
		if from < self.indices.len() {
			q.write_buffer(r.skin_indices.as_ref().unwrap(), (self.base_i as usize + from) as u64 * 4, bytemuck::cast_slice(&self.indices[from..]));
		}
		if let Some(list) = &r.ray_indices {
			// Behind its end, what was there before becomes empty triangles.
			let used = self.rays.len();
			self.rays.resize(used.max(before), 0);
			if ray_from < self.rays.len() {
				q.write_buffer(list, (self.base_i as usize + ray_from) as u64 * 4, bytemuck::cast_slice(&self.rays[ray_from..]));
			}
			self.rays.truncate(used);
		}
	}
}
