//! Repaint resident slots in caller order after all CPU work succeeds.
use super::{Gpu, Scene, pack_feed::write_levels, pixels, slot_pixels, tex_ready::Ready};
#[cfg(feature = "scene-winner")]
use crate::viewer::studio::winner::pages::repaint::{Paint, Plan};
use rac_formats::{level::Texture, mobies::KEY_MASK};
use rayon::prelude::*;
use std::collections::HashMap;

struct Job {
	key: u32,
	slots: Vec<(u32, u32)>,
	#[cfg(feature = "scene-winner")]
	page: Option<Plan>,
}

struct Made {
	key: u32,
	slots: Vec<Ready>,
	#[cfg(feature = "scene-winner")]
	page: Option<Paint>,
}

impl Job {
	fn build(&self, at: pixels::Epoch, level: Option<usize>, textures: &impl crate::viewer::gpu::plan64::TextureSet,
		shared: &mut slot_pixels::Shared) -> Option<Made> {
		let t = textures.get(&self.key);
		let mut prepare_slots = || {
			if self.slots.is_empty() { return Vec::new(); }
			let _span = (crate::devtune::f32("paint_prime", 0.) > 0.5)
				.then(|| crate::viewer::profile::span("paint_slots"));
			slot_pixels::group(at, level, &self.slots, t, shared)
		};
		#[cfg(feature = "scene-winner")]
		let (page, slots) = match (&self.page, t) {
			(Some(p), Some(t)) if !self.slots.is_empty() && t.rgba.len() >= 65536
				&& crate::devtune::f32("paint_live", 0.) > 0.5 =>
			{
				// Neither producer has acquired a store entry yet. Join before
				// leaving the job, retaining the original ordered commit.
				let (slots, page) = rayon::join(prepare_slots, || p.prepare(t));
				(Some(page?), slots)
			}
			(Some(p), Some(t)) => (Some(p.prepare(t)?), prepare_slots()),
			_ => (None, prepare_slots()),
		};
		#[cfg(not(feature = "scene-winner"))]
		let slots = prepare_slots();
		Some(Made {
			key: self.key,
			slots,
			#[cfg(feature = "scene-winner")]
			page,
		})
	}
}

impl Gpu {
	pub fn replace_body_textures(&mut self, keys: &[u32], textures: &impl crate::viewer::gpu::plan64::TextureSet) {
		if keys.is_empty() || self.scene.is_none() {
			return;
		}
		if pixels::enabled("refresh_batch") && pixels::local() {
			let at = pixels::epoch();
			let _span = crate::viewer::profile::span("refresh_slot");
			let result = pixels::attempt(|| self.prepare_repaints(at, keys, textures));
			if at != pixels::epoch() {
				return;
			}
			if let Some(Some(made)) = result {
				self.commit_repaints(made, textures);
				return;
			}
		}
		for &key in keys {
			let _span = crate::viewer::profile::span("refresh_slot");
			self.replace_texture_slots(key, textures);
		}
	}

	fn prepare_repaints(&self, at: pixels::Epoch, keys: &[u32], textures: &impl crate::viewer::gpu::plan64::TextureSet) -> Option<Vec<Made>> {
		let _span = crate::viewer::profile::span("refresh_pixels");
		let mut jobs: Vec<_> = keys
			.iter()
			.map(|&key| Job {
				key,
				slots: Vec::new(),
				#[cfg(feature = "scene-winner")]
				page: self.metalenv.studio.winner.as_ref().and_then(|stage| stage.repaint_plan(key)),
			})
			.collect();
		let prime = slot_pixels::priming();
		// A single replacement cannot alias a second job. Preserve the
		// scene's iteration order, omitting the index, grouping and sort.
		if let [job] = jobs.as_mut_slice() && crate::devtune::f32("paint_prime", 0.) > 0.5 {
			let key = job.key;
			for &slot in self.scene.as_ref()?.tex_slots.keys() {
				if slot & KEY_MASK == key {
					job.slots.push((slot, slot));
				}
			}
			return Some(vec![job.build(at, self.metalenv.studio.level, textures, &mut slot_pixels::Shared::new(prime))?]);
		}
		let indices: HashMap<_, _> = keys.iter().enumerate().map(|(i, &k)| (k, i)).collect();
		for &slot in self.scene.as_ref()?.tex_slots.keys() {
			if let Some(&i) = indices.get(&(slot & KEY_MASK)) {
				jobs[i].slots.push((slot, slot));
			}
		}
		let level = self.metalenv.studio.level;
		let groups = pixels::groups(jobs.iter().map(|j| (false, textures.get(&j.key))));
		let mut results: Vec<_> = groups
			.par_iter()
			.flat_map_iter(|indices| {
				let jobs = &jobs;
				let mut shared = slot_pixels::Shared::new(prime);
				indices.iter().map(move |&i| (i, jobs[i].build(at, level, textures, &mut shared)))
			})
			.collect();
		results.sort_unstable_by_key(|r| r.0);
		results.into_iter().map(|(_, made)| made).collect()
	}

	fn commit_repaints(&mut self, made: Vec<Made>, textures: &impl crate::viewer::gpu::plan64::TextureSet) {
		let _span = crate::viewer::profile::span("refresh_gpu");
		let Some(mut scene) = self.scene.take() else { return };
		let mut ctx = None;
		for job in made {
			let key = job.key;
			#[cfg(feature = "scene-winner")]
			if let (Some(stage), Some(page)) = (&mut self.metalenv.studio.winner, job.page) {
				stage.paint(&self.queue, key, page);
			}
			let t = textures.get(&key);
			let mut binds = HashMap::new();
			for r in job.slots {
				let i = scene.tex_slots[&r.slot_key];
				let id = (r.wrap, r.chain.is_some());
				let bind = binds.entry(id).or_insert_with(|| {
					if let Some(b) = self.rewrite(&scene, key, i, t, &r) {
						return b;
					}
					let ctx = ctx.get_or_insert_with(|| self.ctx());
					*ctx.tex_log.borrow_mut() = Some(HashMap::new());
					let sampler = if r.wrap == 0 {
						&ctx.sampler
					} else {
						&ctx.wrap_samplers[r.wrap as usize - 1]
					};
					let b = match &r.chain {
						Some(c) => ctx.upload_chain(c, sampler),
						None => ctx.upload_mips(t, sampler, r.mips.as_deref()),
					};
					ctx.orig_extra(&b, key, sampler);
					match ctx.tex_log.borrow_mut().take().and_then(|mut m| m.remove(&b)) {
						Some(v) => scene.live_tex.insert((key, id), (b.clone(), v)),
						None => scene.live_tex.remove(&(key, id)),
					};
					b
				});
				scene.tie_alpha.forget(i);
				scene.tie_alpha.prop_bounds(i, r.alpha);
				scene.bind_groups[i] = bind.clone();
				scene.slot_words[i] = r.word;
				scene.clear_tex[i] = r.clear;
			}
		}
		self.scene = Some(scene);
	}

	fn rewrite(&self, scene: &Scene, key: u32, i: usize, t: Option<&Texture>, r: &Ready) -> Option<wgpu::BindGroup> {
		let (b, view) = scene.live_tex.get(&(key, (r.wrap, r.chain.is_some())))?;
		let levels = r.chain.as_ref().map(|c| c.as_slice());
		(*b == scene.bind_groups[i] && write_levels(&self.queue, view.texture(), t, levels, r.wrap, r.mips.as_deref())).then(|| b.clone())
	}
}

use crate::texpack::veil;
use std::sync::Arc;

pub struct Replacement {
	pub key: u32,
	pub source: Option<Arc<Texture>>,
	pub image: Texture,
	pub ram: bool,
}

impl Replacement {
	fn prepare(&self, textures: &impl crate::viewer::gpu::plan64::TextureSet) -> Option<Texture> {
		let old = textures.get(&self.key);
		let source = self.source.as_deref().or(old);
		// Equal inputs cannot require alpha repair.
		if source.is_some_and(|p| p.w == self.image.w && p.h == self.image.h && p.rgba == self.image.rgba) {
			return None;
		}
		veil::repaired(self.key, source?, &self.image)
	}
}

pub fn repair_alpha(swaps: &mut [Replacement], textures: &impl crate::viewer::gpu::plan64::TextureSet) {
	if swaps.is_empty() {
		return;
	}
	let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
		swaps.par_iter().map(|s| s.prepare(textures)).collect::<Vec<_>>()
	}));
	match made {
		Ok(images) => {
			for (s, image) in swaps.iter_mut().zip(images) {
				if let Some(image) = image {
					s.image = image;
				}
			}
		}
		Err(_) => {
			for s in swaps {
				if let Some(t) = s.source.as_deref().or_else(|| textures.get(&s.key)) {
					veil::keep(s.key, t, &mut s.image);
				}
			}
		}
	}
}
