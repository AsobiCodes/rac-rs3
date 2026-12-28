//! New joint matrices for an uploaded subject, and how much room its shape needs on the turntable.
use super::Subject;
use crate::{fmv::present::QueueWrites, ui::orbit::live::Step};
use rayon::prelude::*;
use rac_formats::anim::skin_vertex;

impl Subject {
	pub(crate) fn move_to(&mut self, q: &dyn QueueWrites, steps: &[Step]) {
		let (centre, radius) = (self.centre, self.radius);
		let mut moved = false;
		if crate::portrait::enabled() {
			self.portrait_step = steps.first().filter(|(b, _)| {
				b.first == 0 && b.positions.len() <= self.verts.len()
					&& b.normals.len() == b.positions.len() && b.skin.len() == b.positions.len()
			}).cloned();
		}
		for (b, mats) in steps {
			let n = b.positions.len();
			let Some(to) = self.verts.get_mut(b.first..b.first + n) else { continue };
			if b.normals.len() != n || b.skin.len() != n {
				continue;
			}
			moved = true;
			to.par_iter_mut().enumerate().with_min_len(4096).for_each(|(i, v)| {
				let (p, m) = skin_vertex(&b.positions[i], &b.normals[i], &b.skin[i], mats, b.unit);
				let [x, y, z] = [0, 1, 2].map(|j| (p[j] * b.scale + b.shift[j] - centre[j]) / radius);
				v[..6].copy_from_slice(&[x, z, -y, m[0], m[2], -m[1]]);
			});
		}
		if moved {
			q.write_buffer(&self.vertices, 0, bytemuck::cast_slice(&self.verts));
		}
	}
}

/// How far a model can grow so that it fills the same frame as every other one, whatever its points and units: from its widest turn and
/// its height, both in bounding radii. Long thin things stop at the frame's edge.
pub(super) fn fill(verts: &[[f32; 12]], used: &[u32]) -> f32 {
	// Only points of a face: detailed models keep loose ones of the original.
	let points = || used.iter().filter_map(|i| verts.get(*i as usize));
	let wide = points().map(|v| v[0].hypot(v[2])).fold(0_f32, f32::max);
	let high = points().map(|v| v[1].abs()).fold(0_f32, f32::max);
	(1. / wide.max(high * 1.05).max(0.5)).max(1.)
}
