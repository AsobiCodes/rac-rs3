//! An append that fits the active bank can leave its stationary prefix
//! untouched. Regenerate a small shifted tail from the original slot runs.
//! No transfer reads the bank that receives these writes.
use super::{GatedQueue, GrowPlan, Scene, plan64};

const MAX_TAIL: usize = 64 * 1024; // u32 indices, 256 KiB of extra writes

pub(super) fn in_place(scene: &Scene, queue: &GatedQueue, plan: &GrowPlan) -> bool {
	let bank = &scene.props.ibuf;
	if plan.n_idx > (bank.size() / 4) as usize || !bank.usage().contains(
		wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC)
		|| !plan64::body_install::available(bank)
	{
		return false;
	}
	let moved = plan.copies.iter().filter(|(src, dst, _)| src != dst);
	let mut tail = Vec::new();
	let first = moved.clone().next().map_or(0, |c| c.0);
	if !plan.copies.is_empty() && moved.clone().next().is_some() {
		let count: usize = moved.clone().map(|c| c.2 as usize).sum();
		if count > MAX_TAIL || !scene.clip_masked.is_empty() { return false; }
		let Some(indices) = suffix(scene, first, count) else { return false };
		tail = indices;
		// Check the source spans before issuing any write. Every insertion
		// is at a run boundary and every later source shifts to the right.
		let mut at = first as usize;
		for &(src, dst, len) in moved.clone() {
			if src as usize != at || dst <= src || dst as usize + len as usize > plan.n_idx { return false; }
			at += len as usize;
		}
	}
	let _span = crate::viewer::profile::span("ap_in_place");
	for &(src, dst, len) in moved {
		let i = (src - first) as usize;
		queue.write_buffer(bank, dst as u64 * 4, bytemuck::cast_slice(&tail[i..i+len as usize]));
	}
	for (dst, r) in &plan.chunks {
		queue.write_buffer(bank, *dst as u64 * 4, bytemuck::cast_slice(&plan.fresh[r.clone()]));
	}
	true
}

// A mask changes bytes independently of the source faces. The caller
// requires no masks for this reconstruction, even outside the suffix.
fn suffix(scene: &Scene, first: u32, count: usize) -> Option<Vec<u32>> {
	let mut runs = Vec::new();
	for (s, slot) in scene.slot_runs.iter().enumerate() {
		for (group, &(draw, src, n)) in slot.iter().enumerate() {
			if src < first { continue; }
			let d = scene.props.draws.get(draw as usize)?;
			let (key, faces) = scene.class_faces.get(scene.props_class.get(s)?)?.groups.get(group)?;
			if n as usize != faces.len() || src < d.start || src.checked_add(n)? > d.start.checked_add(d.count)?
				|| d.texture != *scene.tex_slots.get(&(*key & crate::mobies::SLOT_MASK))?
				|| d.cull != ((*key >> 24) & 3) as u8
			{
				return None;
			}
			let vertices = scene.props_ranges.get(s)?;
			runs.push((src, vertices.start as u32, faces));
		}
	}
	runs.sort_unstable_by_key(|r| r.0);
	let mut out = Vec::with_capacity(count);
	for (src, base, faces) in runs {
		if (src - first) as usize != out.len() || faces.len() > count - out.len() { return None; }
		out.extend(faces.iter().map(|&i| i + base));
	}
	(out.len() == count).then_some(out)
}
