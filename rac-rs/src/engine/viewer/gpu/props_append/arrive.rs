//! Build large actor slots directly in their final order. The unlit and
//! moby cases of push_mesh_vertices need no world bounds or colour arrays.
use super::{Mesh, NewSlots, Vertex};
use rayon::prelude::*;
use std::borrow::Cow;

pub(in crate::viewer::gpu) const LARGE: usize = 16 * 1024;

pub(in crate::viewer::gpu) fn enabled(meshes: &[&Mesh]) -> bool {
	crate::devtune::f32("ap_arrive", 0.) > 0.5
		&& meshes.iter().any(|m| m.positions.len() >= LARGE)
}

struct Source<'a> {
	mesh: &'a Mesh,
	normals: Cow<'a, [[f32; 3]]>,
	light: [f32; 4],
}

fn source(m: &Mesh) -> Source<'_> {
	let normals = if !m.positions.is_empty() && m.normals.len() == m.positions.len() {
		Cow::Borrowed(m.normals.as_slice())
	} else {
		Cow::Owned(m.vertex_normals())
	};
	let light = m.lit.as_ref().map_or([0.; 4], |l| [l.sphere[0], l.sphere[1], l.sphere[2], 1.]);
	Source { mesh: m, normals, light }
}

fn radius(m: &Mesh) -> f32 {
	// Preserve the original expression and fold, including non-finite inputs.
	m.positions.iter().map(|p| (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt()).fold(0.0, f32::max)
}

pub(super) fn compatible(m: &Mesh) -> bool {
	m.lit.as_ref().is_none_or(|l| l.kind == crate::mesh::LitKind::Moby)
		&& m.uvs.len() >= m.positions.len()
}

pub(in crate::viewer::gpu) fn slots(meshes: &[&Mesh], v0: usize) -> NewSlots {
	if !meshes.iter().all(|m| compatible(m)) {
		return super::new_slots(meshes, v0);
	}
	// A small follow-up append should not double a large full vector.
	let mut verts = Vec::with_capacity(meshes.iter().map(|m| m.positions.len()).sum::<usize>() + 2048);
	let (ranges, rad) = extend(meshes, v0, &mut verts, meshes, |i| i);
	NewSlots { verts, ranges, rad }
}

/// Slot ranges use global model offsets. The Vec can be just the final
/// span's local suffix. Each slot indexes its source in the distinct list.
pub(super) fn extend(meshes: &[&Mesh], v0: usize, out: &mut Vec<Vertex>, distinct: &[&Mesh],
	which: impl Fn(usize) -> usize + Sync) -> (Vec<std::ops::Range<usize>>, Vec<f32>) {
	let mut end = v0;
	let ranges: Vec<_> = meshes.iter().map(|m| {
		let start = end;
		end += m.positions.len();
		start..end
	}).collect();
	let (_, rad) = rayon::join(|| {
		let sources: Vec<_> = distinct.par_iter().map(|m| source(m)).collect();
		// Indexed par_extend writes disjoint ranges directly after the old
		// tail. collect_into_vec would truncate the existing prefix.
		out.par_extend((0..end - v0).into_par_iter().with_min_len(2048).map_init(|| 0usize, |slot, i| {
			let at = v0 + i;
			if !ranges[*slot].contains(&at) {
				*slot = ranges.partition_point(|r| r.end <= at);
			}
			let j = at - ranges[*slot].start;
			let s = &sources[which(*slot)];
			let m = s.mesh;
			let colour = match m.colours.get(j) {
				Some(b) => [b[0] / 128.0, b[1] / 128.0, b[2] / 128.0, -2.0],
				None => [1.0, 1.0, 1.0, -1.0],
			};
			Vertex { pos: m.positions[j], uv: m.uvs[j], normal: s.normals[j], colour, light: s.light }
		}));
	}, || {
		let radii: Vec<_> = distinct.par_iter().map(|m| radius(m)).collect();
		if distinct.len() == meshes.len() {
			radii
		} else {
			(0..meshes.len()).map(|i| radii[which(i)]).collect()
		}
	});
	(ranges, rad)
}
