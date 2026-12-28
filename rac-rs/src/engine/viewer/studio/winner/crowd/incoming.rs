//! A room page is usable only by an exact, untyped material.
use super::{Arc, Crowd, HashSet, MobyClass, paged};
use crate::viewer::studio::body_page;
use rac_formats::mobies::KEY_MASK;

impl Crowd {
	pub(in crate::viewer::studio::winner) fn incoming<'a>(&self, bodies: impl Iterator<Item = (usize, &'a Arc<MobyClass>, u64)>) -> Vec<(u32, bool)> {
		let mut seen = HashSet::new();
		let mut pages = Vec::new();
		for (slot, class, id) in bodies {
			let at = Arc::as_ptr(class);
			if self.slots.get(&slot).is_some_and(|s| s.mesh.as_ptr() == at) || !seen.insert(at) {
				continue;
			}
			let mesh = &class.mesh;
			let own = paged::has(mesh);
			let private = own
				|| !class.skin.is_empty()
				|| !class.metal.is_empty()
				|| class.colour_start < mesh.positions.len()
				|| crate::viewer::studio::approved(id)
				|| mesh.uvs.first().is_some_and(|uv| uv[0] > 1000.);
			let mut last = None;
			for &(m, face) in &mesh.faces {
				let key = m & KEY_MASK;
				let pair = own && body_page::face_on_page(&mesh.uvs, face);
				if last == Some((m, pair)) {
					continue;
				}
				last = Some((m, pair));
				if (private || m != key || !self.source_pages.contains_key(&key))
					&& (!self.layers.contains_key(&key) || (pair && !self.layers.contains_key(&(key | paged::DATA))))
				{
					pages.push((key, pair));
				}
			}
		}
		pages.sort_unstable();
		pages.dedup();
		pages
	}
}
