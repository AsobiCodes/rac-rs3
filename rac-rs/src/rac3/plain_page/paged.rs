//! [P85 BODY-MAT] `Plain::give` for a body whose pages have companion pages (metal, roughness, glow, relief; engine `texpack/body_mat.rs`).
use super::{Plain, Set};
use rac_engine::texpack::body_mat;
use rac_engine::viewer::studio::body_page;
use rac_formats::level::Texture;
use rac_formats::mesh::Mesh;
use rac_formats::mobies::KEY_MASK;
use std::collections::HashMap;

impl Plain {
	/// True: done. False: this body has no companion pages (or its mesh does not fit them), the usual way goes on.
	pub(super) fn give_paged(&mut self, set: Set, mesh: &mut Mesh, gs: &HashMap<u32, u64>, level: &impl Fn(u32) -> Option<Texture>, tex: &mut HashMap<u32, Texture>) -> bool {
		let Set::Body(id) = set else { return false };
		if !body_mat::has(id) {
			return false;
		}
		let before = mesh.uvs.clone();
		if !body_page::place(mesh) {
			body_mat::refuse(id);
			return false;
		}
		let mut own: HashMap<u32, u32> = HashMap::new();
		for f in &mesh.faces {
			let k = f.0 & KEY_MASK;
			if own.contains_key(&k) || !body_page::face_on_page(&mesh.uvs, f.1) {
				continue;
			}
			let Some(n) = self.key_of(set, k, gs, level, tex) else {
				// No page of this body for this texture (its name is not known yet, or another one on this map): nothing is moved, as without pages.
				eprintln!("studio: body {id:016x}: no page of its own for the texture {k:#x}");
				mesh.uvs = before;
				return true;
			};
			own.insert(k, n);
		}
		let uvs = &mesh.uvs;
		for f in mesh.faces.iter_mut().filter(|f| body_page::face_on_page(uvs, f.1)) {
			if let Some(n) = own.get(&(f.0 & KEY_MASK)) {
				f.0 = f.0 & 3 << 24 | n; // the cull bits stay; the page repeats, never clamps
			}
		}
		true
	}
}
