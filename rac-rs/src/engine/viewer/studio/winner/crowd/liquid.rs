//! A weapon's window with a liquid behind it (viewer/liquid.rs) in the second renderer: its faces get a page record of their own (style
//! `body_page::LIQUID`), the corner's tint carries the place in the liquid, the record how the weapon is turned in this picture.
use super::{Crowd, backend, paged};
use crate::viewer::liquid::{self, Fill, frame};
use crate::viewer::studio::snapshot::Live;
use rac_formats::mobies::{KEY_MASK, MobyClass};
use std::sync::{Arc, Weak};

/// Only accepted face indices survive preparation. The bitset is a quick
/// negative test, never a positive match. No pixels or mesh data are retained.
struct Faces {
	mesh: Weak<MobyClass>,
	ordered: Box<[u32]>,
	sorted: Box<[u32]>,
	first: [u64; 128],
}

impl Faces {
	fn new(a: &Live<'_>, indices: Vec<u32>) -> Option<Arc<Self>> {
		// At most 17 KiB of indices and bits per distinct live window.
		if indices.len() > 2048 { return None; }
		let mesh = &a.class.mesh;
		let mut first = [0u64; 128];
		let mut sorted = indices.clone();
		let vertex = |i: u32| mesh.faces[i as usize].1[0] as usize;
		sorted.sort_unstable_by_key(|&i| vertex(i));
		for &i in &indices {
			let v = vertex(i);
			first[(v / 64) % 128] |= 1u64 << (v % 64);
		}
		Some(Arc::new(Self { mesh: Arc::downgrade(a.class), ordered: indices.into_boxed_slice(), sorted: sorted.into_boxed_slice(), first }))
	}

	fn contains(&self, a: &Live<'_>, key: u32, face: [u32; 3]) -> bool {
		let v = face[0] as usize;
		if self.first[(v / 64) % self.first.len()] & (1u64 << (v % 64)) == 0 { return false; }
		let faces = &a.class.mesh.faces;
		let start = self.sorted.partition_point(|&i| faces[i as usize].1[0] < face[0]);
		self.sorted[start..].iter().map(|&i| &faces[i as usize]).take_while(|(_, f)| f[0] == face[0])
			.any(|&(k, f)| (k & KEY_MASK) == (key & KEY_MASK) && f == face)
	}
}

/// Records of the companion layers end below this; the look's number stands above (host26_40/liquid.wgsl).
const LOOKS: f32 = 2048.;

#[derive(Clone)]
pub(super) struct Window {
	fill: Fill,
	faces: Option<Arc<Faces>>,
	source: Weak<rac_formats::level::Texture>,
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
		let fast = (4096..=131072).contains(&m.faces.len()) && crate::viewer::bgpool::local_frame_threads() >= 2
			&& crate::devtune::f32("rim_fast", 0.) > 0.5;
		let _span = crate::viewer::profile::span("cast_window");
		let (fill, selected) = if fast && crate::devtune::f32("rim_prime", 0.) > 0.5 {
			liquid::marked(a)?
		} else {
			let mut selected = Vec::new();
			let fill = Fill::find_marked((a.class_id, a.id), &m.positions, &m.uvs, &m.faces, a.textures, fast.then_some(&mut selected))?;
			(fill, selected)
		};
		let faces = if fast { Faces::new(a, selected) } else { None };
		Some(Self { fill, faces, source: Weak::new(), page: 0, data: 0, joint: 0 })
	}

	pub fn takes(&self, a: &Live<'_>, key: u32, face: [u32; 3]) -> bool {
		let m = &a.class.mesh;
		// This call happens only in the pack loop using the same immutable
		// Live as find. A saved bind skips the pack loop entirely.
		if let Some(f) = &self.faces && f.mesh.as_ptr() == Arc::as_ptr(a.class) {
			return f.contains(a, key, face);
		}
		let ok = |i: &u32| (*i as usize) < m.positions.len().min(m.uvs.len());
		face.iter().all(ok) && a.textures.get(&(key & KEY_MASK)).is_some_and(|t| self.fill.takes(t, face.map(|i| m.uvs[i as usize]), face.map(|i| frame(m.positions[i as usize]))))
	}

	pub fn corner(&mut self, a: &Live<'_>, i: usize, page: u32, key: u32) -> f32 {
		if self.page == 0 {
			let skin = a.class.skin.get(i).filter(|_| a.pose.is_some());
			self.joint = skin.map_or(0, |s| (0..3).max_by(|&x, &y| s.weights[x].total_cmp(&s.weights[y])).map_or(0, |k| s.joints[k] as usize));
			(self.page, self.data) = (page, key | paged::DATA);
			if self.faces.is_some() && let Some(t) = a.textures.handle(&key) {
				self.source = Arc::downgrade(&t);
			}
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
		let _rim = crate::viewer::profile::span("cast_rim");
		let m = &a.class.mesh;
		// An old bind may be installed again. Only reuse the face list for
		// the original texture allocation and class (both held weakly).
		let selected = w.faces.as_ref().filter(|f| f.mesh.as_ptr() == Arc::as_ptr(a.class)
			&& std::ptr::eq(w.source.as_ptr(), t)).map(|f| &f.ordered[..]);
		if crate::devtune::f32("cast_patch", 0.) > 0.5
			&& let Some(levels) = w.fill.bank_rim(&m.positions, &m.uvs, &m.faces, t, key, selected)
		{
			let _upload = crate::viewer::profile::span("cast_rim_write");
			if super::super::pages::upload_levels(q, &r.bank1, layer, &levels).is_none() {
				eprintln!("liquid: layer {layer}: bank1 layer out of range");
			}
			return;
		}
		let Some([_, mut low]) = paged::halves(t) else { return };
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
