//! [P85 BODY-MAT] The page places of a body with a companion page (`studio/body_page.rs`) in the second renderer: colour and companion take
//! one layer each of the 512 bank, the page record names both. Same bank, same record, no new binding.
use super::{Crowd, backend};
use super::super::pages::early;
use crate::viewer::studio::body_page::{FIGURE, TAG, face_on_page, paged};
use rac_formats::{level::Texture, mesh::Mesh};

/// Key of the companion's layer beside the colour's in `layers` (texture keys have 24 bits).
pub(super) const DATA: u32 = 1 << 31;

/// None: the mesh has no such page, nothing changes. Else the style of this face: on the page TAG (weapon, gadget) or FIGURE (character: `figure` = the mesh has a figure label), `old` for a fixed finish of a figure,
/// 39 for one of the equipment table (`insert` takes a body as equipment only when ALL its places are fixed finishes).
pub(super) fn style(on: bool, mesh: &Mesh, face: [u32; 3], figure: bool, old: u32) -> u32 {
	if !on {
		old
	} else if face_on_page(&mesh.uvs, face) {
		if figure { FIGURE } else { TAG }
	} else if figure {
		old
	} else {
		39
	}
}

pub(super) fn has(mesh: &Mesh) -> bool {
	paged(&mesh.uvs)
}

/// Colour and companion. The companion's alpha is halved because `pages::upload` doubles it once more.
pub(in crate::viewer::studio::winner) fn halves(t: &Texture) -> Option<[Texture; 2]> {
	let n = t.w * t.w;
	if t.w == 0 || t.h != 2 * t.w || t.rgba.len() != 2 * n {
		return None;
	}
	let half = |r: std::ops::Range<usize>, a: u8| Texture { w: t.w, h: t.w, rgba: t.rgba[r].iter().map(|p| [p[0], p[1], p[2], p[3] / a]).collect() };
	Some([half(0..n, 1), half(n..2 * n, 2)])
}

impl Crowd {
	pub(super) fn paged_material(&mut self, key: u32, tag: u32, t: &Texture, r: &mut backend::Renderer, q: &crate::viewer::GatedQueue) -> Result<u32, &'static str> {
		if let Some(&v) = self.pages.get(&(key, tag + 1)) {
			return Ok(v);
		}
		let two = match (self.layers.get(&key), self.layers.get(&(key | DATA))) {
			(Some(&a), Some(&b)) => [a, b],
			_ => {
				let ready = early::take(key, true, t).filter(|v| v.len() == 2)
					.or_else(|| early::on_demand(t).map(Vec::from));
				let two = if ready.is_some() { None } else { Some(halves(t).ok_or("companion page")?) };
				let a = self.take_layer().ok_or("material layer capacity")?;
				// Entered at once: a place is only free as long as it stands nowhere.
				let Some(b) = self.take_after(key, a) else { return Err("material layer capacity") };
				for (k, layer) in [a, b].into_iter().enumerate() {
					let done = match (&ready, &two) {
						(Some(v), _) => super::super::pages::upload_levels(q, &r.bank1, layer, &v[k]).ok_or("bank1 upload failed"),
						(_, Some(two)) => Self::upload_layer(q, r, layer, &two[k]),
						_ => Err("companion page"),
					};
					if let Err(why) = done {
						self.layers.remove(&key);
						[a, b].map(|l| self.give_layer(l));
						return Err(why);
					}
				}
				self.layers.insert(key | DATA, b);
				[a, b]
			}
		};
		let page = match self.old_page(false) {
			Some(p) => p,
			None => {
				let index = self.pages.len() as u32 + self.extra_descriptors;
				if index + u32::from(self.general) >= self.page_slots {
					return Err("material descriptor capacity");
				}
				self.first_page + index
			}
		};
		if !r.set_page_flags(page, 0x1080 | tag << 16) {
			return Err("actor page rejected");
		}
		let record = [1f32, two[0] as f32, 3., -(8192. + two[1] as f32), 1., 1., 1., 0.];
		q.write_buffer(&r.pages, u64::from(page) * 32, bytemuck::cast_slice(&record));
		self.pages.insert((key, tag + 1), page);
		Ok(page)
	}

	/// The second place of a picture whose first is `a`; without one the first goes back.
	fn take_after(&mut self, key: u32, a: u32) -> Option<u32> {
		self.layers.insert(key, a);
		let b = self.take_layer();
		if b.is_none() {
			self.layers.remove(&key);
			self.give_layer(a);
		}
		b
	}

	/// A texture that has changed. False: it is not one of these.
	pub(super) fn paged_refresh(&self, q: &crate::viewer::GatedQueue, r: &backend::Renderer, key: u32, t: &Texture) -> bool {
		let (Some(&a), Some(&b)) = (self.layers.get(&key), self.layers.get(&(key | DATA))) else { return false };
		self.new_page.set(true);
		if let Some(planes) = early::on_demand(t) {
			for (layer, levels) in [a, b].into_iter().zip(planes) {
				if super::super::pages::upload_levels(q, &r.bank1, layer, &levels).is_none() {
					eprintln!("winner refresh: key={key:08x} layer={layer} companion page, reason=bank1 layer out of range");
				}
			}
			return true;
		}
		match halves(t) {
			Some(two) => {
				for (layer, half) in [a, b].into_iter().zip(&two) {
					if let Err(why) = Self::upload_layer(q, r, layer, half) {
						eprintln!("winner refresh: key={key:08x} layer={layer} companion page, reason={why}");
					}
				}
			}
			None => eprintln!("winner refresh: key={key:08x} no companion page in {}x{}", t.w, t.h),
		}
		true
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_texture_is_cut_in_colour_and_companion() {
		let t = Texture { w: 1, h: 2, rgba: vec![[1, 2, 3, 255], [4, 5, 6, 128]] };
		let [c, d] = halves(&t).unwrap();
		assert_eq!((c.rgba, d.rgba), (vec![[1, 2, 3, 255]], vec![[4, 5, 6, 64]]));
		assert!(halves(&Texture { w: 2, h: 2, rgba: vec![[0; 4]; 4] }).is_none());
	}
}
