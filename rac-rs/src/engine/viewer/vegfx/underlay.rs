//! Keep the surface hiding a lawn even when it cannot grow plants itself.
//! The last mesh exists only in the vegetation planner. Its faces never reach
//! the renderer, consume a seed, or participate in the terrain texture scan.
use super::{Mesh, Texture, texel3};
use std::collections::HashMap;

const SCREEN: &str = "\0vegetation:cover";

pub(super) fn screen(m: &Mesh) -> bool {
	m.name == SCREEN
}

/// Filter a private planning copy using the pack's material table. The order
/// of the meshes and all surviving face indices still seed the same clumps.
pub fn select(terrain: &mut Vec<Mesh>, plantable: &[bool; 256]) -> usize {
	let mut cover = Mesh::new(SCREEN.into());
	let mut count = 0;
	for m in &mut *terrain {
		let p = &m.positions;
		let uv = &m.uvs;
		m.faces.retain(|&(key, tri)| {
			if plantable[(key & 255) as usize] {
				return true;
			}
			count += 1;
			if tri.iter().any(|&i| i as usize >= p.len() || i as usize >= uv.len()) {
				return false;
			}
			let [a, b, c] = tri.map(|i| p[i as usize]);
			let dx = |v: [f32; 3]| [v[0] - a[0], v[1] - a[1], v[2] - a[2]];
			let n = rac_formats::physics::cross(dx(b), dx(c));
			if n[2].abs() < 1e-6 || n[2] * n[2] < 0.24 * (n[0] * n[0] + n[1] * n[1]) {
				return false;
			}
			let start = cover.positions.len() as u32;
			cover.positions.extend([a, b, c]);
			cover.uvs.extend(tri.map(|i| uv[i as usize]));
			cover.faces.push((key, [start, start + 1, start + 2]));
			false
		});
	}
	if !cover.faces.is_empty() {
		terrain.push(cover);
	}
	count
}

/// This surface has no grass slots. Honour the actual alpha at the spot,
/// including holes in a grille. Leave the lawn in place on raised bridges.
pub(super) fn hides(m: &Mesh, textures: &HashMap<u32, Texture>, key: u32, f: [u32; 3], w: [f32; 3], dz: f32) -> bool {
	if !(-0.02..=0.46).contains(&dz) {
		return false;
	}
	let Some(tex) = textures.get(&(key & 255)) else {
		return false;
	};
	let uv = |a: usize| (0..3).map(|k| w[k] * m.uvs[f[k] as usize][a]).sum();
	texel3(tex, uv(0), uv(1))[3] >= 128.
}
