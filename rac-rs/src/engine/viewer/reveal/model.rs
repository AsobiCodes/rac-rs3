//! [b71 A] A pack hands its weapon model to the reveal: the model joins the scene's preview set with its vertices and faces kept
//! (the reveal re-projects them every frame and cuts them into sections). Its key space is apart from the item turntables'.
use super::super::*;

/// Key bit of a reveal model (an item turntable of the same class keeps its own preview, without kept vertices).
pub const REVEAL: u32 = 0x4000_0000;

impl Gpu {
	/// The reveal model of `class`, built once per scene from `load` (None = no scene or no usable model). The scene owns the
	/// buffers and drops them on unload; the next call after a new scene builds the model again. Texture keys must be unique in
	/// the scene, as for `ensure_item_preview`.
	pub fn ensure_reveal_model(&mut self, class: u16, load: impl FnOnce() -> Option<(Mesh, HashMap<u32, Texture>)>) -> Option<u32> {
		let id = REVEAL | u32::from(class);
		let scene = self.scene.as_ref()?;
		if scene.previews.contains_key(&id) && scene.preview_models.contains_key(&id) {
			return Some(id);
		}
		let (mesh, textures) = load()?;
		if mesh.positions.is_empty() || mesh.faces.is_empty() {
			return None;
		}
		let mut keys: Vec<_> = mesh.faces.iter().map(|f| f.0 & crate::mobies::SLOT_MASK).collect();
		keys.sort_unstable();
		keys.dedup();
		self.add_texture_slots(&keys, &textures);
		let mut slots = self.scene.as_ref()?.tex_slots.clone();
		let mut bind = Vec::new();
		let (batch, lo, hi, mut verts) = self.batch(&[&mesh], None, false, &textures, &mut bind, &mut slots);
		if !bind.is_empty() {
			return None;
		}
		let centre = [0, 1, 2].map(|i| (lo[i] + hi[i]) * 0.5);
		let radius = (0..3).map(|i| (hi[i] - lo[i]).powi(2)).sum::<f32>().sqrt() * 0.5;
		if !radius.is_finite() || radius <= 0.0 {
			return None;
		}
		for v in &mut verts {
			v.colour[3] = 0.0;
			v.light = Gpu::pack_light([0.25; 3], crate::viewer::lights::MENU_LIGHT_SLOT, crate::viewer::lights::MENU_LIGHT_SLOT, 0.0);
		}
		self.queue.write_buffer(&batch.vbuf, 0, bytemuck::cast_slice(&verts));
		let scene = self.scene.as_mut()?;
		scene.preview_triangles.insert(id, mesh.faces.iter().map(|(_, f)| *f).collect());
		scene.preview_models.insert(id, verts);
		scene.previews.insert(id, (batch, centre, radius));
		Some(id)
	}
}
