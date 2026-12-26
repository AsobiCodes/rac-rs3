//! A solid model may contain an inset of two flat triangles with a soft
//! footprint. Do not send an entire texture rectangle to the depth buffer.
use super::{EXTRA_I, EXTRA_V, Live, Texture};
type Vertex = [f32; 16];
#[path = "contour.rs"]
mod contour;

fn footprint(t: &Texture) -> bool {
	let (w, h) = (t.w as usize, t.h as usize);
	if w < 8 || h < 8 || w.checked_mul(h) != Some(t.rgba.len()) {
		return false;
	}
	let mut open = 0;
	for (j, pixels) in t.rgba.chunks_exact(w).enumerate() {
		if j == 0 || j + 1 == h {
			open += pixels.iter().filter(|p| p[3] < 24).count();
		} else {
			open += usize::from(pixels[0][3] < 24) + usize::from(pixels[w - 1][3] < 24);
		}
	}
	if open * 10 < (2 * w + 2 * h - 4) * 9 {
		return false;
	}
	let solid = t.rgba.iter().filter(|px| px[3] >= 128).count();
	solid > t.rgba.len() / 40 && solid < t.rgba.len() * 9 / 10
}

fn select<'a>(a: &Live<'a>, k: u32, slots: &[usize], v: &[Vertex], ix: &[u32]) -> Option<&'a Texture> {
	if !matches!(slots.len(), 2 | 4 | 6 | 8) || slots.len() * 12 >= ix.len() {
		return None;
	}
	let t = a.textures.get(&k)?;
	let base = v[ix[slots[0] * 3] as usize];
	for &i in slots {
		let p: [Vertex; 3] = std::array::from_fn(|j| v[ix[i * 3 + j] as usize]);
		if p.iter().any(|q| {
			q[3] != base[3]
				|| q[7] != base[7]
				|| q[10..] != base[10..]
				|| (q[2] - base[2]).abs() > 0.0004
				|| q[6] < 0.996
				|| !matches!(q[8], 0. | 1.)
				|| !matches!(q[9], 0. | 1.)
		}) {
			return None;
		}
		// Each half covers exactly half the complete texture. Skip repeated
		// charts, atlases, vertical curtains and support geometry.
		let uv_area = (p[1][8] - p[0][8]) * (p[2][9] - p[0][9]) - (p[2][8] - p[0][8]) * (p[1][9] - p[0][9]);
		if uv_area.abs() != 1. {
			return None;
		}
	}
	let mut z = [f32::INFINITY, f32::NEG_INFINITY];
	for q in v {
		z = [z[0].min(q[2]), z[1].max(q[2])];
	}
	if z[1] <= z[0] || base[2] > z[0] + (z[1] - z[0]) * 0.25 {
		return None;
	}
	footprint(t).then_some(t)
}

pub(super) fn fit(a: &Live<'_>, v: &mut Vec<Vertex>, ix: &mut Vec<u32>) {
	let mesh = &a.class.mesh;
	if a.alpha != 128
		|| a.tint.is_some()
		|| a.additive
		|| a.stretched
		|| a.part != 0
		|| ix.len() != mesh.faces.len() * 3
		|| !(12..=8192).contains(&mesh.faces.len())
	{
		return;
	}
	let mut groups = std::collections::BTreeMap::<u32, Vec<usize>>::new();
	for (i, &(k, _)) in mesh.faces.iter().enumerate() {
		if k & rac_formats::mobies::KEY_MASK != k {
			return;
		}
		groups.entry(k).or_default().push(i);
	}
	if groups.len() < 2 || groups.len() > 16 {
		return;
	}
	let mut accepted = std::collections::BTreeMap::new();
	for (k, faces) in &groups {
		if let Some(t) = select(a, *k, faces, v, ix) {
			accepted.insert(*k, t);
		}
	}
	if accepted.is_empty() || accepted.len() == groups.len() {
		return;
	}
	let start = v.len();
	let mut out = Vec::with_capacity(ix.len() + 2048);
	for (&(k, _), tri) in mesh.faces.iter().zip(ix.chunks_exact(3)) {
		if let Some(t) = accepted.get(&k) {
			let original = std::array::from_fn(|j| v[tri[j] as usize]);
			let first = out.len();
			contour::clip(original, t, v, &mut out);
			if out.len() == first || v.len() > EXTRA_V || out.len() > EXTRA_I {
				v.truncate(start);
				return;
			}
		} else {
			out.extend_from_slice(tri);
		}
	}
	if out.len() <= EXTRA_I {
		*ix = out;
	} else {
		v.truncate(start);
	}
}
