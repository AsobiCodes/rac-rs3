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
	pub(super) fn give_paged(&mut self, set: Set, mesh: &mut Mesh, gs: &HashMap<u32, u64>, level: &impl Fn(u32) -> Option<Texture>, tex: &mut rac_engine::viewer::gpu::plan64::Images) -> bool {
		let Set::Body(id) = set else { return false };
		if !body_mat::has(id) {
			return false;
		}
		let quick = super::quick::on();
		let planned = quick && rac_engine::devtune::f32("paint_live", 0.) > 0.5;
		let mut before = None;
		let mut placement = None;
		if planned {
			placement = body_page::planned(mesh);
			if placement.is_none() {
				body_mat::refuse(id);
				return false;
			}
		} else {
			before = Some(mesh.uvs.clone());
			if !body_page::place(mesh) {
				body_mat::refuse(id);
				return false;
			}
		}
		if quick {
			// Gather in first-use order. As on the old path a miss restores
			// every UV and leaves every face untouched, retaining page requests.
			let mut own = super::quick::Remap::default();
			let mut mapped = Vec::with_capacity(mesh.faces.len());
			for (i, &(material, face)) in mesh.faces.iter().enumerate() {
				if !placement.as_ref().map_or_else(|| body_page::face_on_page(&mesh.uvs, face), |(_, flags)| flags[i]) {
					mapped.push(material);
					continue;
				}
				let k = material & KEY_MASK;
				let Some(n) = own.get(k, || self.key_of(set, k, gs, level, tex)) else {
					eprintln!("studio: body {id:016x}: no page of its own for the texture {k:#x}");
					if let Some(old) = before { mesh.uvs = old; }
					return true;
				};
				mapped.push(material & 3 << 24 | n);
			}
			if let Some((uvs, _)) = placement { mesh.uvs = uvs; }
			for (f, material) in mesh.faces.iter_mut().zip(mapped) { f.0 = material; }
			return true;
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
				if let Some(old) = before { mesh.uvs = old; }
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
