//! A weapon's window with a liquid behind it (viewer/liquid.rs) in the second renderer: its faces get a page record of their own (style
//! `body_page::LIQUID`), the corner's tint carries the place in the liquid, the record how the weapon is turned in this picture.
use super::{Crowd, backend, paged};
use crate::viewer::liquid::{self, Fill, frame};
use crate::viewer::studio::snapshot::Live;
use rac_formats::mobies::KEY_MASK;

/// Records of the companion layers end below this; the look's number stands above (host26_40/liquid.wgsl).
const LOOKS: f32 = 2048.;

#[derive(Clone)]
pub(super) struct Window {
	fill: Fill,
	/// The page record; 0 = no corner met yet.
	pub page: u32,
	/// Key of the companion's layer in `layers`.
	pub data: u32,
	joint: usize,
}

impl Window {
	pub fn find(a: &Live<'_>, on_page: bool) -> Option<Self> {
		if !on_page || !liquid::worn(a.class_id, a.id) {
			return None;
		}
		let m = &a.class.mesh;
		let fill = Fill::find((a.class_id, a.id), &m.positions, &m.uvs, &m.faces, a.textures)?;
		Some(Self { fill, page: 0, data: 0, joint: 0 })
	}

	pub fn takes(&self, a: &Live<'_>, key: u32, face: [u32; 3]) -> bool {
		let m = &a.class.mesh;
		let ok = |i: &u32| (*i as usize) < m.positions.len().min(m.uvs.len());
		face.iter().all(ok) && a.textures.get(&(key & KEY_MASK)).is_some_and(|t| self.fill.takes(t, face.map(|i| m.uvs[i as usize]), face.map(|i| frame(m.positions[i as usize]))))
	}

	pub fn corner(&mut self, a: &Live<'_>, i: usize, page: u32, key: u32) -> f32 {
		if self.page == 0 {
			let skin = a.class.skin.get(i).filter(|_| a.pose.is_some());
			self.joint = skin.map_or(0, |s| (0..3).max_by(|&x, &y| s.weights[x].total_cmp(&s.weights[y])).map_or(0, |k| s.joints[k] as usize));
			(self.page, self.data) = (page, key | paged::DATA);
		}
		backend::actor_tint(self.fill.place(frame(a.class.mesh.positions[i])).map(|v| (v.clamp(0., 1.) * 255.).round() as u8))
	}

	/// Every picture: how the weapon is turned, and how long the window is in the world.
	pub fn turn(&self, q: &crate::viewer::GatedQueue, r: &backend::Renderer, rows: &[[f32; 20]], layer: Option<u32>) {
		let (Some(m), Some(layer)) = (rows.get(self.joint), layer) else { return };
		let (turn, stretch) = liquid::turn(&[[m[0], m[1], m[2]], [m[4], m[5], m[6]], [m[8], m[9], m[10]]]);
		let numbers = [-(8192. + layer as f32 + LOOKS * self.fill.look as f32), turn[0], turn[1], turn[2], -(self.fill.size * stretch)];
		q.write_buffer(&r.pages, u64::from(self.page) * 32 + 12, bytemuck::cast_slice(&numbers));
	}
}

impl Crowd {
	/// The window's border goes into the companion's layer (`Fill::rim`); its layer has 512 places a side.
	pub(super) fn rim(&self, w: Option<&Window>, a: &Live<'_>, r: &backend::Renderer, q: &crate::viewer::GatedQueue) {
		let Some(w) = w.filter(|w| w.page != 0) else { return };
		let key = w.data & !paged::DATA;
		let (Some(t), Some(&layer)) = (a.textures.get(&key), self.layers.get(&w.data)) else { return };
		let Some([_, mut low]) = paged::halves(t) else { return };
		let m = &a.class.mesh;
		w.fill.rim(&m.positions, &m.uvs, &m.faces, t, key, &mut low.rgba, low.w, low.w / 512);
		if let Err(why) = Self::upload_layer(q, r, layer, &low) {
			eprintln!("liquid: layer {layer}: {why}");
		}
	}

	/// A body's page has come: a weapon that was put in before it is put in again.
	pub(super) fn look_again(&mut self) {
		if self.new_page.take() {
			for e in self.slots.values_mut().filter(|e| e.wants) {
				e.mesh = std::sync::Weak::new();
			}
		}
	}
}
