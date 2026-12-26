//! Level-pass steps for liquids and effect quads: the oceans (also recorded for the water pass), the textured world quads
//! (sea, pond, river, fogged water) and the FIX-blend strips, the props metal faces and the queue-C water pools.
//! [b106 RVX3-F2] Their vertex / index bytes go through `framebuf::kept_upload`: a frame that sends the same bytes as the last one
//! (camera and effects standing still, a paused world, the frames between two game fields without frame smoothing) writes nothing.

use super::*;
mod clip_bed;

pub(super) fn dump_field()->bool {
    static FIELD:std::sync::OnceLock<Option<u64>>=std::sync::OnceLock::new();
    FIELD.get_or_init(||std::env::var("RAC_QUAD_FIELD").ok()?.parse().ok())
        .is_some_and(|n|n==crate::viewer::framecsv::FIELD.load(std::sync::atomic::Ordering::Relaxed))
}


/// [R3] b70 L / b73 L2: the level terrain texture keys (tex_slots keys without the wrap bits) that are a liquid, with its kind
/// (None = still water, Some = that liquid's look), named by the pack each field (`Gpu::set_terrain_liquids`). Empty = none
/// (R&C1 / R&C2 never set it; R&C1's one terrain liquid goes through `Looks::terrain_liquid`).
static TERRAIN_LIQUIDS: std::sync::RwLock<Vec<(u32, Option<crate::looks::Liquid>)>> = std::sync::RwLock::new(Vec::new());

impl Gpu {
	/// [R3] b70 L / b73 L2 (R3-LIQUID-SHADER): the pack's liquids drawn as level terrain for the current level: (texture key, kind),
	/// kind None = still water retail draws opaque (`OPAQUE_SLOT`), Some(l) = the engine's look of that liquid (`liquid_flow`:
	/// lava / mud / sludge) over the game's own texture and colour. Empty = none.
	pub fn set_terrain_liquids(&self, keys: &[(u32, Option<crate::looks::Liquid>)]) {
		if TERRAIN_LIQUIDS.read().is_ok_and(|k| k.as_slice() == keys) {
			return;
		}
		if let Ok(mut k) = TERRAIN_LIQUIDS.write() {
			*k = keys.to_vec();
		}
	}

	/// [R3 b75 WC] An Enhanced liquid keeps its retail hue and brightness (waterfx/levels.rs `KEEP_COLOUR`): the pack sets it where
	/// its liquids are a retail colour layer (R&C3). Off = R&C1 / R&C2's water and liquid looks unchanged (they never set it).
	pub fn set_liquid_keeps_colour(&self, on: bool) {
		super::waterfx::KEEP_COLOUR.store(on, std::sync::atomic::Ordering::Relaxed);
	}
}

/// [R3 b74 QB] G6: a liquid surface is flat. R&C3 draws more than its lava with the level's VU1 program 10: the shield bubble round
/// Ratchet (level 7, quick saves 312 / 315 / 316) came as fogged quads too, and with the level's liquid look on every fogged run the
/// water pass laid the lava look over the bubble = Ratchet washed white-orange inside it (the PS2 tints him darker; build 72, before
/// level 7 had a liquid look, was right). A quad is flat when its height span is at most 6 % of its width + 3 cm (level 7's lava
/// planes are planar within 2 cm, b73 F); each run keeps only its stretches of flat quads (indices into `pos`, 4 vertices per quad).
fn flat_runs(pos: &[[f32; 3]], runs: Vec<std::ops::Range<usize>>) -> Vec<std::ops::Range<usize>> {
	let flat = |q: usize| {
		let c = &pos[4 * q..4 * q + 4];
		let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
		for v in c {
			for k in 0..3 {
				lo[k] = lo[k].min(v[k]);
				hi[k] = hi[k].max(v[k]);
			}
		}
		let wide = (hi[0] - lo[0]).hypot(hi[1] - lo[1]);
		hi[2] - lo[2] <= 0.06 * wide + 0.03
	};
	let mut out = Vec::new();
	for r in runs {
		let mut start = None;
		for q in r.start..=r.end {
			let ok = q < r.end && 4 * q + 4 <= pos.len() && flat(q);
			match (ok, start) {
				(true, None) => start = Some(q),
				(false, Some(s)) => {
					out.push(s..q);
					start = None;
				}
				_ => {}
			}
		}
	}
	out
}

/// Material runs index the *submitted* quads. Absent textures, opaque cover
/// and the second half of a gain pair never advance this index. Split on
/// height first, retaining the shield/particle flatness guard on mixed passes.
fn surface_runs(pos: &[[f32; 3]], kinds: &[Option<crate::looks::Liquid>]) -> Vec<(std::ops::Range<usize>, crate::looks::Liquid)> {
	let mut out = Vec::new();
	for r in flat_runs(pos, super::waterfx::height_runs(pos)) {
		let mut start = r.start;
		while start < r.end {
			let kind = kinds[start];
			let mut end = start + 1;
			while end < r.end && kinds[end] == kind { end += 1; }
			if let Some(k) = kind { out.push((start..end, k)); }
			start = end;
		}
	}
	out
}

/// Keep regular fogged draws intact. Only the matching quads contribute
/// reflection and wave normals. Indices address the original vertex buffer.
fn water_runs(pos: &[[f32; 3]], runs: &[(usize, bool, u32, u32, usize)], key: Option<usize>) -> Vec<std::ops::Range<usize>> {
	let Some(key) = key else { return super::waterfx::height_runs(pos) };
	let mut selected = Vec::new();
	for &(tex, _, base, count, _) in runs {
		if tex != key { continue; }
		let start = base as usize / 6;
		let end = start + count as usize / 6;
		for r in super::waterfx::height_runs(&pos[4 * start..4 * end]) {
			selected.push(r.start + start..r.end + start);
		}
	}
	selected
}

#[cfg(test)]
mod tests {
	#[test]
	fn only_the_surface_is_enhanced_between_two_haze_runs() {
		let pos = vec![[0.0, 0.0, 19.0]; 16];
		let batches = [(1, false, 0, 6, 0), (2, false, 6, 12, 0), (1, true, 18, 6, 0)];
		assert_eq!(super::water_runs(&pos, &batches, Some(2)), vec![1..3]);
		assert!(super::water_runs(&pos, &batches, Some(3)).is_empty());
		assert_eq!(super::water_runs(&pos, &batches, None), vec![0..4]);
	}

	#[test]
	fn a_bubble_round_the_hero_is_no_liquid_surface() {
		// [b74 QB] G6: two flat quads (a lava plane), two steep ones (a sphere's side), one flat again.
		let flat = |x: f32| [[x, 0.0, 5.0], [x + 4.0, 0.0, 5.01], [x + 4.0, 4.0, 5.0], [x, 4.0, 5.02]];
		let steep = [[0.0, 0.0, 5.0], [1.0, 0.0, 5.0], [1.0, 0.0, 6.0], [0.0, 0.0, 6.0]];
		let pos: Vec<[f32; 3]> = [flat(0.0), flat(4.0), steep, steep, flat(8.0)].concat();
		assert_eq!(super::flat_runs(&pos, vec![0..5]), vec![0..2, 4..5]);
		assert!(super::flat_runs(&pos, vec![2..4]).is_empty());
	}
}

impl Gpu {
	pub(super) fn pass_oceans(&self, pass: &mut wgpu::RenderPass<'_>, scene: &Scene, warp: bool, water_on: bool, wrec: &mut Vec<super::waterfx::WaterDraw>) {
		crate::viewer::passtime::lap(pass, "world rest"); // [probe] RAC_GPU_PASSES lap (passtime.rs)
			// [PC] #81 #92 #97 #105: this frame's surface counts for the run log's per-level `surfaces:` line (waterfx/surflog.rs).
			let ice = self.pool_draws.iter().filter(|s| super::waterfx::cold_pool(self.level, crate::prims::plain_tex(s.tex), s.add, s.fix) || super::waterfx::frozen_pool(self.level, crate::prims::plain_tex(s.tex), s.add, s.fix).is_some()).count() as u32;
			let tris = |f: fn(&OceanBatch) -> usize| self.ocean_ram.iter().map(|b| (f(b) / 3) as u32).sum::<u32>();
			let counts = crate::viewer::waterfx::surflog::Frame { batches: self.ocean_ram.len() as u32, ocean_tris: tris(|b| b.idx.len()), lava_tris: tris(|b| b.pidx.len()), pools: self.pool_draws.len() as u32, ice_pools: ice };
			crate::viewer::waterfx::surflog::frame(self.level, counts, || crate::viewer::waterfx::surflog::Setup { size: (self.config.width, self.config.height), culling: crate::gfx::graphics().culling, draw: crate::gfx::graphics().draw, water: crate::gfx::graphics().water_q });
			pass.set_bind_group(0, &self.ubind, &[]);
			// ARI-49b (BRIDGE-63): the Aridia ocean, opaque and Z-writing after the world and mobies, before the
			// translucent passes; every patch strip as triangles (i, i+1, i+2), one draw.
			if let (false, Some((_, bind))) = (warp || self.ocean_draws.is_empty() || dskip("ocean"), &self.ocean_tex) {
				let ocean_light = self.ocean_fog.map_or([0.0; 4], |f| [f[0] as f32 / 255.0, f[1] as f32 / 255.0, f[2] as f32 / 255.0, 0.0]);
				// [b107 E3] the mesh is kept while the strips and the light are the same bit for bit (water_memo.rs)
				super::water_memo::level_ocean(&self.ocean_draws, ocean_light, |verts, idx| if !idx.is_empty() {
					let vb = crate::viewer::framebuf::kept_upload(&self.device, &self.queue, ("ocean vertices", 0), bytemuck::cast_slice(&verts), wgpu::BufferUsages::VERTEX);
					let ib = crate::viewer::framebuf::kept_upload(&self.device, &self.queue, ("ocean indices", 0), bytemuck::cast_slice(&idx), wgpu::BufferUsages::INDEX);
					// KER-30: every strip carries the ocean's FIX; below 0x80 the blended pair with constant FIX / 128.
					let fix = self.ocean_draws[0].fix;
					let blended = fix < 0x80;
					if blended {
						let k = crate::prims::blend_constant(fix);
						pass.set_blend_constant(wgpu::Color { r: k, g: k, b: k, a: 1.0 });
					}
					pass.set_pipeline(&self.ocean_pipeline[if self.ocean_fog.is_some() && !self.ocean_level_fog { 4 + blended as usize } else { blended as usize * 2 + self.ocean_level_fog as usize }]);
					pass.set_vertex_buffer(0, vb.slice(..));
					pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
					pass.set_bind_group(1, bind, &[]);
					#[cfg(feature="scene-winner")]
                        super::submission::claim("water-mesh",1);
                        pass.draw_indexed(0..idx.len() as u32, 0, 0..1);
					// [PC] Kerwan's "ocean" is the chasm FOG sheet (`fog_sheet_ocean`), never water.
					if water_on && !super::waterfx::fog_sheet_ocean(self.level) {
						wrec.push(super::water_memo::water_draw(("level ocean", 0), vb, ib, idx.len() as u32, verts).kind("level ocean").liquid(self.level));
					}
				});
			}
			// [PC] Water Enhanced: a liquid drawn as level terrain (`waterfx::terrain_liquid`: Orxon's sludge) goes to the water pass
			// too: this frame's drawn terrain faces of its texture.
			if water_on && !warp {
				if let Some((tex, slot)) = super::waterfx::terrain_liquid(self.level) {
					let wrap = 3 << crate::shrubs::WRAP_SHIFT;
					let slots: Vec<usize> = scene.tex_slots.iter().filter(|(k, _)| **k & !wrap == tex).map(|(_, &s)| s).collect();
					for d in scene.tfrags.draws.iter().filter(|d| d.count > 0 && slots.contains(&d.texture)) {
						wrec.push(super::waterfx::WaterDraw::range(scene.tfrags.vbuf.clone(), scene.tfrags.ibuf.clone(), d.start, d.count, slot).kind("terrain liquid"));
					}
				}
				// [R3] b70 L / b73 L2: liquids the game draws as level terrain (R&C3 level 14's street channels): the pack names the
				// terrain texture keys and their kind (`Gpu::set_terrain_liquids`, empty for R&C1 / R&C2); this frame's faces of those
				// textures in the merged world batch and the tfrag batch go to the water pass: still water as water retail draws opaque
				// (`OPAQUE_SLOT`: the terrain texture kept, ripples and reflections on it), a liquid with that liquid's flow slot (the
				// lava / mud / sludge look over the terrain texture, as R&C1's `terrain_liquid`). A range draw has no mirror plane, so a
				// sloping channel takes no planar mirror.
				let keys = TERRAIN_LIQUIDS.read().map(|k| k.clone()).unwrap_or_default();
				if !keys.is_empty() {
					let wrap = 3 << crate::shrubs::WRAP_SHIFT;
					// texture slot -> flow slot of its liquid (the first listed kind of a key wins)
					let slots: Vec<(usize, u32)> = scene.tex_slots.iter().filter_map(|(k, &s)| keys.iter().find(|t| t.0 == *k & !wrap).map(|t| (s, t.1.map_or(super::waterfx::OPAQUE_SLOT, super::waterfx::liquid_flow)))).collect();
					for b in [&scene.world, &scene.tfrags] {
						for d in b.draws.iter().filter(|d| d.count > 0) {
							if let Some(&(_, flow)) = slots.iter().find(|s| s.0 == d.texture) {
								let kind = if flow == super::waterfx::OPAQUE_SLOT { "terrain water" } else { "terrain liquid" };
								wrec.push(super::waterfx::WaterDraw::range(b.vbuf.clone(), b.ibuf.clone(), d.start, d.count, flow).kind(kind));
							}
						}
					}
				}
				// [R3 b73 Z3] R3-LIQUID-SHADER: liquids the game draws as mobies (gpu/moby_liquid.rs; the pack's list, empty = none).
				if scene.props_shown { crate::viewer::gpu::moby_liquid::water_draws(&self.device, &self.queue, wrec); }
			}
			// Retail mode: the Rilgar, Umbris and Gaspar oceans, one draw per batch (own texture, FIX blend without Z when FIX < 0x80).
			if !warp && !dskip("oceang") {
				for (k, b) in self.ocean_ram.iter().enumerate().filter(|(_, b)| !b.idx.is_empty() || !b.pidx.is_empty()) {
					let k = k as u32; // [b106 RVX3-F2] the kept-buffer site of this batch
					let blended = b.fix < 0x80;
					if blended {
						let k = crate::prims::blend_constant(b.fix);
						pass.set_blend_constant(wgpu::Color { r: k, g: k, b: k, a: 1.0 });
					}
					pass.set_bind_group(1, &b.bind, &[]);
					if !b.idx.is_empty() {
						let vb = crate::viewer::framebuf::kept_upload(&self.device, &self.queue, ("ocean ram vertices", k), bytemuck::cast_slice(&b.verts), wgpu::BufferUsages::VERTEX);
						let ib = crate::viewer::framebuf::kept_upload(&self.device, &self.queue, ("ocean ram indices", k), bytemuck::cast_slice(&b.idx), wgpu::BufferUsages::INDEX);
						pass.set_pipeline(&self.ocean_g_pipeline[blended as usize]);
						pass.set_vertex_buffer(0, vb.slice(..));
						pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
						#[cfg(feature="scene-winner")]
                        super::submission::claim("water-mesh",1);
                        pass.draw_indexed(0..b.idx.len() as u32, 0, 0..1);
						if water_on {
							wrec.push(super::water_memo::water_draw(("RAM ocean", k), vb, ib, b.idx.len() as u32, &b.verts).kind("RAM ocean").liquid(self.level));
						}
					}
					if !b.pidx.is_empty() {
						let pvb = crate::viewer::framebuf::kept_upload(&self.device, &self.queue, ("ocean ram patch vertices", k), bytemuck::cast_slice(&b.pverts), wgpu::BufferUsages::VERTEX);
						let pib = crate::viewer::framebuf::kept_upload(&self.device, &self.queue, ("ocean ram patch indices", k), bytemuck::cast_slice(&b.pidx), wgpu::BufferUsages::INDEX);
						pass.set_pipeline(&self.ocean_g_pipeline[2 + blended as usize]);
						pass.set_vertex_buffer(0, pvb.slice(..));
						pass.set_index_buffer(pib.slice(..), wgpu::IndexFormat::Uint32);
						#[cfg(feature="scene-winner")]
                        super::submission::claim("water-mesh",1);
                        pass.draw_indexed(0..b.pidx.len() as u32, 0, 0..1);
						if water_on {
							wrec.push(super::water_memo::water_draw(("RAM ocean patch", k), pvb, pib, b.pidx.len() as u32, &b.pverts).kind("RAM ocean").liquid(self.level));
						}
					}
				}
			}
	}

	pub(super) fn pass_world_quads(&self, mut pass: &mut wgpu::RenderPass<'_>, cam: &Camera, vp: &[[f32; 4]; 4], warp: bool, water_on: bool, mut wrec: &mut Vec<super::waterfx::WaterDraw>, river: &Vec<usize>, river_groups: &Vec<(u32, Vec<usize>)>, strips_water: bool, strip_flows: &Vec<u32>) {
		crate::viewer::passtime::lap(pass, "oceans"); // [probe] RAC_GPU_PASSES lap (passtime.rs)
			for fogged in [false, true].into_iter().filter(|_| !dskip("quads")) {
				let quads = if fogged {
					&self.water_quads[..crate::viewer::shieldfx::water_quads_drawn(self.water_quads.len())]
				} else { self.fx_quads.as_slice() };
				let warp_fx = self.warp_fx.as_ref().filter(|_| warp);
				let table = warp_fx.map_or(&self.fx_tex, |w| &w.quad_tex);
				let quads: &[_] = if warp { warp_fx.filter(|_| !fogged).map_or(&[], |w| &w.quads) } else { quads };
				let mut verts = Vec::with_capacity(quads.len() * 4);
				let mut runs: Vec<(usize, bool, u32, u32, usize)> = Vec::new();
				// [PC] Water Enhanced: a sea drawn as effect quads (Pokitaru) goes to the water pass too.
				let sea_tex = if water_on && !fogged && !warp { super::waterfx::sea_fx_tex(self.level) } else { &[] };
				let mut sea: Vec<Vertex> = Vec::new();
				let mut sea_t: Vec<usize> = Vec::new();
				// [PC] Water Enhanced: a pond drawn as effect quads (Pokitaru's waterfall ponds), its own draw (its own plane).
				let pond_tex = if water_on && !fogged && !warp { super::waterfx::pond_fx_tex(self.level) } else { &[] };
				let mut pond: Vec<Vertex> = Vec::new();
				// [PC] Water Enhanced: waterfall sheets drawn as effect quads (Pokitaru) are drawn by the water pass instead
				// (waterfx.rs `fs_fall`, fed by `sheet_falls` above).
				let fall_tex = if water_on && !fogged && !warp { super::waterfx::fall_fx_tex(self.level) } else { &[] };
				// [R3 b72 W3] The pack's opaque water surface hides the fogged quads under it (water_cover.rs; R&C1 / R&C2: None).
				let cover = if fogged && !warp { water_cover::Cover::of(self.level, quads, cam.pos) } else { None };
				let select = if fogged && water_on && !warp { crate::looks::get().quad_surface } else { None };
				let (mut surfaces, mut still) = (Vec::new(), Vec::new()); // by quad: its liquid; in a pool of `basins`
				// A shallow basin's own flat layers are left out: the water pass shades the lit bed itself (waterfx/still_pool.rs).
				let basins = select.filter(|_| super::waterfx::still_on()).and_then(|f| super::waterfx::Basins::of(quads, cam.pos, |q| f(self.level, q) == Some(crate::looks::Liquid::ShallowWater)));
	            let dump=dump_field();
	            let skip_tex=crate::devtune::f32("test_quad_skip",-1.) as i64;
	            let skip_start=crate::devtune::f32("test_quad_start",0.) as usize;
	            let skip_end=crate::devtune::f32("test_quad_end",f32::MAX) as usize;
	            for (qi,q) in quads.iter().enumerate() {
	                let tex=crate::prims::plain_tex(q.tex);
	                #[cfg(feature="scene-winner")]
	                let transferred=fogged && !warp && self.metalenv.studio.winner.as_ref().is_some_and(|s|s.owns_water(qi,water_on));
	                #[cfg(not(feature="scene-winner"))]
	                let transferred=false;
	                let gain=if fogged {crate::prims::gain_kind(q.tex)} else {0};
	                let reason=if transferred {"ordered"} else if !table.contains_key(&tex) {"missing"}
	                    else if fall_tex.contains(&tex) {"fall"} else if !fogged && self.quad_replaced(qi,warp) {"replaced"}
	                    else if cover.as_ref().is_some_and(|c|c.hides(q)) {"covered"}
	                    else if tex as i64==skip_tex && (skip_start..skip_end).contains(&qi) {"test"} else {"native"};
	                if dump {
	                    let stream=if fogged {"water"}else{"fx"};
	                    let surface=select.and_then(|f|f(self.level,q));
	                    let blend=if gain!=0 {
	                        if gain==crate::prims::GAIN_SRC {"source"} else if super::super::part_pipes::gain_pair(quads,qi).is_some() {"gain"} else {"unpaired"}
	                    } else if q.additive && (!fogged || crate::prims::FOGGED_ADDITIVE.load(std::sync::atomic::Ordering::Relaxed)) {"add"} else {"over"};
	                    eprintln!("quad_row\t{stream}\t{qi}\t{surface:?}\t{tex}\t{blend}\t{gain}\t{reason}\t{:?}\t{:?}\t{:?}",q.colour,q.pos,q.uv);
	                }
	                #[cfg(feature="scene-winner")]
                super::submission::quad(qi,tex,reason,fogged,vp,&q.pos);
                if reason!="native"{continue;}
					if sea_tex.contains(&tex) {
						sea_t.push(tex);
						sea.extend((0..4).map(|k| Vertex { pos: q.pos[k], uv: q.uv[k], normal: [0.0; 3], colour: q.colour[k], light: [0.0; 4] }));
					}
					if pond_tex.contains(&tex) {
						pond.extend((0..4).map(|k| Vertex { pos: q.pos[k], uv: q.uv[k], normal: [0.0; 3], colour: q.colour[k], light: [0.0; 4] }));
					}
					let base = verts.len() as u32 / 4 * 6;
					// [R3] A gain pair (`prims::GAIN`): the mask quad and its layer quad are one quad with two uv sets.
					if gain != 0 {
						let Some(pair) = super::super::part_pipes::gain_pair(quads, qi).filter(|_| gain != crate::prims::GAIN_SRC) else { continue };
						verts.extend(pair.map(|(pos, uv, normal, colour)| Vertex { pos, uv, normal, colour, light: [0.0; 4] }));
					} else {
						for k in 0..4 {
							verts.push(Vertex { pos: q.pos[k], uv: q.uv[k], normal: [0.0; 3], colour: q.colour[k], light: crate::prims::fog_light(q.tex, k, -1.0) });
						}
					}
					still.push(basins.as_ref().is_some_and(|b| b.layer(q)));
					if let Some(surface) = select { surfaces.push(surface(self.level, q)); }
					if still.last() == Some(&true) { continue; }
					match runs.last_mut() {
						Some(r) if r.0 == tex && r.1 == q.additive && r.4 == gain && r.2 + r.3 == base => r.3 += 6,
						_ => runs.push((tex, q.additive, base, 6, gain)),
					}
				}
				if !verts.is_empty() {
					let nq = verts.len() as u32 / 4; // [PC] the shared quad index list (framebuf.rs)
					let vb = crate::viewer::framebuf::kept_upload(&self.device, &self.queue, ("fx quad vertices", fogged as u32), bytemuck::cast_slice(&verts), wgpu::BufferUsages::VERTEX);
					let ib = crate::viewer::framebuf::quad_indices(&self.device, &self.queue, "fx quad indices", nq);
					pass.set_vertex_buffer(0, vb.slice(..));
					pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
					for &(tex, additive, start, count, gain) in &runs {
						// [R3] An additive water layer keeps its blend only where the pack asks for it (`prims::FOGGED_ADDITIVE`).
						let water_add = additive && crate::prims::FOGGED_ADDITIVE.load(std::sync::atomic::Ordering::Relaxed);
						let one = [if fogged { if water_add { super::super::part_pipes::WATER_ADD_PIPE } else { 2 } } else { additive as usize }];
						pass.set_bind_group(1, &table[&tex], &[]);
						for &p in if gain != 0 { super::super::part_pipes::gain_pipes(gain) } else { &one[..] } {
							pass.set_pipeline(&self.part_pipelines[p]);
							pass.draw_indexed(start..start + count, 0, 0..1);
						}
					}
					// The fogged run is the water quads (Novalis class 751, Drek fleet water).
					if fogged && water_on && (crate::looks::get().split_water_quads)(self.level) {
						let pos: Vec<[f32; 3]> = verts.iter().map(|v| v.pos).collect();
						use crate::looks::Liquid;
						let wr = if select.is_some() {
							super::waterfx::Basins::cut(surface_runs(&pos, &surfaces), &still)
						} else {
							let key = (crate::looks::get().water_quad_texture)(self.level);
							water_runs(&pos, &runs, key).into_iter().map(|r| (r, Liquid::Water)).collect()
						};
						for (r, material) in wr {
							let mut d = super::waterfx::WaterDraw::new(vb.clone(), ib.clone(), (r.len() * 6) as u32, pos[r.start * 4..r.end * 4].iter().copied()).kind("fogged quads");
							d.first = (r.start * 6) as u32;
							d.flow = super::waterfx::liquid_flow(material);
							match material {
								Liquid::ShallowWater => {
									d.kind = "inland water";
									d.behind_eye = clip_bed::outside(vp, &pos[r.start * 4..r.end * 4]);
									if still[r.start] {
										let c = verts[r.start * 4].colour;
										(d.flow, d.tint) = (super::waterfx::STILL_SLOT, [c[0], c[1], c[2]]);
									}
								}
								Liquid::OpaqueWater if super::waterfx::still_on() => {
									let c = verts[r.start * 4].colour;
									(d.flow, d.tint) = (super::waterfx::STILL_DEEP_SLOT, [c[0], c[1], c[2]]);
								}
								Liquid::Water | Liquid::ColdWater => {}
								_ => d.plane = None,
							}
							if self.level == 10 && matches!(material, Liquid::Lava)
								&& crate::devtune::f32("r13_lava_bed", 0.) > 0.5 {
								d.check_behind_eye(vp, &pos[r.start * 4..r.end * 4]);
							}
                            if matches!(material, Liquid::Lava) && crate::devtune::f32("s09_bed",0.)>0.5 {
                                d.behind_eye |= clip_bed::outside(vp,&pos[r.start*4..r.end*4]);
                            }
                            clip_bed::report(d.flow as u32,r.len(),d.behind_eye,d.plane.is_some());
							d.slopes_of_quads(&pos[r.start * 4..r.end * 4]);
							wrec.push(d);
						}
					} else if fogged && water_on {
						wrec.push(super::waterfx::WaterDraw::new(vb, ib, nq * 6, verts.iter().map(|v| v.pos)).kind("fogged quads"));
					}
				}
				if !sea.is_empty() {
					sea_shading_mesh(&mut sea, &sea_t, sea_tex[0], cam.pos);
					let nq = sea.len() as u32 / 4;
					let vb = crate::viewer::framebuf::kept_upload(&self.device, &self.queue, ("sea quad vertices", 0), bytemuck::cast_slice(&sea), wgpu::BufferUsages::VERTEX);
					let ib = crate::viewer::framebuf::quad_indices(&self.device, &self.queue, "sea quad indices", nq);
					wrec.push(super::waterfx::WaterDraw::new(vb, ib, nq * 6, sea.iter().map(|v| v.pos)).kind("sea fx quads"));
				}
				if !pond.is_empty() {
					let nq = pond.len() as u32 / 4;
					let vb = crate::viewer::framebuf::kept_upload(&self.device, &self.queue, ("pond quad vertices", 0), bytemuck::cast_slice(&pond), wgpu::BufferUsages::VERTEX);
					let ib = crate::viewer::framebuf::quad_indices(&self.device, &self.queue, "pond quad indices", nq);
					let d = super::waterfx::WaterDraw::new(vb, ib, nq * 6, pond.iter().map(|v| v.pos)).kind("pond fx quads");
					wrec.push(d.opaque());
				}
				for (gi, (slot, group)) in river_groups.iter().enumerate().filter(|_| !fogged && !warp) {
					{
						let q = |i: usize| &self.fx_quads[river[i]];
						let v: Vec<Vertex> = group.iter().flat_map(|&i| (0..4).map(move |k| (i, k))).map(|(i, k)| Vertex { pos: q(i).pos[k], uv: q(i).uv[k], normal: [0.0; 3], colour: q(i).colour[k], light: [0.0; 4] }).collect();
						let nq = v.len() as u32 / 4;
						let vb = crate::viewer::framebuf::kept_upload(&self.device, &self.queue, ("river quad vertices", gi as u32), bytemuck::cast_slice(&v), wgpu::BufferUsages::VERTEX);
						let ib = crate::viewer::framebuf::quad_indices(&self.device, &self.queue, "river quad indices", nq);
						wrec.push(super::waterfx::WaterDraw::new(vb, ib, nq * 6, v.iter().map(|v| v.pos)).kind("river fx quads").flowing(*slot));
					}
				}
			}
			// BRIDGE-23: FIX-blend world strips (NOV-15.1b), triangles (i, i+1, i+2), one draw per strip.
			if !warp && !dskip("strips") {
				// [PC] Water Enhanced: on Novalis these strips are the river and its pools (waterfx.rs `strips_are_water`).
				draw_strips(&self.device, &self.queue, &mut pass, &self.fx_tex, &self.strip_draws, &self.strip_pipeline, &self.strip_pipeline, strips_water.then_some((&mut wrec, &strip_flows[..], &[][..])));
			}
	}
pub(super) fn pass_pools(&self, mut pass: &mut wgpu::RenderPass<'_>, warp: bool, metal: Option<(&Batch, &[Draw], &[wgpu::BindGroup; 2])>, water_on: bool, mut wrec: &mut Vec<super::waterfx::WaterDraw>) {
		crate::viewer::passtime::lap(pass, "ties lt"); // [probe] RAC_GPU_PASSES lap (passtime.rs)
			if let Some((batch, draws, tex)) = metal.filter(|_| !dskip("metal")) { // [PC] #29: `draws` = the first round's metal draws
				pass.set_vertex_buffer(0, batch.vbuf.slice(..));
				pass.set_index_buffer(batch.ibuf.slice(..), wgpu::IndexFormat::Uint32);
				for d in draws {
					pass.set_pipeline(if d.cull != 0 { &self.pipeline_cull[d.cull as usize - 1] } else { &self.pipeline });
					pass.set_bind_group(1, &tex[d.texture], &[]);
					#[cfg(feature="scene-winner")]
                    super::submission::issue("metal-main",d.texture,&(d.start..d.start+d.count));
                    let inst = crate::viewer::metalfx::chrome_instance(d); pass.draw_indexed(d.start..d.start + d.count, 0, inst..inst + 1);
				}
			}
			// Retail mode, Hoven: the queue-C water pools. The frame pass FUN_0021af28 (overlay.elf.c 10606-10700) flushes queue C
			// (FUN_0021be68) after the tfrag and tie passes and before the shrub pass FUN_0029f438, the moby pass and queue A; the shrubs
			// (ice floes) then blend over the pool (GSPIX at 12_0582, our notes).
			if !warp && !dskip("pools") {
				let pool_tex = super::waterfx::pool_water_tex(self.level);
				// Pools retail draws opaque (FIX 128 lerp) keep their look: no clear shallows. The abyss water gets the cold look, the ice
				// floor (door puddles and the sheet around them) is held still.
				let pool_slots: Vec<u32> = self.pool_draws.iter().map(|s| if super::waterfx::cold_pool(self.level, crate::prims::plain_tex(s.tex), s.add, s.fix) { super::waterfx::COLD_SLOT } else if let Some(k) = super::waterfx::frozen_pool(self.level, crate::prims::plain_tex(s.tex), s.add, s.fix) { k } else if !s.add && s.fix >= 120 { super::waterfx::OPAQUE_SLOT } else { 0 }).collect();
				draw_strips(&self.device, &self.queue, &mut pass, &self.fx_tex, &self.pool_draws, &self.pool_pipeline, &self.pool_add_pipeline, (water_on && !pool_tex.is_empty()).then_some((&mut wrec, &pool_slots[..], pool_tex)));
			}
	}
}
