//! Prop slots that get another class while the pool stays as long as it is (no retail counterpart). The places of detailed bodies nobody needs
//! any more (studio/casting/places.rs) go to bodies that come in new, without a rebuild of every slot. A slot of a class without a mesh is empty.
//! The new vertices go into the first hole of the buffer that is large enough; every other slot keeps its number and its vertices.

use super::props_append::{meshes_known, new_slots};
use super::props_retex::retexture_with;
use super::*;
use std::ops::Range;

/// The first hole of `n` vertices before `limit`; `spans` are taken, in order.
fn hole(spans: &[Range<usize>], limit: usize, n: usize) -> Option<usize> {
	let mut at = 0;
	for s in spans {
		if at + n <= s.start {
			return Some(at);
		}
		at = at.max(s.end);
	}
	(at + n <= limit).then_some(at)
}

/// Where the slots of `moves` (slot, vertex count) go: the new ranges of all slots, or None without room.
pub(super) fn settle(ranges: &[Range<usize>], moves: &[(usize, usize)], limit: usize) -> Option<Vec<Range<usize>>> {
	let mut out = ranges.to_vec();
	for &(s, _) in moves {
		*out.get_mut(s)? = 0..0;
	}
	let mut spans: Vec<Range<usize>> = out.iter().filter(|r| !r.is_empty()).cloned().collect();
	spans.sort_unstable_by_key(|r| r.start);
	for &(s, n) in moves.iter().filter(|m| m.1 > 0) {
		let at = hole(&spans, limit, n)?;
		let k = spans.partition_point(|r| r.start < at);
		spans.insert(k, at..at + n);
		out[s] = at..at + n;
	}
	Some(out)
}

impl Gpu {
	/// The slots of `moves` belong to other classes from now on: (slot, class), each slot once. False (scene untouched) when there is no scene,
	/// a texture was never uploaded or the buffers have no room; the caller then rebuilds every slot, which packs them again.
	pub fn recast_props(&mut self, moves: &[(usize, u32)], prop_meshes: &HashMap<u32, Mesh>) -> bool {
		if moves.is_empty() {
			return true;
		}
		let (queue, Some(scene)) = (&self.queue, self.scene.as_mut()) else { return false };
		let _s = super::profile::span("ap_recast");
		let pk = crate::pack::get();
		let n = scene.props_class.len();
		let special = |c: u32| c == pk.prompt_class || (pk.mesh_fallback.0..pk.mesh_fallback.1).contains(&c);
		let ok = moves.iter().all(|m| m.0 < n && !special(m.1)) && scene.props_order.len() == n && scene.props_ranges.len() == n && scene.prop_faces.len() == n && scene.props_rad.len() == n;
		if !ok {
			return false;
		}
		let empty = Mesh::new(String::new());
		let mut changed: Vec<u32> = moves.iter().map(|m| m.1).collect();
		changed.sort_unstable();
		changed.dedup();
		let meshes: Vec<&Mesh> = changed.iter().map(|c| prop_meshes.get(c).unwrap_or(&empty)).collect();
		if !meshes_known(&meshes, &scene.tex_slots) {
			return false;
		}
		let built = new_slots(&meshes, 0);
		let which = |c: u32| changed.binary_search(&c).unwrap_or(0);
		let sizes: Vec<(usize, usize)> = moves.iter().map(|&(s, c)| (s, built.ranges[which(c)].len())).collect();
		let vsz = std::mem::size_of::<Vertex>();
		let vcap = (scene.props.vbuf.size() as usize / vsz).min(scene.props_sj.as_ref().map_or(usize::MAX, |b| b.size() as usize / 8));
		let vcap = plan64::body_install::legacy_capacity(scene, vcap);
		let Some(ranges) = settle(&scene.props_ranges, &sizes, vcap) else { return false };
		for (&c, m) in changed.iter().zip(&meshes) {
			// A class without a slot may have been built anew since it had one.
			if !scene.props_class.contains(&c) || !scene.class_faces.contains_key(&c) {
				scene.class_faces.insert(c, ClassFaces::of(m));
			}
		}
		let mut classes = scene.props_class.clone();
		for &(s, c) in moves {
			classes[s] = c;
		}
		if !classes.iter().all(|c| scene.class_faces.contains_key(c)) {
			return false;
		}
		let layout = retexture_with(&scene.class_faces, &scene.tex_slots, &classes, &ranges, &scene.props_order, &changed, Some(scene));
		if layout.index_bytes() > scene.props.ibuf.size() as usize {
			return false;
		}
		let end = ranges.iter().map(|r| r.end).max().unwrap_or(0);
		if scene.props_model.len() < end {
			let old = scene.props_model.len();
			let tail = scene.props_model.tail();
			tail.resize(tail.len() + end - old, <Vertex as bytemuck::Zeroable>::zeroed());
		}
		for &(s, c) in moves {
			let (k, r) = (which(c), ranges[s].clone());
			scene.props_rad[s] = built.rad[k];
			if r.is_empty() {
				continue;
			}
			let v = &built.verts[built.ranges[k].clone()];
			queue.write_buffer(&scene.props.vbuf, (r.start * vsz) as u64, bytemuck::cast_slice(v));
			if let Some(sj) = &scene.props_sj {
				let attr: Vec<[u32; 2]> = (0..r.len() as u32).map(|j| [s as u32, j]).collect();
				queue.write_buffer(sj, r.start as u64 * 8, bytemuck::cast_slice(&attr));
			}
			scene.props_model[r].copy_from_slice(v);
		}
		scene.props_ranges = ranges;
		scene.props_class = classes;
		layout.upload(&self.device, queue, scene);
		scene.props.draws = layout.draws;
		scene.slot_runs = layout.slot_runs;
		for (s, f) in layout.faces {
			scene.prop_faces[s] = f;
		}
		// As after `replace_props`: the state of the picture before starts over.
		scene.props_inst = Vec::new();
		scene.props_pose = Vec::new();
		scene.props_shown = false;
		scene.props_alpha = false;
		scene.props_drawn = Vec::new();
		scene.props_vis = Vec::new();
		scene.props_late = Vec::new();
		scene.clip_masked = Vec::new();
		scene.clip_view = None;
		scene.clip_queue = Vec::new();
		plan64::body_install::legacy_changed();
		true
	}
}

#[cfg(test)]
mod tests {
	use super::settle;

	#[test]
	fn moved_slots_take_the_holes_and_nobody_else_moves() {
		let r = [0..4, 4..10, 10..12, 12..20];
		let out = settle(&r, &[(1, 0), (3, 5)], 22).unwrap();
		assert_eq!(out, vec![0..4, 0..0, 10..12, 4..9]);
		assert!(settle(&r, &[(0, 11)], 22).is_none());
		assert_eq!(settle(&r, &[(0, 2), (2, 3)], 23).unwrap(), vec![0..2, 4..10, 20..23, 12..20]);
	}
}
