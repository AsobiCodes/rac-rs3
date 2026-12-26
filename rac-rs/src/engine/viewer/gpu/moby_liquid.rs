//! [R3 b73 Z3] R3-LIQUID-SHADER: liquids the game draws as MOBIES (R&C3 level 27's teal-green sludge ring, class id 0x19d5:
//! a flat translucent annulus with an env-map pass, b73 Z1). The pack names the classes and their kind each field
//! (`Gpu::set_moby_liquids`); the mobies stay drawn as before (retail texture, blend, depth rules, the props' own frame
//! smoothing), and their shown faces also go to the Enhanced water pass with that liquid's look (`waterfx::liquid_flow`: lava /
//! mud / sludge flow slot over what the props drew; None = still water, as the fogged water quads). The faces are placed from the
//! same records `vs_props` poses (`gpuskin::emulate`, built in `set_props` after the clipper), so the marked pixels are the
//! drawn moby's at every redraw. Empty list (R&C1 / R&C2, every level without one) = nothing built, nothing drawn.

use super::*;
use crate::looks::Liquid;
use std::sync::{Mutex, RwLock};

/// The pack's liquid moby classes of the current level: (class id, kind), kind None = water. Empty = none.
static CLASSES: RwLock<Vec<(u32, Option<Liquid>)>> = RwLock::new(Vec::new());

/// This frame's world-space faces of the shown liquid mobies: vertices, indices, runs (first index, index count, kind).
struct Built {
	verts: Vec<Vertex>,
	idx: Vec<u32>,
	runs: Vec<(u32, u32, Option<Liquid>)>,
}

static BUILT: Mutex<Built> = Mutex::new(Built { verts: Vec::new(), idx: Vec::new(), runs: Vec::new() });

impl Gpu {
	/// [R3 b73 Z3] R3-LIQUID-SHADER: the moby classes (class id, kind) that are a liquid on the current level; their shown faces
	/// take the Enhanced water pass's look of that liquid (None = water). Empty = none (R&C1 / R&C2 never call it).
	pub fn set_moby_liquids(&self, classes: &[(u32, Option<Liquid>)]) {
		if CLASSES.read().is_ok_and(|k| k.as_slice() == classes) {
			return;
		}
		if let Ok(mut k) = CLASSES.write() {
			*k = classes.to_vec();
		}
	}
}

/// Is `class` one of the level's liquids?
pub(super) fn listed(class: u32) -> bool {
	CLASSES.read().is_ok_and(|k| k.iter().any(|c| c.0 == class))
}

/// `set_props`, after the clipper: the shown slots of a listed class, placed as `vs_props` places them this frame.
pub(super) fn build(scene: &Scene, props: &[Prop], shown: &[bool], inst: &[super::gpuskin::PropInst], pose: &[super::gpuskin::PoseEntry], jobs: Option<&[super::pose_reuse::PoseJob]>) {
	let Ok(list) = CLASSES.read() else { return };
	let mut b = BUILT.lock().unwrap_or_else(|e| e.into_inner());
	b.verts.clear();
	b.idx.clear();
	b.runs.clear();
	if list.is_empty() {
		return;
	}
	// The clip replay list excludes unphased triangles. Take the full
	// class draw in local index space, as prop_layout does for rendering.
	let n = props.len().min(scene.props_ranges.len()).min(inst.len()).min(scene.props_class.len());
	for pi in 0..n {
		let class = props[pi].class_id;
		let Some(&(_, kind)) = list.iter().find(|c| c.0 == class) else { continue };
		if !shown.get(pi).copied().unwrap_or(false) || scene.props_class[pi] != class {
			continue;
		}
		let Some(faces) = scene.class_faces.get(&class) else { continue };
		let Some(model) = scene.props_model.get(scene.props_ranges[pi].clone()) else { continue };
		let (s, entries) = super::pose_reuse::slot_pose(pose, jobs, &inst[pi]);
		let base = b.verts.len();
		let first = b.idx.len() as u32;
		for (_, indices) in &faces.groups {
			for tri in indices.chunks_exact(3) {
				if tri.iter().all(|&i| (i as usize) < model.len()) {
					b.idx.extend(tri.iter().map(|&i| (base + i as usize) as u32));
				}
			}
		}
		if b.idx.len() == first as usize { continue; }
		b.verts.extend(model.iter().enumerate().map(|(j, v)| super::gpuskin::emulate(&s, &entries, v, j)));
		let count = b.idx.len() as u32 - first;
		match b.runs.last_mut() {
			Some(last) if last.2 == kind && last.0 + last.1 == first => last.1 += count,
			_ if count > 0 => b.runs.push((first, count, kind)),
			_ => {}
		}
	}
}

/// The level pass (Water Enhanced on): this frame's liquid moby faces as water draws, one per run of one kind.
pub(super) fn water_draws(device: &wgpu::Device, queue: &GatedQueue, wrec: &mut Vec<crate::viewer::waterfx::WaterDraw>) {
	let b = BUILT.lock().unwrap_or_else(|e| e.into_inner());
	if b.idx.is_empty() {
		return;
	}
	let vb = crate::viewer::framebuf::kept_upload(device, queue, ("moby liquid vertices", 0), bytemuck::cast_slice(&b.verts), wgpu::BufferUsages::VERTEX);
	let ib = crate::viewer::framebuf::kept_upload(device, queue, ("moby liquid indices", 0), bytemuck::cast_slice(&b.idx), wgpu::BufferUsages::INDEX);
	for &(first, n, kind) in &b.runs {
		let pos = b.idx[first as usize..(first + n) as usize].iter().map(|&i| b.verts[i as usize].pos);
		let mut d = crate::viewer::waterfx::WaterDraw::new(vb.clone(), ib.clone(), n, pos.clone());
		if matches!(kind, None | Some(Liquid::Sludge)) { d.slopes_of_tris(pos); }
		d.first = first;
		let d = match kind {
			Some(l) => d.flowing(crate::viewer::waterfx::liquid_flow(l)),
			None => d,
		};
		wrec.push(d.kind("moby liquid"));
	}
}

#[cfg(test)]
mod tests {
	#[test]
	fn the_class_list_is_kept_until_it_changes() {
		let k = [(0x19d5u32, Some(crate::looks::Liquid::Sludge))];
		if let Ok(mut c) = super::CLASSES.write() {
			*c = k.to_vec();
		}
		assert_eq!(super::CLASSES.read().unwrap().as_slice(), &k);
		if let Ok(mut c) = super::CLASSES.write() {
			c.clear();
		}
	}
}
