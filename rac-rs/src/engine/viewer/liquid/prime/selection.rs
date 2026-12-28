//! Cache the face decision alone. A new slot still chooses the live joint,
//! textures and descriptor, and constructs its own immutable face lookup.
use super::super::{Dress, Fill, KEY_MASK, Texture, WORN, body_page};
use crate::viewer::{gpu::pixels, profile, studio::snapshot::Live};
use rac_formats::mobies::MobyClass;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, Weak};

const LIMIT: usize = 4;
const MAX_INPUT: usize = 2 << 20;
type Face = (u32, [u32; 3]);
static WINDOWS: Mutex<VecDeque<Arc<Selection>>> = Mutex::new(VecDeque::new());

struct Selection {
	epoch: pixels::Epoch,
	name: (u32, u64),
	dress: &'static Dress,
	class: Weak<MobyClass>,
	xyz: Box<[[f32; 3]]>,
	uv: Box<[[f32; 2]]>,
	faces: Box<[Face]>,
	pages: Vec<(u32, Option<Weak<Texture>>)>,
	fill: Fill,
	indices: Box<[u32]>,
}

impl Selection {
	fn matches(&self, a: &Live<'_>) -> bool {
		let m = &a.class.mesh;
		if self.class.as_ptr() != Arc::as_ptr(a.class) &&
			(bytemuck::cast_slice::<_, u8>(self.xyz.as_ref()) != bytemuck::cast_slice::<_, u8>(&m.positions)
			|| bytemuck::cast_slice::<_, u8>(self.uv.as_ref()) != bytemuck::cast_slice::<_, u8>(&m.uvs)
			|| self.faces.as_ref() != m.faces.as_slice()) {
			return false;
		}
		self.pages.iter().all(|(key, prior)| match (prior, a.textures.get(key)) {
			(None, None) => true,
			(Some(old), Some(t)) => std::ptr::eq(old.as_ptr(), t),
			_ => false,
		})
	}

	fn save(a: &Live<'_>, epoch: pixels::Epoch, dress: &'static Dress, fill: Fill, indices: &[u32]) {
		let m = &a.class.mesh;
		if indices.len() > 2048 || m.positions.len() * 12 + m.uvs.len() * 8 + m.faces.len() * 16 > MAX_INPUT {
			return;
		}
		// lit() requires ALL three page coordinates. Fixed-finish keys
		// cannot influence the result, even if they animate independently.
		let mut pages = Vec::new();
		for &(material, face) in &m.faces {
			let key = material & KEY_MASK;
			if pages.iter().any(|&(k, _)| k == key) || !body_page::face_on_page(&m.uvs, face) { continue; }
			if pages.len() == 16 { return; }
			pages.push((key, a.textures.handle(&key).map(|t| Arc::downgrade(&t))));
		}
		let item = Arc::new(Self {
			epoch, name: (a.class_id, a.id), dress, class: Arc::downgrade(a.class),
			xyz: m.positions.as_slice().into(), uv: m.uvs.as_slice().into(),
			faces: m.faces.as_slice().into(), pages, fill, indices: indices.into(),
		});
		if let Ok(mut cache) = WINDOWS.try_lock() {
			cache.retain(|e| e.epoch == epoch && e.name != item.name);
			if cache.len() >= LIMIT { cache.pop_front(); }
			cache.push_back(item);
		}
	}
}

pub(in crate::viewer) fn marked(a: &Live<'_>) -> Option<(Fill, Vec<u32>)> {
	let name = (a.class_id, a.id);
	let epoch = pixels::epoch();
	let list = *WORN.read().ok()?;
	let dress = list.iter().find(|d| d.fits(name.0, name.1))?;
	let prior = WINDOWS.try_lock().ok().and_then(|cache| cache.iter().find(|e|
		e.name == name && e.epoch == epoch && std::ptr::eq(e.dress, dress)).cloned());
	if let Some(old) = prior && old.matches(a) {
		let _hit = profile::span("rim_window_hit");
		return Some((old.fill, old.indices.to_vec()));
	}
	let m = &a.class.mesh;
	let mut indices = Vec::new();
	let fill = Fill::find_dressed(*dress, name, &m.positions, &m.uvs, &m.faces, a.textures, Some(&mut indices))?;
	if pixels::epoch() == epoch && WORN.read().is_ok_and(|w| std::ptr::eq(*w, list)) {
		Selection::save(a, epoch, dress, fill, &indices);
	}
	Some((fill, indices))
}
