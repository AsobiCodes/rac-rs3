//! Compare finished classes before retaining the old slot. Texture numbers may move as a one-to-one rename.
use rac_formats::mobies::{KEY_MASK, MobyClass};
#[cfg(test)]
use {rac_formats::level::Texture, std::collections::HashMap};

fn same_data(a: &MobyClass, b: &MobyClass) -> bool {
	let (x, y) = (&a.mesh, &b.mesh);
	x.lit.is_none()
		&& y.lit.is_none()
		&& x.name == y.name
		&& x.positions == y.positions
		&& x.uvs == y.uvs
		&& x.colours == y.colours
		&& x.strip_phase == y.strip_phase
		&& x.normals == y.normals
		&& a.scale == b.scale
		&& a.skin == b.skin
		&& a.normals == b.normals
		&& a.flat == b.flat
		&& a.bsphere == b.bsphere
		&& a.joints == b.joints
		&& a.colour_start == b.colour_start
		&& a.second_last_start == b.second_last_start
		&& a.last_start == b.last_start
		&& a.glow == b.glow
		&& a.kind == b.kind
		&& a.shadow_prims == b.shadow_prims
		&& a.metal.len() == b.metal.len()
		&& a.metal
			.iter()
			.zip(&b.metal)
			.all(|(m, n)| m.cull == n.cull && m.faces == n.faces && m.positions == n.positions && m.normals == n.normals && m.skin == n.skin)
		&& match (&a.collision, &b.collision) {
			(None, None) => true,
			(Some(m), Some(n)) => m.prims == n.prims && m.verts == n.verts && m.faces == n.faces && m.raw == n.raw && m.unit == n.unit,
			_ => false,
		}
}

type Face = (u32, [u32; 3]);

fn bindings(old: &[Face], new: &[Face], tex: &impl crate::viewer::gpu::plan64::TextureSet) -> Option<Vec<(u32, u32)>> {
	if old.len() != new.len() {
		return None;
	}
	let mut pairs = Vec::new();
	for (&(a, x), &(b, y)) in old.iter().zip(new) {
		if x != y || (a ^ b) & !KEY_MASK != 0 {
			return None;
		}
		let pair = (a & KEY_MASK, b & KEY_MASK);
		if pairs.last() == Some(&pair) || pairs.contains(&pair) {
			continue;
		}
		// Even equal pages may animate independently later.
		let (i, j) = pair;
		if pairs.iter().any(|&(u, v)| u == i || v == j) {
			return None;
		}
		let (p, q) = (tex.get(&i)?, tex.get(&j)?);
		if p.w == 0 || p.h == 0 || p.w.checked_mul(p.h) != Some(p.rgba.len()) || p.w != q.w || p.h != q.h || p.rgba != q.rgba {
			return None;
		}
		pairs.push(pair);
	}
	Some(pairs)
}

/// The caller must also prove that each pair names the same material source and can follow future writes.
pub fn equal_bindings(old: &MobyClass, new: &MobyClass, tex: &impl crate::viewer::gpu::plan64::TextureSet) -> Option<Vec<(u32, u32)>> {
	if !same_data(old, new) {
		return None;
	}
	bindings(&old.mesh.faces, &new.mesh.faces, tex)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn skin_and_material_changes_require_new_slots() {
		use rac_formats::{mesh::Mesh, mobies::Skin};
		let a = MobyClass {
			mesh: Mesh::new(String::new()),
			scale: 1.,
			skin: vec![Skin::single(0)],
			normals: vec![[0., 0., 1.]],
			flat: vec![],
			bsphere: [0.; 4],
			colour_start: 1,
			joints: 2,
			second_last_start: 0,
			last_start: 0,
			glow: 0,
			collision: None,
			metal: vec![],
			kind: 0,
			shadow_prims: vec![],
		};
		let mut b = a.clone();
		assert!(same_data(&a, &b));
		b.skin[0] = Skin::single(1);
		assert!(!same_data(&a, &b));
		b = a.clone();
		b.normals[0][2] = -1.;
		assert!(!same_data(&a, &b));
		b = a.clone();
		b.colour_start = 0;
		assert!(!same_data(&a, &b));
	}

	#[test]
	fn only_the_page_number_may_move() {
		let mut tex: HashMap<_, _> = (1..=4).map(|k| (k, Texture { w: 1, h: 2, rgba: vec![[255; 4], [0; 4]] })).collect();
		let f = |k| (k, [0, 1, 2]);
		let old = [f(1), f(2)];
		let check = |new: [Face; 2]| bindings(&old, &new, &tex).is_some();
		assert!(check([f(3), f(4)]));
		assert!(!check([f(3), f(3)]));
		assert!(!check([f(3), f(4 | 1 << 24)]));
		assert!(!check([f(3), f(4 | 1 << 28)]));
		assert!(!check([f(3), (4, [0, 2, 1])]));
		assert!(!check([f(3), f(5)]));
		tex.get_mut(&4).unwrap().rgba[1][3] = 1;
		assert!(bindings(&old, &[f(3), f(4)], &tex).is_none());
	}
}
