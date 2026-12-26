//! Particle steps: the pool runs gathered for this frame and their vertex / index buffers (the draws and the cover pass stay
//! with the pass objects in `passes.rs`).

use super::*;

type PartRun = (bool, bool, u32, u32, u32);

thread_local! {
	/// [b107 RVY1-S4] `particle_runs`' Vecs, kept across frames (cleared, capacity kept; handed back by `particle_scratch_back`):
	/// no allocation per frame.
	static SCRATCH: std::cell::RefCell<(Vec<Vertex>, Vec<Vertex>, Vec<PartRun>)> = std::cell::RefCell::default();
}

impl Gpu {
	pub(super) fn particle_runs(&self, warp: bool) -> (Vec<Vertex>, Vec<Vertex>, Vec<PartRun>, bool) {
			// One vertex / index buffer for every run (the retail pool order makes many small runs), one draw per run;
			// retail pool lines (`LINE_KEY` runs) come from their own vertex buffer, drawn in walk order.
			let (mut all, mut lall, mut runs) = SCRATCH.with(|s| std::mem::take(&mut *s.borrow_mut()));
			all.clear();
			lall.clear();
			runs.clear();
			// [PC] Water Enhanced with Particles Classic: the particles' cover pass ran (partfx.rs `cover`).
			let mut covered = false;
			for ((_, additive, key), verts) in self.part_verts.iter().filter(|_| !warp) {
				if verts.is_empty() {
					continue;
				}
				if super::super::layer_fx::early(*key) {
					continue; // [PC] R&C2's replace-blend layers: drawn in the level pass (layer_fx.rs `pass_layer_replace`)
				}
				if *key == LINE_KEY {
					runs.push((true, false, *key, lall.len() as u32, verts.len() as u32));
					lall.extend_from_slice(verts);
					continue;
				}
				if self.particle_picture(*key).is_none() {
					continue;
				}
				runs.push((false, *additive, *key, all.len() as u32 / 4 * 6, verts.len() as u32 / 4 * 6));
				all.extend_from_slice(verts);
			}
		(all, lall, runs, covered)
	}

	/// The picture of a particle run. One without a picture is not drawn: a stand-in (the soft disc of the first builds) shows as a
	/// round coloured spot. The log names each such key once.
	pub(super) fn particle_picture(&self, key: u32) -> Option<&wgpu::BindGroup> {
		let picture = self.fx_tex.get(&super::super::layer_fx::tex_key(key));
		if picture.is_none() {
			static SAID: std::sync::Mutex<Vec<u32>> = std::sync::Mutex::new(Vec::new());
			let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
			if said.len() < 64 && !said.contains(&key) {
				said.push(key);
				eprintln!("particle without a picture, not drawn: key {key:08x} level {}", self.level);
			}
		}
		picture
	}

	/// Hands `particle_runs`' Vecs back for the next frame.
	pub(super) fn particle_scratch_back(all: Vec<Vertex>, lall: Vec<Vertex>, runs: Vec<PartRun>) {
		SCRATCH.with(|s| *s.borrow_mut() = (all, lall, runs));
	}

	pub(super) fn particle_buffers(&self, all: &Vec<Vertex>, lall: &Vec<Vertex>) -> (Option<(wgpu::Buffer, wgpu::Buffer)>, Option<wgpu::Buffer>, Option<&wgpu::BindGroup>) {
				let tris = (!all.is_empty()).then(|| {
					let nq = all.len() as u32 / 4; // [PC] the shared quad index list (framebuf.rs)
					let vb = crate::viewer::framebuf::upload(&self.device, &self.queue, "particle vertices", bytemuck::cast_slice(&all), wgpu::BufferUsages::VERTEX);
					let ib = crate::viewer::framebuf::quad_indices(&self.device, &self.queue, "particle indices", nq);
					(vb, ib)
				});
				let lvb = (!lall.is_empty()).then(|| {
					let vb = crate::viewer::framebuf::upload(&self.device, &self.queue, "pool lines", bytemuck::cast_slice(&lall), wgpu::BufferUsages::VERTEX);
					vb
				});
				let any_tex = self.part_tex.as_ref().or_else(|| self.fx_tex.values().next());
		(tris, lvb, any_tex)
	}
}
