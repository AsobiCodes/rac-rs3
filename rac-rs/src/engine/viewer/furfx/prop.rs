//! [PC] Fur on a hero that the game draws as a prop slot (R&C2: Ratchet is a CPU-skinned prop, not the GPU marker; PARITY row 28).
//! The pack names the hero's engine class (`Pack::fur_prop`, default `u32::MAX` = none: R&C1 never builds or runs any of this). At
//! scene build the class mesh gets its own one-prop batch (the BRIDGE-36 prompt pattern: same vertex order as its slot in the props
//! batch) with a STORAGE vertex buffer for the welded normals; every `set_props` writes the slot's posed vertices into it with the
//! same `gpuskin::emulate` the CPU mirror uses, so the shells follow the drawn hero (smoothing included); `fur_draw` then draws the
//! shells from that batch exactly as from the marker.

mod gpu_pose;
use super::*;
use crate::viewer::gpu::pose_reuse::{slot_pose, PoseJob};
use crate::viewer::gpuskin::{emulate, PoseEntry, PropInst};
use crate::viewer::presenter::GatedQueue;

/// The hero prop's own batch: `batch.vbuf` holds this frame's posed vertices, `model` the model-space ones (weld table).
pub(crate) struct FurProp {
	pub(super) class: u32,
	pub(super) batch: Batch,
	pub(super) model: Vec<Vertex>,
	/// The slot was drawn by the last `set_props` and the buffer holds its vertices.
	pub(super) shown: bool,
	/// `mesh_sig` of the class mesh the batch was built from (`follow` rebuilds when the drawn class mesh changes).
	sig: u64,
	/// RV2c-F5: the posed vertices of the last `pose`, kept so every props update reuses the allocation.
	posed: Vec<Vertex>,
	gpu_pose: Option<gpu_pose::Pose>,
	gpu_slot: Option<u32>,
}

/// Identity of a class mesh, cheap enough for every field: vertex and face counts plus a sample of the positions.
fn mesh_sig(m: &crate::mesh::Mesh) -> u64 {
	use std::hash::{Hash, Hasher};
	let mut h = std::collections::hash_map::DefaultHasher::new();
	(m.positions.len(), m.faces.len()).hash(&mut h);
	let step = (m.positions.len() / 16).max(1);
	for p in m.positions.iter().step_by(step) {
		p.map(f32::to_bits).hash(&mut h);
	}
	h.finish()
}

/// [b19 M2] RAC_FUR_LOG (dev): why `fur_prop_follow` left the fur batch as it was (1 marker fur kept, 2 no / empty hero mesh, 3 a
/// face texture without a slot), once per (reason, class); [b19 M3] also why `pose` / `fur_draw` drew nothing (4 Fur off or not
/// Enhanced, 5 no spec / pipe off, 6 hero slot not found, 7 not shown / warp, 8 no pipeline, 9 no fur row matched, 10 drawn, 11 fur_draw: no spec / Fur off).
pub(in crate::viewer) fn why(reason: u32, class: u32, detail: usize) {
	static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	static SEEN: std::sync::Mutex<Vec<u64>> = std::sync::Mutex::new(Vec::new());
	if !*ON.get_or_init(|| std::env::var_os("RAC_FUR_LOG").is_some()) {
		return;
	}
	let key = u64::from(reason) << 32 | u64::from(class);
	let mut seen = SEEN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
	if !seen.contains(&key) {
		seen.push(key);
		eprintln!("furprop: class {class:#x}: reason {reason} ({detail:#x})");
	}
}

/// Whether the scene's fur stays the marker's (`fur_prop_follow` returns): a marker fur that is no prop fur, unless `late`
/// (`furspec::late_prop`, R&C3 only: the hero is only ever a prop there, so the marker's fur always gives way; [b19 M3] R&C3's
/// marker batch has one draw, not none, so the old "empty marker only" rule never let the prop fur in). `marker_empty` is kept for
/// the log detail and the test.
fn marker_keeps(marker: bool, prop: bool, _marker_empty: bool, late: bool) -> bool {
	marker && !prop && !late
}

impl crate::viewer::Gpu {
	/// [PC] After the pack rebuilt or grew its prop slots: when the pack's hero class (`Pack::fur_prop`, it may change at run time) or
	/// its mesh is no longer the one the fur batch was built from (R&C2 Todano: the disc class mesh at scene build, then the RAM class
	/// mesh the props layout swaps in, 5637 -> 6420 vertices), the fur batch is rebuilt from the mesh the slots now draw, so `pose`
	/// finds the slot again; a scene without a fur batch gets one. Nothing happens while class and mesh stay the
	/// same (one map lookup and a 16-sample hash per call); R&C1 has no fur prop and returns at once. `textures` = the caller's decoded
	/// textures (key & KEY_MASK); the old fur's texels fill keys it lacks. Skipped (old fur kept) when a face texture has no slot yet.
	pub fn fur_prop_follow(&mut self, prop_meshes: &HashMap<u32, crate::mesh::Mesh>, textures: &impl crate::viewer::gpu::plan64::TextureSet) {
		let class = (crate::pack::get().fur_prop)();
		if class == u32::MAX {
			return; // R&C1: no fur prop
		}
		let Some(scene) = self.scene.as_ref() else { return };
		let fs = scene.marker_fur.as_ref();
		let fp = fs.and_then(|f| f.prop.as_ref());
		// [b19 M] `furspec::late_prop` (R&C3 only): a marker fur without any draw is no marker's fur, the prop's may replace it.
		if marker_keeps(fs.is_some(), fp.is_some(), fs.is_some_and(|f| f.draws.is_empty()), crate::furspec::late_prop()) {
			return why(1, class, fs.map_or(0, |f| f.draws.len())); // the scene's fur is the marker's: never replaced here
		}
		let Some(m) = prop_meshes.get(&class).filter(|m| !m.positions.is_empty()) else { return why(2, class, prop_meshes.get(&class).map_or(usize::MAX, |m| m.positions.len())) };
		let sig = mesh_sig(m);
		if fp.is_some_and(|p| p.class == class && p.sig == sig) {
			return;
		}
		if let Some(&(t, _)) = m.faces.iter().find(|&&(t, _)| !scene.tex_slots.contains_key(&(t & mobies::SLOT_MASK))) {
			return why(3, class, (t & mobies::SLOT_MASK) as usize);
		}
		let copy = |t: &crate::level::Texture| crate::level::Texture { w: t.w, h: t.h, rgba: t.rgba.clone() };
		let mut tex: HashMap<u32, crate::level::Texture> = HashMap::new();
		for &(t, _) in &m.faces {
			let k = t & mobies::SLOT_MASK & mobies::KEY_MASK;
			if !tex.contains_key(&k) {
				if let Some(t) = textures.get(&k).or_else(|| fs.and_then(|fs| fs.draws.iter().flatten().find(|d| d.0 == k)).map(|d| &d.1)) {
					tex.insert(k, copy(t));
				}
			}
		}
		let old = fp.map(|p| (p.class, p.model.len()));
		let old_furs: Vec<crate::level::Texture> = fs.map_or_else(Vec::new, |fs| fur_texels(&fs.draws).into_iter().map(copy).collect());
		let g = self.ctx();
		let scene = self.scene.as_mut().unwrap();
		let mut bind = Vec::new();
		let mut fresh = pending(&g, prop_meshes, &tex, &mut bind, &mut scene.tex_slots);
		debug_assert!(bind.is_empty());
		if let Some(new) = fresh.as_mut() {
			carry_fur_texels(&mut new.draws, &old_furs);
		}
		if std::env::var_os("RAC_FUR_LOG").is_some() {
			eprintln!("furprop: hero class or mesh changed, fur batch (class, vertices) {old:x?} -> {class:#x} {:?}", fresh.as_ref().and_then(|f| f.prop.as_ref()).map(|p| p.model.len()));
		}
		if fresh.is_some() && bind.is_empty() {
			scene.marker_fur = fresh;
		}
	}
}

/// Mean absolute RGB difference per channel under which two same-size textures count as the same picture decoded twice (R&C2 Todano
/// [C]: the disc body texture and the RAM one the props layout swaps in differ by ~10-12 per channel, max 216, on 89 % of texels).
const SAME_PICTURE: f64 = 24.0;

/// [PC] The rebuilt batch's textures come from RAM and need not hash like the fur table's (decoded from the disc): a new draw whose
/// texels match no fur row takes the texels of an old draw that did match, when both are the same picture (same size, mean RGB
/// difference under `SAME_PICTURE`), so the mask is still made from the texture the pack's rectangles were read in.
fn carry_fur_texels(new: &mut [Option<(u32, crate::level::Texture)>], furs: &[crate::level::Texture]) {
	for (_, t) in new.iter_mut().flatten() {
		if is_fur(t) {
			continue;
		}
		if let Some(f) = furs.iter().find(|f| same_picture(f, t)) {
			t.rgba = f.rgba.clone();
		}
	}
}

/// The texels hash to a row of the pack's fur table.
fn is_fur(t: &crate::level::Texture) -> bool {
	spec().is_some_and(|s| {
        if s.rows.is_empty() {return false;}
        let hash=crate::furspec::texhash(t.w,t.h,&t.rgba);
        s.rows.iter().any(|r|r.hash==hash)
    })
}

/// The textures of a fur scene's draws that are fur.
fn fur_texels(draws: &[Option<(u32, crate::level::Texture)>]) -> Vec<&crate::level::Texture> {
	draws.iter().flatten().map(|d| &d.1).filter(|t| is_fur(t)).collect()
}

/// Same size and mean absolute RGB difference under `SAME_PICTURE`.
fn same_picture(a: &crate::level::Texture, b: &crate::level::Texture) -> bool {
	if a.w != b.w || a.h != b.h || a.rgba.len() != b.rgba.len() || a.rgba.is_empty() {
		return false;
	}
	// A partial sum can only increase. Keep the original f64 threshold
    // and denominator even when rejecting a mismatched sheet early.
    let denom=(a.rgba.len()*3) as f64;
    let mut sum=0u64;
    for (x,y) in a.rgba.chunks(2048).zip(b.rgba.chunks(2048)){
        sum+=x.iter().zip(y).map(|(p,q)| (0..3).map(|c|p[c].abs_diff(q[c]) as u64).sum::<u64>()).sum::<u64>();
        if sum as f64 / denom>SAME_PICTURE{return false;}
    }
    true
}

/// Scene build: the fur of the pack's hero prop class, or None (no class named: R&C1; no fur spec; class not in this level).
pub(in crate::viewer) fn pending(g: &crate::viewer::gpu::SceneCtx, prop_meshes: &HashMap<u32, crate::mesh::Mesh>, textures: &HashMap<u32, crate::level::Texture>, bind: &mut Vec<wgpu::BindGroup>, slots: &mut HashMap<u32, usize>) -> Option<FurScene> {
	let class = (crate::pack::get().fur_prop)();
	if class == u32::MAX {
		return None;
	}
	let m = prop_meshes.get(&class).filter(|m| !m.positions.is_empty())?;
	let (b, _, _, model) = g.batch(&[m], None, false, textures, bind, slots);
	let size = ((model.len() * std::mem::size_of::<Vertex>()) as u64).max(4);
	let vbuf = g.device.create_buffer(&wgpu::BufferDescriptor { label: Some("fur prop vertices"), size, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
	g.queue.write_buffer(&vbuf, 0, bytemuck::cast_slice(&model));
	let batch = Batch { vbuf, ..b };
	let mut fs = pick::pending(&batch, &[], 0, slots, textures)?;
	fs.cut = Vec::new(); // a prop has no afterimage tail: every index gets shells
	let gpu_pose = gpu_pose::Pose::new(&g.device, &model);
	fs.prop = Some(FurProp { gpu_pose, gpu_slot: None, class, batch, model, shown: false, sig: mesh_sig(m), posed: Vec::new() });
	Some(fs)
}

/// Every `set_props` (after the slot records): the hero slot's posed vertices into the fur batch, or `shown` off when the slot is not
/// drawn this frame. `inst` / `pose` / `jobs` = the records `vs_props` reads (pose_reuse.rs `slot_pose`).
pub(in crate::viewer) fn pose(queue: &GatedQueue, scene: &mut Scene, mirror: &[PoseEntry], jobs: Option<&[PoseJob]>, inst: &[PropInst]) {
	let Some(fp) = scene.marker_fur.as_mut().and_then(|f| f.prop.as_mut()) else { return };
	fp.shown = false;
	fp.gpu_slot = None;
	let g = crate::gfx::graphics();
	if !(g.enhanced() && level(g).0 > 0) {
		return why(4, fp.class, usize::from(g.enhanced()) << 4 | usize::from(level(g).0)); // Fur off: nothing is drawn, nothing to write
	}
	// RV2c-F5: `fur_draw` also needs the pack's fur spec and the fur pipeline (not switched off by its build guard): without them
	// it draws nothing, so the CPU skinning and the upload are skipped too.
	if (crate::pack::get().fur)().is_none() || pipe_guard::off(pipe_guard::Effect::Fur) {
		return why(5, fp.class, usize::from((crate::pack::get().fur)().is_none()));
	}
	let n = fp.model.len();
	let found = scene.props_class.iter().enumerate().position(|(si, &c)| c == fp.class && scene.props_vis.get(si) == Some(&true) && scene.props_ranges.get(si).is_some_and(|r| r.len() == n) && si < inst.len());
	if found.is_none() && std::env::var_os("RAC_FUR_LOG").is_some() {
		// [PC] test log (our notes): why the hero slot was not found (class slots, their visibility and vertex counts vs the fur batch's).
		let slots: Vec<_> = scene.props_class.iter().enumerate().filter(|e| *e.1 == fp.class).map(|(si, _)| (si, scene.props_vis.get(si).copied(), scene.props_ranges.get(si).map(|r| r.len()), si < inst.len())).collect();
		eprintln!("furprop: class {:#x} n {n} found {found:?} slots {slots:?}", fp.class);
	}
	let Some(si) = found else { return why(6, fp.class, n) };
	if fp.gpu_pose.is_some() && inst[si].k[0] & 0x1ff == crate::viewer::gpuskin::KIND_PROP {
		fp.gpu_slot = Some(si as u32);
		fp.shown = true;
		return;
	}
	let r = scene.props_ranges[si].clone();
	let (rec, entries) = slot_pose(mirror, jobs, &inst[si]);
	let mut vs = std::mem::take(&mut fp.posed);
	vs.clear();
	vs.extend(scene.props_model[r].iter().enumerate().map(|(j, m0)| emulate(&rec, &entries, m0, j)));
	queue.write_buffer(&fp.batch.vbuf, 0, bytemuck::cast_slice(&vs));
	fp.posed = vs;
	fp.shown = true;
}

pub(in crate::viewer) fn record(scene:&Scene, pg:&crate::viewer::gpuskin::PropsGpu,
	device:&wgpu::Device, queue:&GatedQueue, enc:&mut wgpu::CommandEncoder) {
	if !scene.props_shown || scene.warp_shown { return; }
	let Some(fp) = scene.marker_fur.as_ref().and_then(|f| f.prop.as_ref()) else {return};
	if let (Some(job),Some(slot))=(&fp.gpu_pose,fp.gpu_slot) {
		job.record(device,queue,enc,pg,&fp.batch.vbuf,slot);
	}
}

#[cfg(test)]
mod tests {
	use super::{marker_keeps, same_picture};
	use crate::level::Texture;

	fn tex(w: usize, v: u8) -> Texture {
		Texture { w, h: 1, rgba: vec![[v, v, v, 255]; w] }
	}

	/// The same picture decoded twice (small colour differences) matches; another size or a different picture does not.
	#[test]
	fn same_picture_allows_decode_noise_only() {
		assert!(same_picture(&tex(4, 100), &tex(4, 110)));
		assert!(!same_picture(&tex(4, 100), &tex(4, 160)));
		assert!(!same_picture(&tex(4, 100), &tex(8, 100)));
	}
	/// [b19 M] Default off (R&C1 / R&C2): any marker fur stays; late_prop on: every marker fur gives way (b19 M3); a prop fur never stays.
	#[test]
	fn late_prop_replaces_only_an_empty_marker_fur() {
		assert!(marker_keeps(true, false, true, false));
		assert!(marker_keeps(true, false, false, false));
		assert!(!marker_keeps(true, false, false, true)); // [b19 M3] R&C3's marker fur has a draw: it gives way too
		assert!(!marker_keeps(true, false, true, true));
		assert!(!marker_keeps(true, true, true, true) && !marker_keeps(true, true, false, false));
		assert!(!marker_keeps(false, false, true, true) && !marker_keeps(false, false, false, false));
	}
}

pub(in crate::viewer) fn boot(device:&wgpu::Device) {
    if crate::devtune::f32("fur_compute",0.)>=0.5 && device.limits().max_storage_buffers_per_shader_stage>=4 {gpu_pose::boot_pose(device);}
}
