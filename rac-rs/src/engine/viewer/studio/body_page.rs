//! [P85 BODY-MAT] A detailed body whose colour page has a companion page (roughness, metal, glow, relief; `texpack/body_mat.rs`, form of the file:
//! our notes). Both travel as ONE texture, the colour above, the companion below, so every key, slot and pool stays as it is.
//! The page places of such a mesh move to x 44..45, y 0..0.5, which no other mesh uses. That place is the only switch: no shader variant.
//! Fixed finishes (negative y) keep their places. A body without a companion page never comes here.
use rac_formats::level::Texture;
use rac_formats::mesh::Mesh;
use std::collections::HashMap;

/// Left edge of the page places, from the body's label.
pub const AT: f32 = 44.;
/// Style tag of the second renderer (6 bits, 50 to 63 were free).
#[cfg(feature = "scene-winner")]
pub(super) const TAG: u32 = 50;
/// The same page on a figure: weapons and characters get their light on different scales there.
#[cfg(feature = "scene-winner")]
pub(super) const FIGURE: u32 = 51;
/// A lit window of a weapon with a liquid behind it (viewer/liquid.rs): the corner's tint is its place in the liquid.
#[cfg(feature = "scene-winner")]
pub(super) const LIQUID: u32 = 52;
#[cfg(feature = "scene-winner")]
pub(super) fn tagged(style: u32) -> bool {
	style == TAG || style == FIGURE || style == LIQUID
}

/// The label the loaders put on x (`detail.rs install`): figures 1152 + 96 k, equipment 1024, else none.
fn label(u: f32) -> f32 {
	if (1105.0..1775.0).contains(&u) {
		1152. + 96. * ((u - 1152.) / 96.).round()
	} else if (u - 1024.).abs() < 48. {
		1024.
	} else {
		0.
	}
}

/// A fixed finish: no place on a page.
fn chart(v: f32) -> bool {
	v < -9.
}

/// Is this place one that `place` has moved?
pub fn on_page([u, v]: [f32; 2]) -> bool {
	(AT - 0.01..=AT + 1.01).contains(&(u - label(u))) && (-0.01..=0.51).contains(&v)
}

/// Has `place` moved this mesh?
pub fn paged(uvs: &[[f32; 2]]) -> bool {
	uvs.iter().any(|&uv| on_page(uv))
}

/// Where a page place goes; None: it lies outside the page (0..1, equipment also 24..25).
fn moved([u, v]: [f32; 2]) -> Option<[f32; 2]> {
	let l = label(u);
	let x = u - l;
	let x = if x > 20. { x - 24. } else { x };
	((-0.001..=1.001).contains(&x) && (-0.001..=1.001).contains(&v)).then_some([l + AT + x.clamp(0., 1.), v.clamp(0., 1.) * 0.5])
}

/// Moves the page places. False: the mesh stays as it was (a place outside the page, a triangle with a corner on a fixed finish, or no
/// page place at all).
pub fn place(mesh: &mut Mesh) -> bool {
	let mut any = false;
	for (_, f) in &mesh.faces {
		let mut charts = 0;
		for &i in f {
			let Some(&uv) = mesh.uvs.get(i as usize) else { return false };
			if chart(uv[1]) {
				charts += 1;
			} else if moved(uv).is_none() {
				return false;
			}
		}
		if charts != 0 && charts != 3 {
			return false;
		}
		any |= charts == 0;
	}
	if any {
		// Also loose points: `MobyClass` keeps some of the original without a triangle.
		for uv in mesh.uvs.iter_mut().filter(|uv| !chart(uv[1])) {
			if let Some(n) = moved(*uv) {
				*uv = n;
			}
		}
	}
	any
}

/// Prepare a reversible placement. A corner is validated once per vertex,
/// even on a dense mesh. Invalid loose UVs stay untouched as in place().
/// Keep the face test separate from the chart test: a shifted label can
/// change how on_page interprets the first corner.
pub fn planned(mesh: &Mesh) -> Option<(Vec<[f32; 2]>, Vec<bool>)> {
	const FIXED: u8 = 0;
	const PAGE: u8 = 1;
	const INVALID: u8 = 2;
	let mut mapped = Vec::with_capacity(mesh.uvs.len());
	let mut kind = Vec::with_capacity(mesh.uvs.len());
	for &uv in &mesh.uvs {
		let (next, class) = if chart(uv[1]) {
			(uv, FIXED)
		} else if let Some(next) = moved(uv) {
			(next, PAGE)
		} else {
			(uv, INVALID)
		};
		mapped.push(next);
		kind.push(class);
	}
	let mut any = false;
	let mut faces = Vec::with_capacity(mesh.faces.len());
	for &(_, [a, b, c]) in &mesh.faces {
		let k = *kind.get(a as usize)?;
		if k == INVALID || kind.get(b as usize) != Some(&k) || kind.get(c as usize) != Some(&k) {
			return None;
		}
		any |= k == PAGE;
		faces.push(k == PAGE && on_page(mapped[a as usize]));
	}
	any.then_some((mapped, faces))
}

/// Does this face lie on the page?
pub fn face_on_page(uvs: &[[f32; 2]], face: [u32; 3]) -> bool {
	uvs.get(face[0] as usize).is_some_and(|&uv| on_page(uv))
}

/// Shop and level-up scene (`rac3/vendor_model.rs asset`): the body's own page, read at once. `key`: a free texture key.
pub fn wear(id: u64, mesh: &mut Mesh, textures: &mut HashMap<u32, Texture>, key: u32) -> bool {
	use rac_formats::mobies::KEY_MASK;
	let mut keys: Vec<u32> = mesh.faces.iter().filter(|(_, f)| mesh.uvs.get(f[0] as usize).is_some_and(|uv| !chart(uv[1]))).map(|(k, _)| k & KEY_MASK).collect();
	keys.sort_unstable();
	keys.dedup();
	let Some(page) = crate::texpack::body_mat::single(id, keys.len() == 1) else { return false };
	if !place(mesh) {
		return false;
	}
	let uvs = &mesh.uvs;
	for (k, f) in &mut mesh.faces {
		if face_on_page(uvs, *f) {
			*k = *k & 3 << 24 | key & KEY_MASK; // the cull bits stay, the page repeats
		}
	}
	textures.insert(key, page);
	true
}

/// The two places in the material library (`shader.rs finish_scene`). Another library (no such functions) passes unchanged.
pub(super) fn source(mut s: String) -> String {
	const IN: [(&str, &str); 2] = [("fn sc_figure(i:VOut,raw:vec3f,n:vec3f)->StMat {", ".848"), ("fn sc_studio(i:VOut,raw:vec3f,n:vec3f)->StMat {", "1.")];
	if IN.iter().any(|(head, _)| s.matches(head).count() != 1) || !s.contains("fn st_bump(") {
		return s;
	}
	for (head, actor) in IN {
		s = s.replacen(head, &format!("{head}\n    if(bp_on(i.uv)){{return bp_surface(i,raw,n,{actor});}}"), 1);
	}
	s.push('\n');
	s.push_str(include_str!("body_page/surface.wgsl"));
	s
}

#[cfg(test)]
mod tests {
	use super::*;

	fn mesh(uvs: Vec<[f32; 2]>, faces: Vec<[u32; 3]>) -> Mesh {
		let n = uvs.len();
		Mesh { name: String::new(), positions: vec![[0.; 3]; n], normals: vec![[0.; 3]; n], uvs, faces: faces.into_iter().map(|f| (1, f)).collect(), strip_phase: Vec::new(), colours: Vec::new(), lit: None }
	}

	#[test]
	fn page_places_move_and_finishes_stay() {
		for l in [0., 1024., 1152., 1632., 1728.] {
			let x = if l == 1024. { 24. } else { 0. };
			let fixed = [l + 12.5, -20.5];
			let mut m = mesh(vec![[l + x, 0.], [l + x + 1., 1.], [l + x + 0.5, 0.25], fixed, fixed, fixed], vec![[0, 1, 2], [3, 4, 5]]);
			assert!(!paged(&m.uvs) && place(&mut m) && paged(&m.uvs));
			assert_eq!(m.uvs[..3], [[l + 44., 0.], [l + 45., 0.5], [l + 44.5, 0.125]]);
			assert_eq!(m.uvs[3], fixed);
			assert!(face_on_page(&m.uvs, [0, 1, 2]) && !face_on_page(&m.uvs, [3, 4, 5]));
		}
	}

	#[test]
	fn a_mesh_that_does_not_fit_stays() {
		for uvs in [vec![[1632.5, 0.5], [1630.9, 0.5], [1632.1, 0.2]], vec![[1632.5, 0.5], [1622., -20.], [1632.1, 0.2]]] {
			let mut m = mesh(uvs.clone(), vec![[0, 1, 2]]);
			assert!(!place(&mut m));
			assert_eq!(m.uvs, uvs);
		}
	}
}
