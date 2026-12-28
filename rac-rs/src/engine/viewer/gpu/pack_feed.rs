//! What a game pack feeds the loaded scene while the game runs (engine split stage E5). R&C2 decodes the classes its
//! game builds in RAM (weapons, armor, effects) and reads their textures from GS memory (gsfull::texreq) only once the game has
//! uploaded them: their face keys get texture slots here, so `append_props` / `regrow_props` can then place those classes. And
//! R&C2's ties take the colours the game sends each field (rac2/tiecol.rs) instead of colours baked at load.

mod fresh;
use super::tex_ready::Ready;
use super::*;

fn slot_for(key: u32) -> u32 {
	let kcode = if super::k_slot(key) { key >> crate::mobies::K_CODE_SHIFT } else { 0 };
	key & (crate::mobies::KEY_MASK | 3 << crate::shrubs::WRAP_SHIFT) | kcode << crate::mobies::K_CODE_SHIFT
}

fn refreshing(keys: &[u32], old: &HashSet<u32>) -> bool {
	!old.is_empty() && keys.iter().any(|&key| old.contains(&slot_for(key)))
}

fn slot_requests(keys: &[u32], textures: &impl crate::viewer::gpu::plan64::TextureSet, slots: &HashMap<u32, usize>, old: &mut HashSet<u32>) -> (Vec<(u32, u32)>, Vec<u32>) {
	let mut again = Vec::new();
	let mut fresh: Vec<(u32, u32)> = Vec::new();
	for &key in keys {
		let slot_key = slot_for(key);
		let tex = key & crate::mobies::KEY_MASK;
		if slots.contains_key(&slot_key) {
			if old.remove(&slot_key) && textures.contains_key(&tex) && !again.contains(&tex) {
				again.push(tex);
			}
			continue;
		}
		if !fresh.iter().any(|f| f.1 == slot_key) {
			fresh.push((key, slot_key));
		}
	}
	(fresh, again)
}

/// [b159 V2b-2] Writes the levels `SceneCtx::upload_slot` would make for `t` (its own `chain`, else the box mips of the scene sampler, none
/// for a wrap sampler) into `tex`. False, nothing written: another size or number of levels.
pub(super) fn write_levels(q: &crate::viewer::GatedQueue, tex: &wgpu::Texture, t: Option<&Texture>, chain: Option<&[Texture]>, wrap: u32, mips: Option<&super::slot_pixels::Mips>) -> bool {
	let Some(t) = t else { return false };
	let full = |w: usize, h: usize| 32 - (w.max(h) as u32).leading_zeros();
	let n = chain.map_or(if wrap == 0 { full(t.w, t.h) } else { 1 }, |c| c.len() as u32);
	if (tex.width(), tex.height(), tex.mip_level_count()) != (t.w as u32, t.h as u32, n) || chain.is_some_and(|c| (c[0].w, c[0].h) != (t.w, t.h)) {
		return false;
	}
	plan64::body_install::note_write(tex);
	let put = |level: u32, w: u32, h: u32, px: &[[u8; 4]]| {
		let to = wgpu::TexelCopyTextureInfo { texture: tex, mip_level: level, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All };
		q.write_texture(to, bytemuck::cast_slice(px), wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(h) }, wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 });
	};
	match chain {
		Some(c) => c.iter().enumerate().for_each(|(k, m)| put(k as u32, m.w as u32, m.h as u32, &m.rgba)),
		None => {
			put(0, t.w as u32, t.h as u32, &t.rgba);
			if wrap == 0 {
				let made;
                let levels = match mips {
                    Some(m) => m,
                    None => { made = crate::viewer::targets::mip_chain(t); &made }
                };
                levels.iter().enumerate().for_each(|(k, (w, h, px))| put(k as u32 + 1, *w, *h, px));
			}
		}
	}
	true
}

impl Gpu {
	/// Gives each face key of `keys` whose draw slot (`mobies::SLOT_MASK`: texture, CLAMP wrap, moby TEX1 K code) the scene has
	/// none for yet its slot, uploaded as the scene build does (`SceneCtx::batch`; textures by `KEY_MASK` key): the bind group, its
	/// moby draw word and see-through flag. Slots added here are not in the bindless array (ties and shrubs only) and take no
	/// texture-pack replacement. Returns the number of slots added (0 without a scene).
	pub fn add_texture_slots(&mut self, keys: &[u32], textures: &impl crate::viewer::gpu::plan64::TextureSet) -> usize {
		self.feed_slots(keys, textures, |_, _| None)
	}

	pub fn add_body_textures(&mut self, keys: &[u32], pages: &[(u32, bool)], textures: &impl crate::viewer::gpu::plan64::TextureSet) -> usize {
		let stamp = (super::slot_pixels::priming() && super::slot_pixels::enabled()).then(super::pixels::epoch);
		let stale = || stamp.is_some_and(|at| at != super::pixels::epoch());
		#[cfg(feature = "scene-winner")]
		{
			use crate::viewer::studio::winner::pages::early::pair;
			if pair::enabled() && self.metalenv.studio.winner.is_some() && self.scene.as_ref().is_some_and(|s| !refreshing(keys, &s.old_slots)) {
				let generation = crate::serve::generation();
				let mut made = None;
				let n = self.feed_slots(keys, textures, |g, some| {
					if !pair::current(generation) {
						return None;
					}
					let stage = g.metalenv.studio.winner.as_ref()?;
					let batch = stage.body_pages(pages, textures)?;
					let level = g.metalenv.studio.level;
					let batch_slots = super::slot_pixels::enabled();
					let (ready, result) = batch.join(some.len(), || super::slot_pixels::fresh(batch_slots, level, some, textures));
					made = Some(result);
					Some(ready)
				});
				if !pair::current(generation) || stale() {
					return n;
				}
				if let Some(batch) = made {
					batch.publish();
				} else {
					self.prepare_pages(pages, textures);
				}
				return n;
			}
		}
		let n = self.add_texture_slots(keys, textures);
		if !stale() { self.prepare_pages(pages, textures); }
		n
	}

	fn feed_slots(&mut self, keys: &[u32], textures: &impl crate::viewer::gpu::plan64::TextureSet, first: impl FnOnce(&Self, &[(u32, u32)]) -> Option<Vec<Ready>>) -> usize {
		let Some(mut scene) = self.scene.take() else { return 0 };
		let batch = super::slot_pixels::enabled();
		let at = super::pixels::epoch();
		let defer = batch && fresh::enabled(&self.queue) && !refreshing(keys, &scene.old_slots);
		let (fresh, again) = slot_requests(keys, textures, &scene.tex_slots, &mut scene.old_slots);
		if !fresh.is_empty() {
			let _s = super::profile::span("tex_slots");
			// A batch builds only CPU data and keeps paired pages private.
			// Leave the previous submit running until the first upload.
			let prime = batch && super::slot_pixels::priming();
			let mut context = if prime { None } else { Some(self.ctx()) };
			let mut first = Some(first);
			let count = if batch { fresh.len() } else { super::tex_ready::AT_ONCE };
			for some in fresh.chunks(count) {
				let ready = first.take().and_then(|f| f(self, some)).unwrap_or_else(|| {
					let _s = super::profile::span("tex_ready");
					super::slot_pixels::fresh(batch, self.metalenv.studio.level, some, textures)
				});
				// Only the primed single batch can enter here without a
				// context. Keep the epoch check after queue selection (and
				// any required wait), before publishing the first slot.
				let ctx = context.get_or_insert_with(|| {
					if defer && again.is_empty() && fresh::fits(self, &ready, textures) {
						return self.ctx_for_fresh();
					}
					let _wait = super::profile::span("tex_slots_gate");
					self.ctx()
				});
				if batch && at != super::pixels::epoch() {
					scene.old_slots.extend(scene.tex_slots.keys().copied().filter(|k| again.contains(&(k & crate::mobies::KEY_MASK))));
					self.scene = Some(scene);
					return 0;
				}
				let _gpu = super::profile::span("tex_slots_gpu");
				for r in ready {
					let tex = r.key & crate::mobies::KEY_MASK;
					let sampler = if r.wrap != 0 { &ctx.wrap_samplers[r.wrap as usize - 1] } else { &ctx.sampler };
					let bind = match &r.chain {
						Some(c) => ctx.upload_chain(c, sampler),
						None => ctx.upload_mips(textures.get(&tex), sampler, r.mips.as_deref()),
					};
					scene.bind_groups.push(bind);
					scene.tex_slots.insert(r.slot_key, scene.bind_groups.len() - 1);
					scene.tie_alpha.prop_bounds(scene.bind_groups.len() - 1, r.alpha);
					scene.slot_words.push(r.word);
					scene.clear_tex.push(r.clear);
				}
			}
		}
		let n = fresh.len();
		self.scene = Some(scene);
		self.replace_body_textures(&again, textures);
		if batch { textures.slots_fed(); }
		n
	}

	/// The scene stays while the game's run begins anew: the pack numbers its texture keys from `first` on again, so what a slot of such a key
	/// shows is another body's picture. The next `add_texture_slots` that names the key uploads the new one.
	pub fn forget_run_textures(&mut self, first: u32) {
		plan64::body_install::legacy_changed();
		super::pixels::reset();
		let Some(scene) = &mut self.scene else { return };
		scene.old_slots = scene.tex_slots.keys().copied().filter(|k| k & crate::mobies::KEY_MASK >= first).collect();
	}

	/// The texels of texture key `tex` (`KEY_MASK` key) changed (R&C2's GS textures, refreshed from VRAM): every slot the scene
	/// has for it is uploaded again in place (bind group, moby draw word, see-through flag), so the key keeps its one slot.
	/// Returns the number of slots replaced (0 without a scene or a slot).
	pub fn replace_texture_slots(&mut self, tex: u32, textures: &impl crate::viewer::gpu::plan64::TextureSet) -> usize {
		let Some(mut scene) = self.scene.take() else { return 0 };
		let mut ctx = None; // [b159 V2b-2] made only for a new texture (it waits for the present thread's submit)
		let t = textures.get(&tex);
        #[cfg(feature="scene-winner")]
        if let (Some(stage),Some(image))=(&mut self.metalenv.studio.winner,t) {
            stage.refresh_page(&self.queue,tex,image);
        }
        let slots: Vec<(u32, usize)> = scene.tex_slots.iter().filter(|(k, _)| **k & crate::mobies::KEY_MASK == tex).map(|(&k, &i)| (k, i)).collect();
		// What every slot of this texture shares is decided once (the metal hash and the see-through count scan all texels): the
		// flag, the clear bit, and the bind group per (wrap, has a chain) - the same texels in the same sampler.
		if slots.is_empty(){ self.scene=Some(scene); return 0; }
        let flag = {let _s=super::profile::span("props_hash");
            crate::viewer::studio::actor_surface(self.metalenv.studio.level,t)};
		let clear = slots.first().map(|&(k, _)| clear_slots(&[(k, 0)].into_iter().collect(), 1, textures)[0]);
		let mut binds: Vec<((u32, bool), wgpu::BindGroup)> = Vec::new();
		for &(slot_key, i) in &slots {
			let wrap = (slot_key >> crate::shrubs::WRAP_SHIFT) & 3;
			let kcode = slot_key >> crate::mobies::K_CODE_SHIFT;
			let chain = moby_chain(slot_key, t).filter(|_| kcode != 0);
			let id = (wrap, chain.is_some());
			let bind = match binds.iter().find(|b| b.0 == id) {
				Some(b) => b.1.clone(),
				None => {
					let levels = chain.as_ref().map(|c| c.as_slice());
					// [b159 V2b-2] The same size and level count: the new texels go into the texture the slot has (bind group, view and
					// bindless array stay valid); it was a new texture, view and bind group for every change.
					let kept = scene.live_tex.get(&(tex, id)).filter(|(b, _)| *b == scene.bind_groups[i]);
					let b = if let Some((b, _)) = kept.filter(|(_, v)| write_levels(&self.queue, v.texture(), t, levels, wrap, None)) {
						b.clone()
					} else {
						let ctx = ctx.get_or_insert_with(|| self.ctx());
						*ctx.tex_log.borrow_mut() = Some(HashMap::new());
						let b = ctx.upload_slot(tex, t, levels, wrap, false);
						match ctx.tex_log.borrow_mut().take().and_then(|mut m| m.remove(&b)) {
							Some(v) => scene.live_tex.insert((tex, id), (b.clone(), v)),
							None => scene.live_tex.remove(&(tex, id)),
						};
						b
					};
					binds.push((id, b.clone()));
					b
				}
			};
			scene.tie_alpha.forget(i);
            scene.tie_alpha.prop(i,t,chain.as_ref().map(|c|c.as_slice()));
			scene.bind_groups[i] = bind;
			scene.slot_words[i] = moby_word_for(slot_key, chain.as_deref()) | flag;
			scene.clear_tex[i] = clear.unwrap_or(false);
		}
		self.scene = Some(scene);
		slots.len()
	}

	/// Replaces tie `at`'s slot colours (`LitTie::cols`, same length; 128 = 1.0): the drawn LOD is recoloured from them in
	/// `cull_ties`, as after `relight`. False without a scene, for an unknown tie or a length that differs.
	pub fn set_tie_colours(&mut self, at: usize, cols: &[[f32; 4]]) -> bool {
		let Some(scene) = &mut self.scene else { return false };
		let Some(c) = scene.tie_cols.get_mut(at).filter(|c| c.len() == cols.len()) else { return false };
		c.copy_from_slice(cols);
		scene.tie_stale[at] = [true; 3];
		if let Some(g) = &mut scene.tie_gpu {
			g.caps_dirty.push(at);
		}
		true
	}

	/// [PC] b59 T, b60 T: tie `at` was moved at run time by the game (R&C2's moving trucks rewrite tie instance matrices). `xf` is
	/// the affine from the tie's FILE placement to its current one (`Affine`); None = back at the file place. Cheap enough to call
	/// at every redraw (frame smoothing hands the blend of two fields): it keeps the tie's file vertices on the first move
	/// (`tiegpu::TieHome`), moves its cull sphere and sun-shadow boxes, and leaves the vertices to `cull_ties` (`place_moved`), which
	/// places only the LOD it draws (LOD 0 for an undrawn tie: the sun shadows cast with it), once per new affine. While away from
	/// its file place the tie stays on the CPU vertex rewrite (`TieGpu::hold`). Back home, the LODs placed elsewhere are written back
	/// at once. What stays at the file place: the tie's occlusion bytes (by record, as retail's), the dynamic-light assignment
	/// (`LitWorld`, built at load), the baked vertex colours (`tie_cols`: the game's own per-field colours, R&C2 tiecol.rs, do
	/// follow), anything a game built from the placements at load (R&C2's vegetation cover). A game that never calls this keeps
	/// every tie and every cull pass as built. False without a scene or for an unknown tie.
	pub fn move_tie(&mut self, at: usize, xf: Option<&Affine>) -> bool {
		let _s = super::profile::span("move_tie");
		let Some(scene) = &mut self.scene else { return false };
		if at >= scene.tie_cull.len() || at >= scene.tie_vranges.len() {
			return false;
		}
		let Some(a) = xf else {
			scene.ground.keep.set_tie(at, crate::viewer::groundfx::keep_clear::TIE_MOVED, false); // [b110 K] m5: home: its snow keep faces again
			if let Some(h) = scene.tie_home.remove(&at) {
				if let Some(g) = &scene.tie_gpu {
					g.flush_pending(&self.device, &self.queue);
				}
				go_home(scene, &self.queue, at, h);
			}
			return true;
		};
		if !scene.tie_home.contains_key(&at) {
			scene.ground.keep.set_tie(at, crate::viewer::groundfx::keep_clear::TIE_MOVED, true); // [b110 K] m5: no load-time snow hole
			let vr = scene.tie_vranges[at].clone();
			let (b, m, v) = (&scene.tie_base, &scene.tie_morph, &scene.tie_verts);
			let home = super::tiegpu::TieHome {
				base: std::array::from_fn(|l| b[vr[l].clone()].to_vec()),
				morph: std::array::from_fn(|l| m[vr[l].clone()].to_vec()),
				normal: std::array::from_fn(|l| v[vr[l].clone()].iter().map(|v| v.normal).collect()),
				cull: scene.tie_cull[at],
				boxes: scene.sun_bb.ties.get(at).copied().unwrap_or([None; 3]),
				gpu_ok: scene.tie_gpu.as_mut().map_or([false; 3], |g| g.hold(at)),
				want: *a,
				nrm: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
				placed: [None; 3],
			};
			scene.tie_home.insert(at, home);
			// A newly moved tie: the next cull pass picks every tie again (later moves are picked by `moved_picks`).
			scene.tie_pass = None;
		}
		let h = scene.tie_home.get_mut(&at).expect("inserted above");
		h.want = *a;
		h.nrm = normal_matrix(a);
		scene.tie_cull[at] = moved_cull(a, &h.cull);
		if let Some(b) = scene.sun_bb.ties.get_mut(at) {
			*b = h.boxes.map(|x| x.map(|x| moved_box(a, &x)));
		}
		// [b68 T] The skip key stays: `cull_ties` picks the moved ties again on its own (`moved_picks`).
		true
	}

	/// [PC] The game's own standing surface of a tie it can move, wherever it is now: `body` = the thing it belongs to, the same for all ties on
	/// it; `tris` = its triangles at the tie's FILE place, counter-clockwise from above. A model of ours whose floor lies higher goes down.
	pub fn stand_tie(&mut self, at: usize, body: u32, tris: std::sync::Arc<Vec<[[f32; 3]; 3]>>) -> bool {
		let Some(s) = self.scene.as_mut().filter(|s| at < s.tie_cull.len()) else { return false };
		s.tie_stand.insert(at, (body, tris));
		true
	}

	/// [PC] b77 K: hides tie `at` (`hidden`) or shows it again, as a game's own tie draw skips a tie it flags at run time (R&C2:
	/// tie record +0x1e bit 4). A hidden tie is not picked by `cull_ties` (`tie_choice`: no main or mirror draw, also with Culling
	/// Off), casts no sun or fire shadow, is left out of the sky map and its moved place (`move_tie`) is not written while hidden;
	/// everything else about it (its move, LOD state, colours) stays. Only a change costs: the next cull pass runs whole once. A game
	/// that never calls this keeps an empty flag list (no tie hidden, no cost). False without a scene or for an unknown tie.
	pub fn hide_tie(&mut self, at: usize, hidden: bool) -> bool {
		let Some(scene) = &mut self.scene else { return false };
		if at >= scene.tie_cull.len() {
			return false;
		}
		if scene.tie_hid.get(at).copied().unwrap_or(false) != hidden {
			scene.tie_hid.resize(scene.tie_cull.len(), false);
			scene.tie_hid[at] = hidden;
			scene.ground.keep.set_tie(at, crate::viewer::groundfx::keep_clear::TIE_HIDDEN, hidden); // [b110 K] m5
			scene.tie_hid_gen = scene.tie_hid_gen.wrapping_add(1);
			scene.tie_pass = None;
		}
		true
	}
}

/// [PC] b77 K: whether a game hides tie `i` (`Gpu::hide_tie`).
pub(in crate::viewer) fn tie_hidden(scene: &Scene, i: usize) -> bool {
	scene.tie_hid.get(i).is_some_and(|&h| h)
}

/// [PC] b60 T: tie `at` is back at its file place: each LOD placed elsewhere gets its file vertices again (positions at the range's
/// current Q, normals) and is written whole; the cull record, the shadow boxes and the GPU rewrite come back.
fn go_home(scene: &mut Scene, queue: &GatedQueue, at: usize, h: super::tiegpu::TieHome) {
	let vr = scene.tie_vranges[at].clone();
	for lod in 0..3 {
		let r = vr[lod].clone();
		if h.placed[lod].is_none() || r.is_empty() {
			continue;
		}
		let q = Some(scene.tie_q[at][lod]).filter(|q| q.is_finite()).unwrap_or(0.0);
		for (j, k) in r.clone().enumerate() {
			(scene.tie_base[k], scene.tie_morph[k]) = (h.base[lod][j], h.morph[lod][j]);
			scene.tie_verts[k].pos = ties::morphed(scene.tie_base[k], scene.tie_morph[k], q);
			scene.tie_verts[k].normal = h.normal[lod][j];
		}
		queue.write_buffer(&scene.ties.vbuf, (r.start * std::mem::size_of::<Vertex>()) as u64, bytemuck::cast_slice(&scene.tie_verts[r]));
	}
	scene.tie_cull[at] = h.cull;
	if let Some(b) = scene.sun_bb.ties.get_mut(at) {
		*b = h.boxes;
	}
	if let Some(g) = scene.tie_gpu.as_mut() {
		g.release(at, h.gpu_ok);
	}
	scene.tie_pass = None;
}

/// [PC] b68 T: the moved ties' picks of a pass whose other inputs did not change (`cull_ties`' skip key): (tie, LOD, Q) of each
/// drawn moved tie in tie order, None when any of them changes its LOD or whether it is drawn (then the whole pass runs: the draw
/// list changes) or no tie was ever moved. `choice` is `cull_ties`' pick of one tie.
pub(in crate::viewer) fn moved_picks(scene: &Scene, choice: impl Fn(&Scene, usize) -> Option<(usize, f32)>) -> Option<Vec<(usize, usize, f32)>> {
	if scene.tie_home.is_empty() || scene.tie_lod.len() != scene.tie_cull.len() {
		return None;
	}
	let mut ids: Vec<usize> = scene.tie_home.keys().copied().collect();
	ids.sort_unstable();
	same_lods(&ids, &scene.tie_lod, |i| choice(scene, i))
}

/// `moved_picks` on plain data: per tie of `ids` (ascending) its pick against the LOD the last pass drew it with (`u8::MAX` = not
/// drawn).
pub(in crate::viewer) fn same_lods(ids: &[usize], lod_now: &[u8], choice: impl Fn(usize) -> Option<(usize, f32)>) -> Option<Vec<(usize, usize, f32)>> {
	let mut out = Vec::with_capacity(ids.len());
	for &i in ids {
		let c = choice(i);
		if c.map_or(u8::MAX, |(l, _)| l as u8) != *lod_now.get(i)? {
			return None;
		}
		if let Some((lod, q)) = c {
			out.push((i, lod, q));
		}
	}
	Some(out)
}

/// [PC] b60 T, b68 T, from `cull_ties` after its pick (only when some tie was moved): each moved tie's drawn LOD (LOD 0 when undrawn:
/// the sun shadows and the sky map cast with it) whose vertices are not at the tie's current affine yet is placed there: geomorph
/// base and delta from the file ones, the position at the range's Q (as the rewrite's `morphed`), the normal turned. The range then
/// only has to go up: when the pass has a rewrite job for it, the job keeps its colour work (positions are done); when not, a
/// colour job is made only where the colours are due anyway (stale, never rewritten whole, or last written by the GPU rewrite:
/// `TieGpu::route`), else the range is listed in `writes` and goes up with the pass's merged writes. A moved tie whose affine did
/// not change since its LOD was placed costs one compare. Jobs end in vertex order (the rewrite runs in parallel and the writes
/// merge only then). Returns the LODs placed, their vertices, the time (RAC_TIE_MOVE_STATS=1) and the write-only ranges.
pub(in crate::viewer) fn place_moved(scene: &mut Scene, jobs: &mut Vec<super::tiegpu::Job>, gcheck: bool) -> ((usize, usize, Option<std::time::Duration>), Vec<std::ops::Range<usize>>) {
	use super::culling::move_card;
	use super::tiegpu::Placement;
	let _s = super::profile::span("ct_moved");
	let t0 = moved_stats_on().then(std::time::Instant::now);
	let mut todo: Vec<(usize, usize)> = scene
		.tie_home
		.iter()
		.filter_map(|(&at, h)| {
			let lod = scene.tie_lod.get(at).copied().filter(|&l| l < 3).unwrap_or(0) as usize;
			// [b77 K] A hidden tie is placed when it is shown again (`hide_tie` makes that pass run).
			(h.placed[lod] != Some(h.want) && !scene.tie_vranges[at][lod].is_empty() && !tie_hidden(scene, at)).then_some((at, lod))
		})
		.collect();
	todo.sort_unstable_by_key(|&(at, lod)| scene.tie_vranges[at][lod].start);
	let mut writes = Vec::new();
	let mut qs = Vec::with_capacity(todo.len());
	for &(at, lod) in &todo {
		let q = match jobs.iter().position(|j| j.0 == at && j.1 == lod) {
			Some(p) => {
				// Held on the CPU (`TieGpu::hold`); the positions are written below at the job's Q.
				(jobs[p].3, jobs[p].5) = (false, false);
				jobs[p].2
			}
			None => {
				let q = Some(scene.tie_q[at][lod]).filter(|q| q.is_finite()).unwrap_or(0.0);
				let mut job = (at, lod, q, false, scene.tie_stale[at][lod] || !scene.tie_full[at][lod], false);
				if let Some(g) = scene.tie_gpu.as_mut() {
					job = g.route(job, scene.tie_fat[at][lod], gcheck);
				}
				if colour_job(job) {
					(job.3, job.5) = (false, false);
					scene.tie_q[at][lod] = q;
					scene.tie_stale[at][lod] = false;
					scene.tie_full[at][lod] = true;
					jobs.push(job);
				} else {
					writes.push(scene.tie_vranges[at][lod].clone());
				}
				q
			}
		};
		qs.push(q);
	}
	jobs.sort_by_key(|j| scene.tie_vranges[j.0][j.1].start);
	let ranges: Vec<std::ops::Range<usize>> = todo.iter().map(|&(at, lod)| scene.tie_vranges[at][lod].clone()).collect();
	let verts: usize = ranges.iter().map(|r| r.len()).sum();
	let card = scene.tie_gpu.as_ref().is_some_and(|g| g.move_card) && !writes.is_empty();
	{
		let homes: Vec<&super::tiegpu::TieHome> = todo.iter().map(|(at, _)| &scene.tie_home[at]).collect();
		let pieces = split_ranges(&mut scene.tie_base, &ranges).into_iter().zip(split_ranges(&mut scene.tie_morph, &ranges)).zip(split_ranges(&mut scene.tie_verts, &ranges));
		let place = |k: usize, ((b, m), v): ((&mut [[f32; 3]], &mut [[f32; 3]]), &mut [Vertex])| {
			let (h, lod, q) = (homes[k], todo[k].1, qs[k]);
			// Only write-only ranges have current colours in both copies.
			let mut send = card && writes.binary_search_by_key(&ranges[k].start, |r| r.start).is_ok();
			let mut mode = Placement::PositionsAndNormals;
			if send {
				let translated = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| move_card::translate(h, lod, q, b, m, v)));
				match translated {
					Ok(Some(p)) if !gcheck => return Some(p),
					Ok(Some(p)) => mode = p,
					Ok(None) => {}
					Err(_) => send = false, // restore below and keep the original writes
				}
			}
			for j in 0..b.len() {
				let base = affine_point(&h.want, h.base[lod][j]);
				let morph = affine_dir(&h.want, h.morph[lod][j]);
				let pos = ties::morphed(base, morph, q);
				if gcheck && mode != Placement::PositionsAndNormals
					&& (b[j].map(f32::to_bits) != base.map(f32::to_bits) || m[j].map(f32::to_bits) != morph.map(f32::to_bits)
						|| v[j].pos.map(f32::to_bits) != pos.map(f32::to_bits)) {
					super::tiegpu::mirror_mismatch(todo[k].0, lod, j);
				}
				(b[j], m[j], v[j].pos) = (base, morph, pos);
				v[j].normal = turn_normal(&h.nrm, h.normal[lod][j]);
			}
			send.then_some(mode)
		};
		// A few small LODs are placed here, not through the frame worker pool's fork and join.
		let serial = verts < if crate::devtune::f32("small_serial", 1.) > 0.5 { PLACE_SERIAL } else { 3000 };
		if card {
			let modes: Vec<_> = if serial {
				pieces.enumerate().map(|(k, p)| place(k, p)).collect()
			} else {
				pieces.collect::<Vec<_>>().into_par_iter().enumerate().map(|(k, p)| place(k, p)).collect()
			};
			if let Some(g) = scene.tie_gpu.as_mut() {
				move_card::stage(&mut g.moves, &mut writes, &ranges, &modes);
			}
		} else if serial {
			pieces.enumerate().for_each(|(k, p)| { place(k, p); });
		} else {
			pieces.collect::<Vec<_>>().into_par_iter().enumerate().for_each(|(k, p)| { place(k, p); });
		}
	}
	for &(at, lod) in &todo {
		let h = scene.tie_home.get_mut(&at).expect("listed above");
		h.placed[lod] = Some(h.want);
	}
	((todo.len(), verts, t0.map(|t| t.elapsed())), writes)
}

/// [PC] b68 T: below this many vertices `place_moved` places on the render thread.
const PLACE_SERIAL: usize = 12_000;

/// [PC] b68 T: whether a moved tie's range with no job of its own needs one once `TieGpu::route` had its say: its colours are due
/// (`all`: stale, never rewritten whole, or the GPU rewrite wrote it last) or the GPU takes it. Else only its placed vertices go up.
pub(in crate::viewer) fn colour_job(job: super::tiegpu::Job) -> bool {
	job.4 || job.5
}

/// The disjoint pieces `ranges` (ascending, not overlapping) of `v`, in order.
pub(in crate::viewer) fn split_ranges<'a, T>(v: &'a mut [T], ranges: &[std::ops::Range<usize>]) -> Vec<&'a mut [T]> {
	let mut out = Vec::with_capacity(ranges.len());
	let (mut rest, mut at) = (v, 0);
	for r in ranges {
		let (_, tail) = std::mem::take(&mut rest).split_at_mut(r.start - at);
		let (mid, tail) = tail.split_at_mut(r.len());
		out.push(mid);
		(rest, at) = (tail, r.end);
	}
	out
}

/// What `cull_ties` carries from its pick to the end of its buffer writes when some tie was moved: `place_moved`'s answer, the
/// ranges that only go up (`with_writes` takes them) and, with the stats on, the time the placing ended.
pub(in crate::viewer) struct MovedPass {
	placed: (usize, usize, Option<std::time::Duration>),
	writes: Vec<std::ops::Range<usize>>,
	t0: Option<std::time::Instant>,
}

/// `cull_ties` after its pick (ends the pick's span): ties a game moved at run time (`Gpu::move_tie`) get their drawn LOD
/// placed at their current affine. None = no tie was ever moved.
pub(in crate::viewer) fn after_pick(pick: super::profile::Span, scene: &mut Scene, jobs: &mut Vec<super::tiegpu::Job>, gcheck: bool) -> Option<MovedPass> {
	drop(pick);
	if scene.tie_home.is_empty() {
		return None;
	}
	let (placed, writes) = place_moved(scene, jobs, gcheck);
	Some(MovedPass { placed, writes, t0: moved_stats_on().then(std::time::Instant::now) })
}

/// `cull_ties`' write list (ranges of its CPU jobs) with the ranges `place_moved` placed without a job, in vertex order. Without a
/// moved tie the list is returned as it is.
pub(in crate::viewer) fn with_writes(ranges: Vec<std::ops::Range<usize>>, moved: Option<&mut MovedPass>) -> Vec<std::ops::Range<usize>> {
	match moved {
		Some(m) if !m.writes.is_empty() => merge_ranges(ranges, std::mem::take(&mut m.writes)),
		_ => ranges,
	}
}

/// Two lists of disjoint ranges as one, ordered by start.
pub(in crate::viewer) fn merge_ranges(mut a: Vec<std::ops::Range<usize>>, b: Vec<std::ops::Range<usize>>) -> Vec<std::ops::Range<usize>> {
	a.extend(b);
	a.sort_by_key(|r| r.start);
	a
}

/// `cull_ties` after its buffer writes (ends their span): the stats line of a pass with moved ties.
pub(in crate::viewer) fn after_writes(wr: super::profile::Span, moved: Option<MovedPass>, ties: usize, writes: usize) {
	drop(wr);
	if let Some(MovedPass { placed, t0: Some(t0), .. }) = moved {
		moved_note(ties, placed, t0.elapsed(), writes);
	}
}

pub(in crate::viewer) fn moved_stats_on() -> bool {
	static S: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*S.get_or_init(|| std::env::var("RAC_TIE_MOVE_STATS").is_ok_and(|v| v == "1"))
}

/// One cull pass with a moved tie (RAC_TIE_MOVE_STATS=1): the moved ties, `place_moved`'s answer, the whole pass's time, the
/// buffer writes of the pass.
pub(in crate::viewer) fn moved_note(moved: usize, (placed, verts, place): (usize, usize, Option<std::time::Duration>), pass: std::time::Duration, writes: usize) {
	use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
	static N: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];
	let (pu, au) = (place.map_or(0, |d| d.as_micros() as u64), pass.as_micros() as u64);
	for (k, v) in [1, moved as u64, placed as u64, verts as u64, pu, au, writes as u64].into_iter().enumerate() {
		N[k].fetch_add(v, Relaxed);
	}
	N[7].fetch_max(au, Relaxed);
	let n = N[0].load(Relaxed);
	if n % 300 == 0 {
		let g = |k: usize| N[k].load(Relaxed) as f64 / n as f64;
		eprintln!(
			"tie_move: {n} passes, per pass: moved ties {:.1}, LODs placed {:.1}, vertices placed {:.0}, place {:.3} ms, whole cull_ties {:.3} ms (worst of the last 300 {:.3} ms), buffer writes {:.1}",
			g(1),
			g(2),
			g(3),
			g(4) / 1000.0,
			g(5) / 1000.0,
			N[7].swap(0, Relaxed) as f64 / 1000.0,
			g(6)
		);
	}
}

/// [PC] b59 T: a 3x4 affine, column-major as a tie placement (x axis, y axis, z axis, translation), in f64.
pub type Affine = [f64; 12];

/// Point `p` through `a`.
pub(in crate::viewer) fn affine_point(a: &Affine, p: [f32; 3]) -> [f32; 3] {
	let (x, y, z) = (p[0] as f64, p[1] as f64, p[2] as f64);
	std::array::from_fn(|r| (a[r] * x + a[3 + r] * y + a[6 + r] * z + a[9 + r]) as f32)
}

/// Direction `d` through `a`'s linear part.
pub(in crate::viewer) fn affine_dir(a: &Affine, d: [f32; 3]) -> [f32; 3] {
	let (x, y, z) = (d[0] as f64, d[1] as f64, d[2] as f64);
	std::array::from_fn(|r| (a[r] * x + a[3 + r] * y + a[6 + r] * z) as f32)
}

/// A tie's cull record at its file place moved by `a`: the centre as a point, the radius times a bound of `a`'s largest stretch
/// (review b59 R4: the longest axis can be shorter than the stretch of a turned non-uniform scale).
pub(in crate::viewer) fn moved_cull(a: &Affine, c: &ties::TieCull) -> ties::TieCull {
	ties::TieCull { centre: affine_point(a, c.centre), radius: (c.radius as f64 * stretch(a)) as f32, ..*c }
}

/// An upper bound of the largest stretch of `a`'s linear part L: the square root of the largest row sum of |L^T L| (an induced norm
/// bounds the spectral radius). Exact for a turn with a uniform scale, never below the true stretch.
pub(in crate::viewer) fn stretch(a: &Affine) -> f64 {
	// (L^T L)(i, j) = column i . column j.
	let col = |k: usize| [a[3 * k], a[3 * k + 1], a[3 * k + 2]];
	let dot = |x: [f64; 3], y: [f64; 3]| x[0] * y[0] + x[1] * y[1] + x[2] * y[2];
	(0..3).map(|i| (0..3).map(|j| dot(col(i), col(j)).abs()).sum::<f64>()).fold(0.0, f64::max).sqrt()
}

/// The box of `b`'s 8 corners through `a` (holds every point of `b` moved).
pub(in crate::viewer) fn moved_box(a: &Affine, b: &crate::viewer::sunshadow::bounds::Aabb) -> crate::viewer::sunshadow::bounds::Aabb {
	let (mut lo, mut hi) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
	for c in 0..8 {
		let p = std::array::from_fn(|k| if c >> k & 1 == 0 { b.lo[k] } else { b.hi[k] });
		let q = affine_point(a, p);
		for k in 0..3 {
			lo[k] = lo[k].min(q[k]);
			hi[k] = hi[k].max(q[k]);
		}
	}
	crate::viewer::sunshadow::bounds::Aabb { lo, hi }
}

/// The normal matrix of `a` (rows): the inverse transpose of its linear part up to a positive factor (cofactors times the sign of
/// the determinant; `turn_normal` sets the length). The identity for a singular part.
pub(in crate::viewer) fn normal_matrix(a: &Affine) -> [[f64; 3]; 3] {
	// l(row, col) of the column-major linear part.
	let l = |r: usize, c: usize| a[c * 3 + r];
	let cof = |r: usize, c: usize| {
		let (r1, r2, c1, c2) = ((r + 1) % 3, (r + 2) % 3, (c + 1) % 3, (c + 2) % 3);
		l(r1, c1) * l(r2, c2) - l(r1, c2) * l(r2, c1)
	};
	let det: f64 = (0..3).map(|c| l(0, c) * cof(0, c)).sum();
	if !det.is_finite() || det.abs() < 1e-12 {
		return [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
	}
	let s = det.signum();
	std::array::from_fn(|r| std::array::from_fn(|c| s * cof(r, c)))
}

/// Normal `n` through the normal matrix `m`, at `n`'s own length (a zero normal stays zero).
pub(in crate::viewer) fn turn_normal(m: &[[f64; 3]; 3], n: [f32; 3]) -> [f32; 3] {
	let v: [f64; 3] = std::array::from_fn(|r| m[r][0] * n[0] as f64 + m[r][1] * n[1] as f64 + m[r][2] * n[2] as f64);
	let lv = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
	let ln = n.iter().map(|x| *x as f64 * *x as f64).sum::<f64>().sqrt();
	if !(lv > 1e-30 && lv.is_finite()) {
		return n;
	}
	v.map(|x| (x * ln / lv) as f32)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn stale_slots_are_checked_before_removal_and_refreshed_in_order() {
		let wrap = 2 << crate::shrubs::WRAP_SHIFT;
		let k = 3 << crate::mobies::K_CODE_SHIFT;
		let face = 0x10007 | k | wrap;
		let slots = HashMap::from([(5, 0), (3, 1), (5 | wrap, 2), (9, 3)]);
		let mut old = HashSet::from([5, 3, 5 | wrap, 9]);
		let keys = [face, 5 | k, 3, face | crate::mobies::CULL_FRONT, 5 | wrap, 9, face ^ k];
		let textures: HashMap<_, _> = [3, 5].map(|key| (key, Texture { w: 1, h: 1, rgba: vec![[0; 4]] })).into_iter().collect();
		assert!(!refreshing(&[face], &old));
		assert!(refreshing(&keys, &old));
		let (fresh, again) = slot_requests(&keys, &textures, &slots, &mut old);
		assert!(old.is_empty());
		assert_eq!(again, [5, 3]);
		assert_eq!(fresh, [(face, face), (face ^ k, face ^ k)]);
	}

	// A quarter turn about z then a move by (10, 20, 30).
	const TURN: Affine = [0.0, 1.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 10.0, 20.0, 30.0];

	#[test]
	fn affine_point_and_dir_follow_the_column_major_placement() {
		assert_eq!(affine_point(&TURN, [1.0, 0.0, 0.0]), [10.0, 21.0, 30.0]);
		assert_eq!(affine_point(&TURN, [0.0, 2.0, 0.0]), [8.0, 20.0, 30.0]);
		assert_eq!(affine_dir(&TURN, [1.0, 0.0, 5.0]), [0.0, 1.0, 5.0]);
		let id: Affine = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0];
		assert_eq!(affine_point(&id, [154.2, 100.0, 467.3]), [154.2, 100.0, 467.3]);
	}

	#[test]
	fn moved_cull_moves_the_centre_and_scales_the_radius() {
		let c = ties::TieCull { centre: [1.0, 0.0, 0.0], radius: 2.0, dist: 60.0, lod: [10.0, 20.0, 40.0], occ: (3, 4) };
		let m = moved_cull(&TURN, &c);
		assert_eq!(m.centre, [10.0, 21.0, 30.0]);
		assert_eq!(m.radius, 2.0);
		assert_eq!((m.dist, m.lod, m.occ), (60.0, [10.0, 20.0, 40.0], (3, 4)));
		let mut big = TURN;
		big[6..9].copy_from_slice(&[0.0, 0.0, 3.0]);
		assert_eq!(moved_cull(&big, &c).radius, 6.0);
		// A turn with a uniform scale: exact.
		let k = 1.08f64;
		let s: Affine = [0.6 * k, 0.8 * k, 0.0, -0.8 * k, 0.6 * k, 0.0, 0.0, 0.0, k, 1.0, 2.0, 3.0];
		assert!((moved_cull(&s, &c).radius as f64 - 2.0 * k).abs() < 1e-5);
	}

	/// Review b59 R4: a non-uniform scale turned by 45 degrees stretches along the diagonal past every column; the bound covers it.
	#[test]
	fn the_stretch_bound_covers_a_turned_non_uniform_scale() {
		// R(45) diag(2, 1, 1) R(-45) = [[1.5, 0.5], [0.5, 1.5]]: stretch 2, columns sqrt(2.5).
		let a: Affine = [1.5, 0.5, 0.0, 0.5, 1.5, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0];
		assert!((1.5f64 * 1.5 + 0.25).sqrt() < 2.0 - 1e-3);
		assert!(stretch(&a) >= 2.0 - 1e-12, "{}", stretch(&a));
		for k in 0..64 {
			let t = k as f64 * 0.1;
			let u = [t.cos() * t.sin(), t.sin() * t.sin(), t.cos()];
			let v: [f64; 3] = std::array::from_fn(|r| a[r] * u[0] + a[3 + r] * u[1] + a[6 + r] * u[2]);
			let (lv, lu) = ((v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt(), (u[0] * u[0] + u[1] * u[1] + u[2] * u[2]).sqrt());
			assert!(lv <= stretch(&a) * lu + 1e-12);
		}
	}

	/// b68 T: the moved ties' quick pick holds only while each keeps its LOD and draw state.
	#[test]
	fn same_lods_hands_the_picks_until_a_moved_tie_changes_its_lod() {
		let now = [0u8, u8::MAX, 2, 1];
		let picks = |i: usize| [Some((0, 0.25)), None, Some((2, 0.5)), Some((1, 0.0))][i];
		assert_eq!(same_lods(&[0, 1, 2], &now, picks), Some(vec![(0, 0, 0.25), (2, 2, 0.5)]));
		// Tie 3 goes to LOD 2, tie 1 comes into view: the whole pass must run.
		assert_eq!(same_lods(&[3], &now, |_| Some((2, 0.0))), None);
		assert_eq!(same_lods(&[1], &now, |_| Some((0, 0.0))), None);
		// Tie 0 leaves the view.
		assert_eq!(same_lods(&[0], &now, |_| None), None);
		// An index past the last pass's list.
		assert_eq!(same_lods(&[9], &now, |_| None), None);
		assert_eq!(same_lods(&[], &now, |_| None), Some(vec![]));
	}

	/// b68 T: placed ranges are cut out of one array in order, and the write-only ones merge with the jobs' ranges by start.
	#[test]
	fn split_and_merge_keep_the_ranges_in_vertex_order() {
		let mut v: Vec<u32> = (0..20).collect();
		let parts = split_ranges(&mut v, &[2..4, 4..5, 10..13, 19..20]);
		assert_eq!(parts.iter().map(|p| p.to_vec()).collect::<Vec<_>>(), vec![vec![2, 3], vec![4], vec![10, 11, 12], vec![19]]);
		for p in parts {
			p.iter_mut().for_each(|x| *x += 100);
		}
		assert_eq!(&v[..6], &[0, 1, 102, 103, 104, 5]);
		assert_eq!(merge_ranges(vec![0..3, 8..9, 20..30], vec![3..8, 12..15]), vec![0..3, 3..8, 8..9, 12..15, 20..30]);
		assert_eq!(with_writes(vec![1..2], None), vec![1..2]);
	}

	/// b68 T: a moved tie's range with no job of its own gets a colour job only where its colours are due or the GPU takes it.
	#[test]
	fn only_due_colours_make_a_job_for_a_placed_range() {
		assert!(!colour_job((5, 0, 0.5, false, false, false)));
		assert!(colour_job((5, 0, 0.5, false, true, false)));
		assert!(colour_job((5, 0, 0.5, false, false, true)));
	}

	#[test]
	fn moved_box_holds_the_turned_box() {
		let b = crate::viewer::sunshadow::bounds::Aabb { lo: [0.0, 0.0, 0.0], hi: [2.0, 1.0, 1.0] };
		let m = moved_box(&TURN, &b);
		// x -> y, y -> -x, then + (10, 20, 30).
		assert_eq!((m.lo, m.hi), ([9.0, 20.0, 30.0], [10.0, 22.0, 31.0]));
	}

	#[test]
	fn normals_turn_with_the_tie_and_keep_their_length() {
		let m = normal_matrix(&TURN);
		assert_eq!(turn_normal(&m, [1.0, 0.0, 0.0]), [0.0, 1.0, 0.0]);
		assert_eq!(turn_normal(&m, [0.0, 0.0, 0.0]), [0.0, 0.0, 0.0]);
		// A non-uniform scale: the normal of the plane x = y stays perpendicular to it after the stretch, at its own length.
		let s: Affine = [2.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0];
		let n = turn_normal(&normal_matrix(&s), [0.70710677, -0.70710677, 0.0]);
		let along = affine_dir(&s, [1.0, 1.0, 0.0]);
		assert!((n[0] * along[0] + n[1] * along[1] + n[2] * along[2]).abs() < 1e-6);
		assert!(((n[0] * n[0] + n[1] * n[1]).sqrt() - 1.0).abs() < 1e-6);
		// A mirror turns the normal with its face.
		let mirror: Affine = [-1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0];
		assert_eq!(turn_normal(&normal_matrix(&mirror), [1.0, 0.0, 0.0]), [-1.0, 0.0, 0.0]);
	}
}
