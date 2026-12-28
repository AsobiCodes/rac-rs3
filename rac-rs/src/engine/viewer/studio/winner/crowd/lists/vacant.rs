//! Packing live palettes can leave a copy at the old address.
use super::Crowd;

impl Crowd {
	pub(in crate::viewer::studio::winner) fn clear_vacated(&self, rows: &mut [[f32; 20]]) {
		if !self.dirty {
			return;
		}
		// Keep poses for the motion pass even if the picture filter rejects a slot.
		let spans = self.live.iter().map(|s| {
			let e = &self.slots[s];
			(e.first - self.base_j, e.len)
		});
		clear(&mut rows[self.base_j..], spans);
	}
}

fn clear(rows: &mut [[f32; 20]], spans: impl Iterator<Item = (usize, usize)>) {
	let mut used = [false; 32768];
	let Some(used) = used.get_mut(..rows.len()) else {
		return;
	};
	for (first, len) in spans {
		let Some(range) = used.get_mut(first..first + len) else {
			return;
		};
		range.fill(true);
	}
	for (row, &live) in rows.iter_mut().zip(used.iter()) {
		if !live {
			*row = [0.; 20];
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn moved_rows_leave_no_duplicate_in_the_gaps() {
		let mut rows = [[1.; 20]; 6];
		clear(&mut rows, [(3, 1), (0, 2)].into_iter());
		assert_eq!(rows.map(|r| r[19]), [1., 1., 0., 1., 0., 0.]);
	}
}
