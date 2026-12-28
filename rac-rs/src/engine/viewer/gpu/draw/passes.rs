//! The render passes of the frame in order: level pass (sky, world, water, effects), the particle passes, post, the HUD pass.
//! This function owns the pass objects (a pass borrows the encoder and is dropped / re-begun between the stages); the stages
//! that only record draws are the `pass_*` steps in the sibling files.

use super::*;
use crate::viewer::passtime::lap;

mod groups;

// Match the profiler's process-wide gates before reading per-run tuning.
// The lap cursor persists across passes: a "start" stamp before the
// existing energyfield / wfx_mark stamps keeps earlier work out.
// No environment lookups in the particle loop or new queries in normal play.
pub(super) fn fx_laps() -> u8 {
	static GPU: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	if !*GPU.get_or_init(|| std::env::var_os("RAC_GPU_PASSES").is_some()
		&& std::env::var_os("RAC_PASS_TIMELINE").is_none()
		&& std::env::var("RAC_GPU_LAPS").map_or(true, |v| v != "0")) { return 0; }
	crate::devtune::f32("fx_laps", 0.) as u8
}

impl Gpu {
	fn prepare_scene_effects(&mut self, cam: &Camera, dc: &DrawFrame, dfx: &DrawFx, gathered:bool) -> Option<(bool, bool, bool)> {
		let scene = self.scene.as_ref()?;
		let fire_want = dfx.part_on && dc.post_on && !scene.warp_shown && self.post.scene().is_some() && self.post.glow().is_some();
		if !gathered {self.firefx.gather(self.level, &self.fx_quads, cam, fire_want);} // [PC] Fire (firefx.rs)
		if !fire_want && !crate::splitview::classic() { crate::viewer::energyfield::idle(); }
		self.wfx.settle(&mut self.part_verts, fire_want);
		self.firefx.settle(&mut self.part_verts); // [PC] Fire: the sprites it took over go back to the particle pass when it does not draw (post off, warp, Classic half)
		let post_on = dc.post_on;
		// [PC] Brightness / Contrast (grade_pass.rs), read once; own pass only in Classic without the slot (else slot copy / composite grade).
		let grade = self.grade_begin() && !post_on && self.upscale.hud_targets().is_none(); let glow = self.retail_glow_on(post_on); // [PC] the retail glow of a pack that feeds it (retail_glow.rs); [b18 E2] under post only where the pack asks (Looks::retail_glow_post)
		crate::gsfull::gs_bloom::publish_glow(glow && !scene.warp_shown); // [b15 B M1] the GS thread skips R&C3's PS2 bloom chain only while this glow is drawn
		if !post_on && !crate::splitview::classic() {
			self.waterfx.mirror_cull.set_water(&[]); // [PC] no water mirror this frame (not the split view's Classic half)
		}
		Some((grade, glow, fire_want))
	}

	pub(super) fn draw_passes(&mut self, cam: &Camera, dc: &DrawFrame, dfx: &mut DrawFx, dt: &mut DrawTarget, db: &DrawBufs) -> Option<()> {
		let sp_pre = super::profile::span("e_pre");
        let fx_time=super::profile::span("pre_fx");
		let (grade, glow, fire_want) = self.prepare_scene_effects(cam, dc, dfx, dt.fire_rows.is_some())?;
		let scene = self.scene.as_ref()?;
		let (aspect, wfar, post_on, gfx) = (dc.aspect, dc.wfar, dc.post_on, dc.gfx);
		let (u, water_on, part_on, rays) = (&dc.u, dfx.water_on, dfx.part_on, dfx.rays);
		let ((view, gi_level, rs), (mut enc, mut cuts), (sw, sh, multi)) = ((&mut dt.view, dt.gi_level, dt.rs), (&mut dt.enc, &mut dt.cuts), (db.sw, db.sh, &db.multi));
		drop(fx_time);
        let sky_time=super::profile::span("pre_sky");
        self.star_frame(scene, &gfx); // [PC] the animated Gemlik star (star.rs), decided in every pass
		let clouds_active = post_on && !crate::viewer::no_world::on() && !self.under_flag && !self.under.active() && !scene.warp_shown && !self.ship_fight;
		// [PC] Volumetric smoke (volsmoke.rs): the held sprite quads are dropped while the volumes draw (not without post targets, A5), else given back.
		let smoke_on = Self::smoke_settle(&mut self.volsmoke, &mut self.part_verts, (self.level, &self.fx_quads, cam), clouds_active && self.post.water_inputs().is_some());
		if clouds_active && self.post.water_inputs().is_some() { self.volsmoke.warm(&self.device, &self.queue); self.firefx.haze.warm(&self.device, self.config.format); } // [PC] Smoke, heat haze: pipelines at the first frame they could draw (R7-3, haze review S1)
		if clouds_active { self.volclouds.warm(&self.device, gfx.clouds_q, self.level); self.volfog.warm(&self.device, &self.queue, gfx.fog_q, self.level, u.fog); } // [PC] Clouds + Fog: pipelines at the first frame they could draw (v0.5.1, no first-march stall)
		if !crate::splitview::classic() { self.cloud_sky(enc, scene, u, &gfx, clouds_active); }
		// [PC] Metal On: the sky faces it reflects (metalenv.rs).
		self.metal_capture_env(enc, scene, u);
		self.metal_planar(enc, scene, u, multi.as_ref().map(|m| &m.0)); // [PC] Metal On: the planar floor reflection (metalplanar.rs)
		// [PC] Volumetric clouds: the new sky (volclouds/skymodel.rs), marched before the level pass (volclouds.rs)
		match super::volclouds::Input::new(&self.post, &gfx, u, (self.level, self.config.width, self.config.height), (cam, aspect, wfar), clouds_active, &self.sun_rows()) {
			Some(c) => { self.volclouds.march(&self.device, &self.queue, enc, &c); }
			None => self.volclouds.idle(),
		}
		// [PC] Particles Enhanced: the additive pool particles' light (partfx.rs `lights`; runs > 0 = the retail pool, so the fixed glows and
		// the ribbons at run 0 stay out) on the smoke and, in post, the scene; its fire + weapon rows light the level pass (flit.rs).
		// [PC] tb4 fix S3: the light shadow maps follow the Dynamic shadows row (Off = no light shadow pass; the lights still light).
		// Unlike the sun's (`sunshadow::casts`) they also draw on sunless levels and in the ship fight: they need no sun, and their
		// atlas can stand alone on a level with no sun.
		cuts.cut(&self.device, enc, "f_sky"); // [PC] enc-finish part: sky, metal env/planar, volclouds march (presenter.rs `Cuts`)
		drop(sky_time);
        let shadow_time=super::profile::span("pre_shadow");
        let maps = post_on && !scene.warp_shown && gfx.shadows;
		let fx_lights = self.pass_fx_lights(part_on && !scene.warp_shown, cam.pos, gfx.particles_q, (gi_level, maps));
		// [PC] the surface light list (flitlist.rs): every fire's tracked lights + the weapon lights; its fires take the maps.
		let fires = if let Some(rows)=dt.fire_rows.take(){rows} else if part_on && !scene.warp_shown { self.firefx.surface_lights(gi_level, maps, cam.pos) } else { Vec::new() };
		let mut list = super::flitlist::with_shots(fires, &fx_lights);
		let mut groups = super::flitlist::groups(&mut list);
		super::flitref::solo(&mut list, &mut groups); // DEV RAC_TUNE flit_solo / flsh_ref: the shadow reference (flitref.rs)
		super::flitref::jitter(&list, &mut groups);
		// the fire lights dance with their fire (one phase per fire, its shadow origins take the same offset).
		super::flitlist::dance(&mut list, &groups, self.firefx.shown(), self.firefx.draws());
		super::flitlist::log(&list, &groups);
		// The volumetric smoke takes the list's fires (test build 4's brightness per fire; flitlist.rs `smoke`).
		let smoke_fx = if part_on && !scene.warp_shown { super::flitlist::smoke(&groups, &fx_lights, super::firefx_light::count(gi_level)) } else { fx_lights };
		// [PC] fire light v2 stage 6: a big fire's shadow maps from up to 4 origins on its flames (flitsplit.rs); the lights point at them.
		let n_maps = self.sun.fire_maps(gi_level, maps);
		let origins = self.firefx.shadow_origins(&mut list, &groups, cam.pos, n_maps);
		let shw = self.sun.light_shadows(&self.device, &self.queue, enc, scene, origins, cam.pos, gi_level, maps, Some((&self.props_gpu.bind, scene.props_sj.as_ref())), self.props_gpu.storage()); // [PC] the fires' cube shadows (sunshadow/omni.rs)
		if shw.idx.iter().any(Option::is_some) { cuts.cut(&self.device, enc, "f_flsh"); } // [PC] enc-finish part: the fires' shadow maps + the moments (presenter.rs `Cuts`), only when a map is drawn
		super::flit::fallback(&mut list, origins, &shw); // review S1: a light whose origins hold no map reads its fire's other map
		let rows = super::flit::frame_rows(&list, post_on, &shw, cam.pos, self.firefx.draws());
		if crate::diag::on() { crate::diag::count(crate::diag::LIGHTS, list.len()); crate::diag::count(crate::diag::FIRES, groups.len()); crate::diag::count(crate::diag::FIRE_MAPS, shw.idx.iter().filter(|i| i.is_some()).count()); } // [PC] RAC_DIAG perf.csv
		self.queue.write_buffer(&self.ubuf, super::flit::OFFSET, bytemuck::bytes_of(&rows));
		drop(shadow_time);
        let fls_time=super::profile::span("pre_fls");
        self.fls_sets(&rows, (maps, post_on && gfx.shadows), gi_level);
        drop(fls_time);
        let glass_time=super::profile::span("pre_glass");
        #[cfg(feature="scene-winner")]
        if let Some(stage)=self.metalenv.studio.winner.as_mut(){
            let enabled=stage.active();
            if let Some(cache)=&mut stage.optics {
            cache.prepare(&self.device,enc,&self.ubind,&self.props_gpu,scene,self.msaa.texture().size(),(dc.u.metal[13][3] as usize)&3,
                enabled && !scene.warp_shown && post_on && !dskip("world") && !dskip("abe"),&self.metal);
            }
        }
		drop(glass_time);
        drop(sp_pre);
		{
			let sp_lvl = super::profile::span("e_level"); self.ground_prepare(enc, scene); // [PC] Snow & sand: tile pool, decay, stamps, clear map, crater rows (groundfx/prepare.rs)
			let mut pass = self.begin_level_pass(enc, scene, self.upscale.scene_view().unwrap_or(view), (post_on, part_on, water_on, rs || self.upscale.active() || grade || glow)); // [PC] grade: Classic Brightness / Contrast keep the level picture (grade_pass.rs) // [PC] RAC_UPSCALE: a render-size resolve target
			let warp = scene.warp_shown;
			self.draw_level_geometry(&mut pass, scene, cam, dc, dfx, db);
			drop(sp_lvl);
			let sp_part = super::profile::span("e_part");
			let laps = fx_laps();
			// [PC] Particles Enhanced (partfx.rs): the pool (and the pool lines after it) in their own pass over the level's depth.
			if let (true, Some(resolve), Some(glow)) = (part_on, self.post.scene(), self.post.glow()) {
				drop(pass); crate::viewer::scene_msaa::flush(enc); // resolve copies at 1 sample
				let shining=super::profile::span("part_surface"); if post_on && !warp { let body = self.metalenv.studio.winner.as_ref().filter(|s| s.active()).map(|s| &s.coverage); self.retail_glow.take_reach(&self.queue, self.level); self.retail_glow.follow_ties(&self.queue, scene, |t| body.map_or(0., |c| c.lowered(t))); self.retail_glow.shine_core(&self.device, &self.queue, enc, &self.msaa, resolve, &self.depth, crate::viewer::post::BLOOM_FORMAT, u, self.metalenv.studio.winner.as_ref().filter(|s| s.active()).map(|s| s.lamp_front())); } // the game's lit surfaces (lamp_shine.rs)
				let front=super::profile::span("part_copy"); self.upscale.opaque_copy(&self.device, self.config.format, enc, crate::viewer::scene_msaa::pre_color(&self.msaa, Some(resolve))); // [PC] RAC_UPSCALE_PREP: the opaque scene before the particles (reactive mask)
				drop(front); { let _cut=super::profile::span("part_cut"); cuts.cut(&self.device, &mut enc, "f_lvl"); }
				let generation = self.post.water_inputs().map_or(0, |w| w.3);
				drop(shining); let sim=super::profile::span("part_sim"); let (sim_env, size) = (super::firefx::FireEnv { device: &self.device, queue: &self.queue, pipeline: &self.pipeline, partfx: &self.partfx, format: self.config.format, depth_format: self.depth_format, view_proj: u.view_proj }, resolve.texture().size());
				self.firefx.simulate(&sim_env, &mut enc, cam, &super::firesim::StepIn { depth: &self.depth, key: (size.width, size.height, generation), near_far: [RETAIL_NEAR, wfar], aspect, particles_q: gfx.particles_q, level: crate::fire_option::level() }); // [PC] Fire simulated (firesim.rs)
				drop(sim); let _start=super::profile::span("part_begin"); let fields = crate::viewer::energyfield::prepare(&sim_env, &mut enc, resolve, fire_want); // [PC] energy barriers: the scene they bend
				pass = self.partfx.begin(&self.device, &self.queue, &mut enc, &self.msaa, &self.depth, resolve, glow, generation, &fx_lights, wfar);
				let fenv = super::firefx::FireEnv { device: &self.device, queue: &self.queue, pipeline: &self.pipeline, partfx: &self.partfx, format: self.config.format, depth_format: self.depth_format, view_proj: u.view_proj };
				self.wfx.restore_if_refused(&fenv, &mut self.part_verts);
				pass.set_bind_group(0, &self.ubind, &[]);
				if laps > 0 { lap(&mut pass, "start"); }
				if fields { crate::viewer::energyfield::draw(&mut pass, &fenv, cam); }
			} else if laps > 0 { lap(&mut pass, "start"); }
			self.draw_particle_marks(&mut pass, cam, u, laps);
			let particle=super::profile::span("part_buffer"); let (all, lall, runs, mut covered) = self.particle_runs(warp);
			if !runs.is_empty() {
				let (tris, lvb, any_tex) = self.particle_buffers(&all, &lall);
				self.draw_sprites(&mut pass, part_on, &runs, &all, (tris.as_ref(), lvb.as_ref(), any_tex), laps, &u.view_proj);
				if let (true, false, Some((vb, ib)), Some(resolve), Some(glow)) = (water_on, part_on, tris.as_ref(), self.post.scene(), self.post.glow()) {
					drop(pass); crate::viewer::scene_msaa::flush(enc); // resolve copies at 1 sample
					let generation = self.post.water_inputs().map_or(0, |w| w.3);
					pass = self.partfx.begin(&self.device, &self.queue, &mut enc, &self.msaa, &self.depth, resolve, glow, generation, &super::partfx::FxLights::default(), wfar);
					self.draw_particle_cover(&mut pass, vb, ib, &runs, laps);
					covered = true;
				}
			}
			Self::particle_scratch_back(all, lall, runs); // [b107 RVY1-S4] kept for the next frame (pass_particles.rs)
			let fenv = super::firefx::FireEnv { device: &self.device, queue: &self.queue, pipeline: &self.pipeline, partfx: &self.partfx, format: self.config.format, depth_format: self.depth_format, view_proj: u.view_proj };
			drop(particle);
			let lens_targets = if fire_want { self.post.scene().zip(self.post.glow()) } else { None };
			let camera = (&self.ubuf, &self.metalenv.studio.plates);
			let lenses = self.draw_particle_tail(&mut pass, &fenv, cam, (warp, part_on || covered, fire_want), lens_targets.map(|(s, _)| s.texture().size()), laps);
			drop(sp_part);
			let sp_post = super::profile::span("e_post");
			// [PC] Enhanced image (post.rs): the level pass ends here; the post passes grade the picture into the MSAA target, and the
			// HUD pass loads it and draws everything below (HUD, retail overlay, prompt model, item previews) as the level pass would.
			if post_on {
				drop(pass); crate::viewer::scene_msaa::flush(enc); // resolve copies at 1 sample
				if let Some(targets) = lens_targets {
					self.wfx.bend_rifts(&fenv, enc, targets, camera, &lenses);
				}
				self.upscale.alpha_copy(enc, crate::viewer::scene_msaa::pre_color(&self.msaa, self.post.scene())); // [PC] FSR 3: the scene before post, the reactive mask's other input (upscale.rs)
                let mut window = dt.late_window.then_some(&mut dt.frame);
                if !cuts.needs_sun() && crate::devtune::f32("window_post",0.) <= 0.5 && let Some(slot)=window.take() {
                    self.attach_window(enc,cuts,slot,view)?;
                }
				pass = self.post_frame(enc, cuts, cam, dc, db, (&mut dfx.wrec, &dfx.water_frame, rays), (part_on, covered, smoke_on), (&fx_lights, &smoke_fx), (view, gi_level, rs, window))?;
			}
			// [PC] ReShade add-on (reshade.rs) and RAC_UPSCALE_PREP (upscale.rs): in Classic the HUD pass starts here, after the effects.
			if (rs || self.upscale.active() || grade || glow) && !post_on { // (under post the glow runs in post_frame, pass_post.rs)
				drop(pass); crate::viewer::scene_msaa::flush(enc); // resolve copies at 1 sample
				if grade { self.grade_encode(enc, &self.msaa); } // [PC] before ReShade and the frame generation inputs (upscale_encode)
				let late = glow && !warp && self.glow_late(rs); // [b20 F2, review 19 A m3] with the upscaler slot: over its window-size picture
				if glow && !warp { self.retail_glow_scene(enc, u, !late); } if rs || self.upscale.active() { self.upscale_encode(enc, cuts, late, false); } // [b19 B, review 18 A m3] the glow before the frame generation inputs / ReShade
				pass = self.hud_pass(enc, cuts, view, rs);
			}
			drop(sp_post);
			let _sp_hud = super::profile::span("e_hud");
			let scene = self.scene.as_ref()?; // (borrowed again: post_frame took &mut self)
			self.pass_hud(&mut pass, scene, warp, db);
			if !crate::viewer::reveal::covering() { // [b73 U] a pack's reveal (opt-in) stays over everything drawn after the HUD pass
				self.pass_menu_model(&mut pass, scene, sw, sh); // [b37 WX2] a pack's menu model over the overlay picture (none unless a pack sets one)
				self.pass_previews_omni(&mut pass, scene, sw, sh);
			}
		}
        super::sample_probe::finish(&self.device,enc);
		Some(())
	}

	fn draw_level_geometry<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, scene: &Scene,
		cam: &Camera, dc: &DrawFrame, dfx: &mut DrawFx, db: &DrawBufs) {
		let (aspect, wfar) = (dc.aspect, dc.wfar);
		let (eye, u, water_on, strips_water) = (&dc.eye, &dc.u, dfx.water_on, dfx.strips_water);
		let (wrec, strip_flows, river, river_groups) = (&mut dfx.wrec, &dfx.strip_flows, &dfx.river, &dfx.river_groups);
		pass.set_bind_group(0, &self.ubind, &[]); super::levelstats::open(pass, self.msaa.texture().width(), self.msaa.texture().height()); // [probe] RAC_LEVEL_STATS (levelstats.rs): the pass's own (render) size
		// BRIDGE-35: while the arrival warp plays only its ship batch is drawn.
		let warp = scene.warp_shown;
		if warp { self.draw_warp_fan(pass); } self.pass_space(pass, db); // Backdrop under the level.
		#[cfg(feature="scene-winner")]
		let joined = {
			let join = crate::viewer::volclouds::join_requested();
			let primed = !warp && !dskip("world") && self.metalenv.studio.winner.as_ref().is_some_and(|s|{
				if !s.active() {return false;}
				crate::viewer::passtime::lap(pass,"before sky");
				s.prime_sky(pass,join)
			});
			if primed {
				pass.set_bind_group(0,&self.ubind,&[]);
				crate::viewer::passtime::lap(pass, if join { "winner joined" } else { "winner sky depth" });
			}
			primed && join
		};
		#[cfg(not(feature="scene-winner"))]
		let joined = false;
		self.pass_level_sky(pass, scene, warp, self.volclouds.sky.skip(), true, joined);
		// [PC] Volumetric clouds over the sky, under every world draw, effect and particle
		if self.volclouds.apply_level(pass, joined) { pass.set_bind_group(0, &self.ubind, &[]); }
		// [b71 C2] Pack-selected order: the oceans + effect quads before the blended mobys (`Looks::quads_before_blend`; env RAC_QUADS_FIRST=0 / all)
		let quads_first = match std::env::var("RAC_QUADS_FIRST").as_deref() { Ok("0") => false, Ok("all") => true, _ => (crate::looks::get().quads_before_blend)(self.level) };
		if quads_first {
			let early = |p: &mut wgpu::RenderPass<'_>, w: &mut Vec<super::waterfx::WaterDraw>| { self.pass_oceans(p, scene, warp, water_on, w); self.pass_world_quads(p, cam, &u.view_proj, warp, water_on, w, river, river_groups, strips_water, strip_flows); };
			self.pass_world(pass, scene, warp, dc, db, water_on, wrec, joined, Some(&early));
		} else {
			self.pass_world(pass, scene, warp, dc, db, water_on, wrec, joined, None);
			self.pass_oceans(pass, scene, warp, water_on, wrec);
			self.pass_world_quads(pass, cam, &u.view_proj, warp, water_on, wrec, river, river_groups, strips_water, strip_flows);
		}
		self.pass_art(pass, warp); self.pass_ground(pass, scene, cam, u, warp); // [PC] Snow & sand (groundfx/gpu.rs)
		self.pass_shop_models(pass, scene, cam, eye, aspect, wfar, warp); super::levelstats::close(pass); // [probe] RAC_LEVEL_STATS (levelstats.rs)
	}

	fn draw_particle_marks(&self, pass: &mut wgpu::RenderPass<'_>, cam: &Camera, u: &Uniforms, laps: u8) {
		let fenv = super::firefx::FireEnv { device: &self.device, queue: &self.queue, pipeline: &self.pipeline, partfx: &self.partfx, format: self.config.format, depth_format: self.depth_format, view_proj: u.view_proj };
		let size = (self.config.width, self.config.height);
		self.wfx.draw_marks(pass, &fenv, cam, size, (&self.ubuf, &self.metalenv.studio.plates), &self.ubind);
		if laps > 0 { lap(pass, "fx marks tail"); }
	}

	fn draw_particle_tail(&self, pass: &mut wgpu::RenderPass<'_>, fenv: &super::firefx::FireEnv<'_>, cam: &Camera,
		(warp, covered, fire_want): (bool, bool, bool), lens_size: Option<wgpu::Extent3d>, laps: u8) -> Vec<crate::viewer::wfx::rift_bend::Region> {
		let _trails = super::profile::span("part_trails");
		// Existing fire heat pre/comp and firebook laps end inside draw.
		// Only the work after the last such stamp gets the tail label.
		self.firefx.draw(pass, fenv, cam);
		if laps > 0 { lap(pass, "fx fire tail"); }
		let camera = (&self.ubuf, &self.metalenv.studio.plates);
		let lenses = self.wfx.draw(pass, fenv, cam, (self.config.width, self.config.height), camera, &self.ubind, lens_size);
		if laps > 0 { lap(pass, "fx weapon tail"); }
		crate::viewer::shieldfx::draw(pass, fenv, cam, fire_want);
		self.pass_pool_lines(pass, warp, covered);
		if laps > 0 { lap(pass, "fx pool lines"); }
		lenses
	}

	fn draw_particle_cover(&self, pass: &mut wgpu::RenderPass<'_>, vb: &wgpu::Buffer, ib: &wgpu::Buffer,
		runs: &[(bool, bool, u32, u32, u32)], laps: u8) {
		if laps > 0 { lap(pass, "start"); }
		pass.set_bind_group(0, &self.ubind, &[]);
		pass.set_vertex_buffer(0, vb.slice(..));
		pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
		for &(_, additive, key, first, count) in runs.iter().filter(|r| !r.0) {
			let Some(tex) = self.particle_picture(key) else { continue };
			pass.set_pipeline(&self.partfx.cover[additive as usize]);
			pass.set_bind_group(1, tex, &[]);
			pass.draw_indexed(first..first + count, 0, 0..1);
		}
		if laps > 0 { lap(pass, "fx cover"); }
	}

	fn draw_sprites(&self, pass: &mut wgpu::RenderPass<'_>, part_on: bool,
		runs: &[(bool, bool, u32, u32, u32)], all: &[Vertex],
		(tris, lvb, any_tex): (Option<&(wgpu::Buffer, wgpu::Buffer)>, Option<&wgpu::Buffer>, Option<&wgpu::BindGroup>),
		laps: u8, view_proj: &[[f32; 4]; 4]) {
		let detail = laps >= 2 && !crate::splitview::active() && !crate::viewer::passtime::draw_cost::enabled();
		if detail && laps >= 3 && groups::wanted() {
			groups::record(pass, runs, all, view_proj, |pass, batch| {
				self.draw_particle_runs(pass, part_on, batch, tris, lvb, any_tex);
			});
		} else if detail && laps == 2 {
			self.sample_particle_runs(pass, part_on, runs, all, tris, lvb, any_tex);
		} else {
			self.draw_particle_runs(pass, part_on, runs, tris, lvb, any_tex);
			if laps > 0 { lap(pass, "fx sprites"); }
		}
	}

	// Detail mode replaces the single sprite lap with <= 10 pairs. Walk
	// the original draw order once. Unsampled prefix/suffix keep the same
	// aggregate label, so no unrelated draw is charged to a sampled run.
	fn sample_particle_runs(&self, pass: &mut wgpu::RenderPass<'_>, part_on: bool,
		runs: &[(bool, bool, u32, u32, u32)], all: &[Vertex], tris: Option<&(wgpu::Buffer, wgpu::Buffer)>,
		lvb: Option<&wgpu::Buffer>, any_tex: Option<&wgpu::BindGroup>) {
		const BLOCK: usize = 8;
		let field = crate::viewer::framecsv::FIELD.load(std::sync::atomic::Ordering::Relaxed) as usize;
		let start = field % runs.len().div_ceil(BLOCK) * BLOCK;
		let end = (start + BLOCK).min(runs.len());
		if start != 0 {
			self.draw_particle_runs(pass, part_on, &runs[..start], tris, lvb, any_tex);
			lap(pass, "fx sprites");
		}
		for run in &runs[start..end] {
			self.draw_particle_runs(pass, part_on, std::slice::from_ref(run), tris, lvb, any_tex);
			let &(line, additive, _, first, count) = run;
			if line { lap(pass, "fx sample line"); continue; }
			// framebuf::quad_indices uses six indices for four vertices.
			// Only a single matching action::plate tag over the entire
			// draw identifies a mark. Never infer one from a texture key.
			let from = first as usize / 6 * 4;
			let to = from + count as usize / 6 * 4;
			let mark = all.get(from..to).and_then(|verts| {
				let [m, _, _, tag] = verts.first()?.light;
				if first % 6 != 0 || count % 6 != 0 || (tag != -16. && tag != -17.)
					|| m <= 0. || m != m as u8 as f32 { return None; }
				verts.iter().all(|v| v.light[3] == tag && v.light[0] == m).then_some(m as u8)
			});
			if let Some(m) = mark {
				crate::viewer::passtime::lap_with(pass, || format!("fx plate {m}"));
			} else {
				lap(pass, if additive { "fx sample add" } else { "fx sample over" });
			}
		}
		if end < runs.len() {
			self.draw_particle_runs(pass, part_on, &runs[end..], tris, lvb, any_tex);
			lap(pass, "fx sprites");
		}
	}

	fn draw_particle_runs(&self, pass: &mut wgpu::RenderPass<'_>, part_on: bool,
		runs: &[(bool, bool, u32, u32, u32)], tris: Option<&(wgpu::Buffer, wgpu::Buffer)>,
		lvb: Option<&wgpu::Buffer>, any_tex: Option<&wgpu::BindGroup>) {
		for &(line, additive, key, first, count) in runs {
            #[cfg(feature="scene-winner")]
            {
                let bound=if line {lvb.is_some() && any_tex.is_some()} else {
                    tris.is_some() && self.particle_picture(key).is_some()
                };
                if bound {super::submission::claim(if line {"line"} else {"particle"},1);}
                else {super::submission::lost("particle-binding",first as usize,key as usize);}
            }
			if line {
				let (Some(vb), Some(tex)) = (lvb, any_tex) else { continue };
				pass.set_pipeline(if part_on { &self.partfx.line } else { &self.line_pipeline });
				pass.set_bind_group(1, tex, &[]);
				pass.set_vertex_buffer(0, vb.slice(..));
				pass.draw(first..first + count, 0..1);
				continue;
			}
			let (Some((vb, ib)), Some(tex)) = (tris, self.particle_picture(key)) else { continue };
			pass.set_pipeline(self.part_pipeline(part_on, additive, key));
			pass.set_bind_group(1, tex, &[]);
			pass.set_vertex_buffer(0, vb.slice(..));
			pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
			pass.draw_indexed(first..first + count, 0, 0..1);
		}
	}
}

impl Gpu {
	/// Smoke on this frame (the volumes can draw: `ok` = the post targets are up and the sky/clouds pass runs)? Takes the level fires'
	/// smoke quads over (`quads` = level, the effect quads, the eye's camera), then settles the held smoke sprite quads and those
	/// quads either way.
	fn smoke_settle(smoke: &mut super::volsmoke::VolSmoke, verts: &mut BTreeMap<(u32, bool, u32), Vec<Vertex>>, quads: (usize, &[crate::prims::WorldQuad], &Camera), ok: bool) -> bool {
		smoke.gather_quads((crate::pack::get().smoke_quads)(quads.0), quads.1, quads.2.pos, ok);
		let on = ok && smoke.ready();
		smoke.settle(on, quads.2, verts);
		on
	}

	/// Whether effect quad `i` (fx texture `tex`) is drawn by an effect of its own instead of the quad pass: Fire's tongue over a flame
	/// billboard, Smoke's volume over a fire's grey column or sheet (`warp`: the warp's quads are not the effect quads).
	pub(super) fn quad_replaced(&self, i: usize, warp: bool) -> bool {
		(!warp && self.firefx.skips(i)) || (!warp && self.volsmoke.took(i))
	}

	/// The pool particles' lights (partfx.rs `lights`) with the fire's own warm lights first (firefx.rs `merge_lights`, by the Global
	/// illumination level `gi_q` = the frame's effective one: 0 under water / post off), then the weapon lights ranked in (shotlight.rs).
	/// `maps`: the light shadow maps may draw (firefx_light.rs `sway_max`).
	pub(super) fn retail_fx_lights(&self, on: bool, eye: [f32; 3], particles_q: u8) -> super::partfx::FxLights {
		// Captured additive effects already contribute via layer_fx::lit, in both draw orders.
		if !on || !super::partfx::FX_ON { return super::partfx::FxLights::default(); }
		let lit = self.layer_fx.lit();
		let inputs = self.layer_fx.light_inputs();
		let quads = self.part_verts.iter()
			.filter(|((run, additive, key), _)| *run > 0 && *run < super::super::layer_fx::ORDERED_LAYER && *additive && *key != LINE_KEY)
			.map(|((_, _, key), v)| (*key, &v[..]))
			.chain(lit.iter().map(|(key, v)| (*key, &v[..])));
		let max = super::partfx::light_count(particles_q);
		if lit.is_empty() && inputs.is_empty() {
			super::partfx::lights(quads, &self.partfx.tints, eye, max)
		} else {
			super::partfx::lights_with(quads, inputs, self.layer_fx.tints_over(&self.partfx.tints), eye, max)
		}
    }
    fn pass_fx_lights(&self, on: bool, eye: [f32; 3], particles_q: u8, (gi_q, maps): (u8, bool)) -> super::partfx::FxLights {
        let retail=self.retail_fx_lights(on,eye,particles_q);
        let base = self.firefx.merge_lights(retail, gi_q, maps);
		let kit = self.wfx.with_lights(on, crate::viewer::shieldfx::kit_light_count(), |lights| {
			let lamps = crate::viewer::shieldfx::kit_lights().chain(lights.iter().copied());
			crate::viewer::wfx::look_meteor::with_kit_lights(base, lamps.take(super::partfx::light_count(particles_q)), eye)
		});
		crate::viewer::shotlight::merge(kit, on, eye, particles_q) // [PC] weapon lights ranked in (shotlight.rs)
	}

	/// KER-92: the pool lines (untextured; any texture bind group satisfies the layout). `covered` = the lines draw with the
	/// particle pass's line pipeline (Particles Enhanced, or the water cover pass ran).
	fn pass_pool_lines(&self, pass: &mut wgpu::RenderPass<'_>, warp: bool, covered: bool) {
		if let (false, Some(tex)) = (warp || self.line_verts.is_empty(), self.part_tex.as_ref().or_else(|| self.fx_tex.values().next())) {
			let vb = crate::viewer::framebuf::upload(&self.device, &self.queue, "particle lines", bytemuck::cast_slice(&self.line_verts), wgpu::BufferUsages::VERTEX);
			pass.set_pipeline(if covered { &self.partfx.line } else { &self.line_pipeline });
			pass.set_bind_group(1, tex, &[]);
			pass.set_vertex_buffer(0, vb.slice(..));
			pass.draw(0..self.line_verts.len() as u32, 0..1);
		}
	}

	/// [PC] The planar mirrors (mirror.rs) of the picked planes, one pass and layer each; then what lies under the water (mirror.rs
	/// `draw_bed`), for the clear shallows and the lava's shore glow (with the geometric sea waves (waterfx.rs `sea_waves`) between:
	/// the shore map from the bed, the sea's grid).
	pub(super) fn pass_water_views(&self, enc: &mut wgpu::CommandEncoder, cuts: &mut super::presenter::Cuts, scene: &Scene, u: &Uniforms, mirrors: &[f32], ties: Option<&super::bindless::Runs>) {
		let u = &self.water_uniforms(u); // [PC] retail's key light where the water keeps it (gpu/lighting.rs)
		for (k, &h) in mirrors.iter().enumerate() {
			if let Some(target) = self.waterfx.mirror_target(k) {
				self.draw_mirror(enc, scene, u, h, k, target, ties);
				cuts.cut(&self.device, enc, "f_mir");
			}
		}
		if let Some(target) = self.waterfx.bed_target() {
			self.draw_bed(enc, scene, u, target, ties);
			cuts.cut(&self.device, enc, "f_bed");
		}
	}

	/// RAC_WATER_LOG: the frame's water draws, the mirror planes picked and the flat planes below the eye.
	pub(super) fn log_water(&self, wrec: &[super::waterfx::WaterDraw], mirrors: &[f32], water_frame: Option<&super::waterfx::WaterFrame>, eye: [f32; 3]) {
		if !water_log() {
			return;
		}
		let planes = water_frame.map(|f| super::mirror::view_stats(&wrec.iter().filter_map(|w| w.plane).collect::<Vec<_>>(), eye, super::mirror::inverse(&f.vp).as_ref())).unwrap_or_default();
		eprintln!("water: level {} draws {} ({:?}) mirrors {:?} planes (rays of 81, height) {:?} eye {:?} boxes {:?} unflat {:?} held {:?}", self.level, wrec.len(), wrec.iter().map(|w| (w.kind, w.n, w.plane.map(|b| b[0]), w.flow)).collect::<Vec<_>>(), mirrors, planes, eye, wrec.iter().filter_map(|w| w.plane).collect::<Vec<_>>(), super::mirror::hold::unflat(wrec), mirror_held());
	}
}

impl Gpu {
	/// [PC] The retail glow draws this frame (retail_glow.rs): a pack fed glow runs, a world is drawn, and either Classic lighting or a
	/// level whose pack keeps it under the Enhanced image too ([b18 E2] `Looks::retail_glow_post`: R&C3; R&C1 / R&C2 feed no runs and
	/// keep the old rule, no glow while post is on).
	pub(super) fn retail_glow_on(&self, post_on: bool) -> bool {
		glow_gate(self.retail_glow.active(), crate::viewer::no_world::on(), post_on, (crate::looks::get().retail_glow_post)(self.level))
	}
}

/// [b19 B, review 18 A m4] `retail_glow_on` as a table: glow runs fed (`active`), a world drawn, and Classic lighting or a level whose
/// pack keeps the glow under post (`post_ok` = `Looks::retail_glow_post`, false in `looks::NONE`).
fn glow_gate(active: bool, no_world: bool, post_on: bool, post_ok: bool) -> bool {
	active && !no_world && (!post_on || post_ok)
}

#[cfg(test)]
mod glow_gate_tests {
	use super::glow_gate;

	/// A pack with the default Looks (R&C1 / R&C2: `retail_glow_post` false) never draws the glow under post; Classic draws it only
	/// with runs fed (they feed none); R&C3's Looks keeps it under post. No world: never.
	#[test]
	fn the_glow_gate_with_default_looks_keeps_the_old_rule() {
		let ok = (crate::looks::NONE.retail_glow_post)(1);
		assert!(!ok, "default Looks: no glow under post");
		for (active, post_on, want) in [(true, false, true), (true, true, false), (false, false, false), (false, true, false)] {
			assert_eq!(glow_gate(active, false, post_on, ok), want, "active {active} post {post_on}");
		}
		assert!(glow_gate(true, false, true, true), "a pack that keeps it under post (R&C3)");
		assert!(!glow_gate(true, true, false, true), "no world");
	}
}
