//! Draw steps before the render passes: uniforms and sun, water and particle flags, surface image and encoder, HUD quads and
//! indirect arguments. Each step is a contiguous block of the old `Gpu::draw`, in the same order.

use super::*;

impl Gpu {
    /// Allow presentation to acquire the next image while the CPU poses
    /// the world. One outstanding request, no extra queued frame.
    pub fn prepare_window_image(&mut self){
        #[cfg(feature="scene-winner")]
        if self.metalenv.studio.winner.as_ref().is_some_and(|s|s.active())
            && crate::devtune::f32("early_image",1.)>0.5 && !crate::splitview::classic(){
            self.screen.prefetch(&self.presenter);
        }
    }

	/// Only the host that owns the live scene changes the light field. A background
	/// load may be cancelled, and its texture slot numbers can differ after streaming.
	pub fn studio_select(&mut self, level: usize, textures: &std::collections::HashMap<u32,rac_formats::level::Texture>) {
		crate::vram::window(self.config.width, self.config.height);
		#[cfg(feature="scene-winner")]
		crate::viewer::studio::winner::scene_in();
		// The loading screen may have drawn with the previous level's light.
		if crate::vram_stores::before_play() && ((crate::looks::get().sunless)(level) || !crate::gfx::graphics().shadows)
			&& self.sun.targets(&self.device, false, false, true) {
			rebind_metal(&self.device, &self.volfog.soft, &self.sun, &self.metalenv, (&mut self.pbind, &self.pbuf), (&mut self.mirror, &mut self.bed));
			self.ubind = level_bind(&self.device, &self.volfog.soft, &self.sun, &self.ubuf, &self.metalenv);
		}
		let chosen=crate::viewer::studio::preset(level,textures);
		let which=chosen.map(|_|level);
        // The installed scene owns the terrain key. A level can share its
        // lighting atlas across several independently packed geometries.
        let chunk = which.and_then(|_| self.scene.as_ref()?.p5.as_ref())
            .map_or(0, |p| p.chunk);
        // [b159 ST3-1] Same level, other chunk, same packet: nothing is loaded again (it was 1.6 to 2.4 GB inside one frame).
        if self.metalenv.studio.level!=which || (self.metalenv.studio.chunk!=chunk && !self.metalenv.studio.adopt_chunk(chunk)) {
			self.studio_put(chosen,chunk);
		} else {
            #[cfg(feature="scene-winner")]
            if let Some(stage)=&mut self.metalenv.studio.winner {stage.reset_scene_keys();}
		}
		self.studio_slots(level,which.is_some());
	}

	/// Every picture of an installed game: the map in play has no renderer of the new look (winner.rs `missing`).
	#[cfg(feature="scene-winner")]
	fn level_without_renderer(&mut self) {
		use crate::viewer::studio::winner::{Missing,missing};
		let (Some(level),true)=(self.metalenv.studio.level,crate::viewer::gpu_lost::new_look_only()) else {return;};
		match missing(level,self.metalenv.studio.winner.is_some()) {
			Missing::No => {}
			Missing::Over(why) => crate::viewer::gpu_lost::give_up(why),
			Missing::Again => {
				let Some(p)=crate::viewer::studio::preset_of(level) else {return;};
				let chunk=self.metalenv.studio.chunk;
				self.studio_put(Some(p),chunk);
				self.studio_slots(level,true);
			}
		}
	}

	/// [P89 MEMORY] The card runs short in play: the level's light data again, its pages one step smaller. A pause of some seconds instead of the end.
	pub fn shrink_level(&mut self) {
		#[cfg(feature="scene-winner")]
		{
			self.level_without_renderer();
			let (Some(level),true)=(self.metalenv.studio.level,self.metalenv.studio.winner.is_some()) else {return;};
			if !crate::vram::take_shrink(crate::viewer::studio::winner::STEPS) {return;}
			let Some(p)=crate::viewer::studio::preset_of(level) else {return;};
			let t=std::time::Instant::now();
			let chunk=self.metalenv.studio.chunk;
			self.studio_put(Some(p),chunk);
			self.studio_slots(level,true);
			eprintln!("memory: map {level} loaded again at page step {} in {} ms",crate::vram::step(),t.elapsed().as_millis());
		}
	}

	fn studio_put(&mut self, chosen: Option<&crate::viewer::studio::Preset>, chunk: usize) {
			self.studio_anchor=[0.;4];
			if self.metalenv.studio.level.is_some() { self.studio_free(); }
			let level=chosen.map(|p|p.level);
			let ready=self.studio_ready.take().filter(|r|Some(r.level)==level && r.chunk==chunk).map(|r|r.data);
			self.metalenv.studio_swap(&self.device,self.queue.sync(),chosen,chunk,self.waterfx.flow_textures(),ready);
            #[cfg(feature="scene-winner")]
            if std::env::var("RAC_R8_GLASS").is_ok_and(|v| v == "1") {
                let studio=&mut self.metalenv.studio;
                if let Some(cache)=studio.winner.as_mut().and_then(|s|s.optics.as_mut()) {
                    cache.begin(&self.device,&self.props_gpu,studio.family as usize & 3);
                }
            }
			rebind_metal(&self.device, &self.volfog.soft, &self.sun, &self.metalenv, (&mut self.pbind, &self.pbuf), (&mut self.mirror, &mut self.bed));
			self.ubind = level_bind(&self.device, &self.volfog.soft, &self.sun, &self.ubuf, &self.metalenv);
	}

	fn studio_slots(&mut self, level: usize, chosen: bool) {
		if let Some(scene)=self.scene.as_ref().filter(|_|chosen) {
			self.metalenv.studio.slots(self.queue.sync(),&scene.slot_words);
			eprintln!("studio: bound scene {level}, {} texture slots, family {}, grade {}",scene.slot_words.len(),self.metalenv.studio.family,self.metalenv.studio.grade);
		} else if crate::viewer::studio::active(level) {
			eprintln!("studio: scene {level} skipped, source pixel identity mismatch");
		}
	}

	/// [P88 MEMORY] The level is left and the next one is being read: everything of the old one leaves the card now. Before, it stayed until the new
	/// one was ready, and a 6 GB card had to hold both. The host draws no world from here until the new one is in.
	pub fn leave_level(&mut self) {
		let t = std::time::Instant::now();
		let level = self.metalenv.studio.level;
		#[cfg(feature="scene-winner")]
		crate::viewer::studio::winner::scene_in();
		crate::vram_stores::playing(false);
		self.sun.targets(&self.device, false, false, true);
		drop(self.scene.take());
		self.studio_ready = None;
		crate::vram::level_left();
		// An empty scene, as before the first level (rac3 host.rs `attach`): without one `draw` presents nothing, and the arrival page, a film
		// or the menu would stand still until the new level is in.
		self.load_scene(&[], &[], &[], &Default::default(), None, None, None, usize::MAX, &[], &Default::default(), &Default::default(), crate::occlusion::Occlusion::new(None, None), Vec::new(), 0.0, &[], &[], &[]);
		self.studio_free();
		eprintln!("memory: level {level:?} left in {} ms: {}{}", t.elapsed().as_millis(), crate::vram::kinds(&self.device), crate::vram_stores::left_over());
		crate::texpack::hudrepl::level_left();
		crate::texpack::body_mat::level_left();
		crate::vram_stores::tidy_ram();
	}

	/// [P88 MEMORY] The old level's light data leaves the card before the new one's is made: both together do not fit on small cards. The loading
	/// page is up, nothing is drawn in between.
	fn studio_free(&mut self) {
		self.metalenv.studio_swap(&self.device,self.queue.sync(),None,0,None,None);
		self.waterfx.liquid_room(&self.device,&self.metalenv.studio,false);
		self.waterfx.sky_forget();
		self.wfx.forget_scene();
		rebind_metal(&self.device, &self.volfog.soft, &self.sun, &self.metalenv, (&mut self.pbind, &self.pbuf), (&mut self.mirror, &mut self.bed));
		self.ubind = level_bind(&self.device, &self.volfog.soft, &self.sun, &self.ubuf, &self.metalenv);
		let _ = crate::viewer::gpu_lost::poll(&self.device, wgpu::PollType::wait_indefinitely());
	}

	pub(super) fn frame_uniforms(&mut self, cam: &Camera) -> Option<DrawFrame> {
		{ let _s = super::profile::span("d_ice"); self.tag_ice(); }
		self.cull_shrubs(cam);
		self.cull_ties();
		self.cull_tfrags();
		let scene = self.scene.as_ref()?;
		let aspect = self.config.width as f32 / self.config.height as f32;
		let eye = Camera { pos: [0.0; 3], yaw: cam.yaw, pitch: cam.pitch, tan_half: cam.tan_half, up: cam.up };
		let sp_un = super::profile::span("d_uniforms");
		// [PC] Draw distance High pushes the world far plane out (fardraw.rs); Low and Medium keep retail's.
		let wfar = self.world_far();
		let mut u = self.uniforms(cam, &eye, aspect, (RETAIL_NEAR, wfar));
		self.upscale.apply(&self.queue, &mut u); // [PC] RAC_UPSCALE_PREP (upscale.rs): the plain matrices kept, the frame's jitter applied
		drop(sp_un);
		// [PC] Graphics -> Lighting Enhanced (post.rs): the level pass resolves into the post scene target, the post
		// passes grade it and the HUD pass draws over the result. Dynamic shadows On adds the cascades (sunshadow.rs) from the
		// level's key light. Classic: the frame below is drawn exactly as before (the shadow uniforms stay zero).
		let gfx = crate::gfx::graphics();
		let post_on = crate::splitview::fx(gfx.enhanced() && self.modern_ok && !super::super::pipe_guard::off(super::super::pipe_guard::Effect::Post)); // [PC] split view: the one gate of every Enhanced pass below (pipe_guard.rs: off when the driver refused the post shaders)
		let sp_sun = super::profile::span("d_sun");
		let sunless = (crate::looks::get().sunless)(self.level);
		let casts = super::sunshadow::casts(post_on, gfx.shadows, scene.warp_shown, self.ship_fight, sunless);
		let points = post_on && !scene.warp_shown && gfx.shadows && self.sun.fire_maps(gfx.gi_q, true) > 0;
		let changed = self.sun.targets(&self.device, casts, points, false);
		let sun = match casts && !super::super::pipe_guard::off(super::super::pipe_guard::Effect::SunShadow) {
			true => {
				let rows = self.sun_rows();
				let id = scene.world_verts.len() ^ (scene.radius.to_bits() as usize) << 20;
				self.sun.frame(cam, aspect, &rows, id, super::sunshadow::with_far(super::sunshadow::quality(gfx.shadows_q), (crate::looks::get().sun_far)(self.level)) /* [PC] b75 SH2: the far cascade */, (crate::looks::get().sun_mobys_only)(self.level).then(|| (&self.shadow.casters[..], (crate::looks::get().sun_small_casters)(self.level))), (crate::looks::get().sun_min_rise)(self.level))
			}
			false => None,
		};
		drop(sp_sun);
		super::sunshadow::write_uniforms(&mut u, sun.as_ref());
		// [PC] Enhanced flag for the shaders (`crisp_leaf`).
		u.sun_texel[3] = if !post_on { 0.0 } else if sun.is_some() && (crate::looks::get().sun_face_test)(self.level) { 2.0 } else { 1.0 }; // [PC] b103 W4: 2 = Enhanced + the receiver face test (sunrecv.wgsl `sun_baked`)
		// [PC] b75 SH: + 0.25 = the roof rule (sunrecv.wgsl `sun_roof`, sunshadow/roof.rs; `Looks::sun_roof_free`, off for R&C1 / R&C2).
		if post_on && sun.is_some() && (crate::looks::get().sun_roof_free)(self.level) && self.sun.roof_ok() {
			u.sun_texel[3] += 0.25;
		}
		u.keep_tail[1] = if post_on && crate::viewer::metalfx::active() { 1.0 } else { 0.0 };
		// [PC] Metal On / Off pipeline set for this pass (metalpipe.rs: Off runs the level shader without the metal code). A split
		// frame's Classic pass is recorded and submitted before its Enhanced pass, so one flag per prepare is right.
		crate::viewer::metalpipe::set_on(u.keep_tail[1] > 0.0);
		// [PC] Metal: the first On frame makes the real sources (metalenv.rs), a new render size a new reflection source; then the groups
		// that hold the old ones are rebound. Off allocates none. Before the uniforms: a remade source is not read this frame.
		if self.metalenv.alloc(u.keep_tail[1] > 0.0, self.config.width, self.config.height) || changed {
			rebind_metal(&self.device, &self.volfog.soft, &self.sun, &self.metalenv, (&mut self.pbind, &self.pbuf), (&mut self.mirror, &mut self.bed));
			self.ubind = level_bind(&self.device, &self.volfog.soft, &self.sun, &self.ubuf, &self.metalenv);
		}
		self.metalenv.write_uniforms(&mut u, self.level);
		self.metalenv.plan_planar(&mut u, &scene.metal_floors, cam.pos, scene.warp_shown); // [PC] Metal: the planar floor reflection (metalplanar.rs)
		if post_on && !scene.warp_shown && self.metalenv.studio.level==Some(self.level) {
			crate::viewer::studio::light(&mut u,self.studio_anchor,self.metalenv.studio.family);
		}
		if !crate::splitview::classic() {
			self.waterfx.mirror_cull.set_metal(self.metalenv.planar_height()); // [PC] next frame's tfrag cull (gpu/mirror_cull.rs), not the Classic half's
		}
		[u.keep_tail[2], u.keep_tail[3]] = super::super::moby_fire::words(!super::super::moby_fire::classes(self.level).is_empty(), self.firefx.shown());
		u.sun_q[3] = crate::texfilter::enabled(post_on) as u8 as f32;
		u.detail = crate::viewer::detailfx::uniform(crate::detail_option::level(), post_on); // [PC] Surface detail (detailfx.wgsl; zero = Off / Classic)
		u.crater.0[0][3] = crate::snow_option::level() as f32;
		u.detail[3] = crate::viewer::tie_drop::lane(self.config.width, self.config.height); // [R3] b75 TD: the PS2 tie triangle drop (tie_drop.rs; 0 = off)
		// Negative values clip only scenery fragments. Keep both opaque Z
		// prepasses in lockstep with the colour pass, including the blend mask.
		if self.tie_near > 0.0 { u.detail[3] = -self.tie_near; }
		// [PC] Volumetric fog (volfog/frame.rs `Plan`): decided here, from the inputs the pass is drawn with, so retail's own fog is faded
		// exactly while the pass draws (Classic, under water, a level without a volume: 1.0 = the retail picture, the same frame).
		let sp_fog = super::profile::span("d_fog");
		// [PC] An Enhanced pass at Water Classic / Off runs no underwater pass, so no amount of it is left (underwater.rs `settle`; not
		// in the Classic half of the split view, whose Graphics read Classic while the other half runs the pass).
		if post_on {
			self.under.settle(gfx.water);
		}
		// A loaded volume supplies camera-to-surface scattering and sun occlusion itself.
		let fog_active = crate::devtune::f32("test_no_air",0.)<0.5 && post_on && u.eye[3] >= -0.5 && !scene.warp_shown && !self.ship_fight && !(gfx.water && self.under_flag) && !self.under.active()
			&& super::super::volfog::soft::fits_extra((self.config.width, self.config.height), crate::viewer::metalfx::diag::extra_bytes((self.config.width, self.config.height)), super::super::volfog::soft::buffer_limit(&self.device.limits()));
		let fog = super::super::volfog::Plan::new(&gfx, self.level, u.fog, fog_active, &self.volfog.ocean_heights);
		if fog.is_none() {
			self.volfog.idle();
		}
		crate::gfx::set_gs_scale(super::super::volfog::retail_fog_scale(fog));
		let gi_eff = if post_on && !self.under_flag && !self.under.active() { gfx.gi_q } else { 0 }; // (as `frame_target`'s gi_level)
		// [PC] Weapon lights (shotlight.rs): into the free point-light slots before the level uniform is written; gate = `part_on` + GI not Off.
		crate::viewer::shotlight::frame(&mut u.points, cam.pos, post_on && gfx.particles && !scene.warp_shown && gi_eff > 0, self.level, gi_eff); // [PC] weapon lights: on and how many by the frame's effective Global illumination
		self.queue.write_buffer(&self.ubuf, 0, bytemuck::bytes_of(&super::super::volfog::fade_retail_fog(u)));
		drop(sp_fog);
		// [PC] PREVIEW (vegfx.rs, RAC_VEG): more vegetation with Lighting Enhanced.
		let sp_veg = super::profile::span("d_veg");
		self.firefx.burn_follow(cam.pos);
		let burn = self.firefx.burn_rows(); // [PC] burnt grass (vegfx/burn.rs, burn map vegfx/burnmap.rs)
		self.veg.prepare(&self.queue, scene, post_on && !super::super::pipe_guard::off(super::super::pipe_guard::Effect::Veg) && !scene.warp_shown && !self.ship_fight, cam.pos, &u.view_proj, &burn, self.firefx.burn_follow(cam.pos), self.metalenv.studio.winner.as_ref().filter(|w| w.active()).map(|w| &w.coverage.ground));
		drop(sp_veg);
		Some(DrawFrame { aspect, eye, wfar, u, gfx, post_on, sun, fog })
	}

	pub(super) fn frame_effects(&mut self, cam: &Camera, dc: &DrawFrame) -> Option<DrawFx> {
		let scene = self.scene.as_ref()?;
		let (aspect, wfar, post_on, gfx, u) = (dc.aspect, dc.wfar, dc.post_on, dc.gfx, &dc.u);
		// [PC] Graphics -> Water Enhanced (waterfx.rs): the level pass records its water draws for the water pass.
		let water_on = post_on && gfx.water && !super::super::pipe_guard::off(super::super::pipe_guard::Effect::Water) && !scene.warp_shown && !self.ship_fight;
		let mut wrec: Vec<super::waterfx::WaterDraw> = Vec::new();
		let strips_water = water_on && super::waterfx::strips_are_water(self.level);
		self.waterfx.clear_falls();
		let sp_strip = super::profile::span("d_fx_strip");
		let strip_flows = if strips_water { self.waterfx.strip_flows(&self.strip_draws) } else { Vec::new() };
		drop(sp_strip);
		// [PC] Water Enhanced: a river drawn as effect quads (Batalia) goes to the water pass, grouped by its flow downstream.
		let sp_river = super::profile::span("d_fx_river");
		let river: Vec<usize> = match super::waterfx::river_fx_tex(self.level).filter(|t| water_on && self.fx_tex.contains_key(t)) {
			Some(t) => (0..self.fx_quads.len()).filter(|&i| !self.fx_quads[i].additive && crate::prims::plain_tex(self.fx_quads[i].tex) == t).collect(),
			None => Vec::new(),
		};
		let river_groups = if river.is_empty() { Vec::new() } else { self.waterfx.quad_flows(&river.iter().map(|&i| (self.fx_quads[i].pos, self.fx_quads[i].uv)).collect::<Vec<_>>()) };
		drop(sp_river);
		// [PC] Water Enhanced: waterfall sheets drawn as effect quads (Pokitaru) churn the water at their feet.
		let sp_falls = super::profile::span("d_fx_falls");
		let fall_tex = super::waterfx::fall_fx_tex(self.level);
		if water_on && !fall_tex.is_empty() {
			use crate::prims::{plain_tex, FX_REFILL};
			self.waterfx.sheet_falls(self.level, self.fx_quads.iter().filter(|q| fall_tex.contains(&(plain_tex(q.tex) & !FX_REFILL))).map(|q| (q.pos, q.uv, q.colour, q.tex & FX_REFILL != 0)));
		}
		drop(sp_falls);
		// [PC] Graphics -> Particles Enhanced (partfx.rs): the level pass keeps its MSAA colour for the particle pass.
		let part_on = post_on && gfx.particles && !scene.warp_shown;
		// [PC] Graphics -> Sun rays On (post.rs `fs_rays`): from the sun the level's sky paints (`sky_sun`); off in ship fights.
		let rays = match post_on && gfx.sun_rays && !scene.warp_shown && !self.ship_fight {
			true => match super::post::sky_sun(self.level) {
				Some(to) => super::post::sun_on_screen(&u.view_proj, cam.pos, to.map(|c| -c), 1.0),
				// [PC] No painted sun known (R&C2): the rays come from the level's key light (Looks::rays_from_key).
				None if (crate::looks::get().rays_from_key)(self.level) => {
					let (a, b, t, _) = self.hero_env;
					super::sunshadow::key_light(&self.light_rows(), a, b, t).and_then(|(dir, luma)| super::post::sun_on_screen(&u.view_proj, cam.pos, dir, luma))
				}
				None => None,
			},
			false => None,
		};
		if crate::viewer::gfxq::sun_log() && post_on && gfx.sun_rays {
			eprintln!("sun rays: level {} sun uv/strength {:?}", self.level, rays);
		}
		// Dev only (RAC_TUNE=sun_x=0.6,sun_y=0.3): the sun at a fixed screen uv, to time the ray passes without aiming the camera at it.
		let rays = match (post_on && gfx.sun_rays, crate::devtune::f32("sun_x", -1.0)) {
			(true, x) if x >= 0.0 => Some(([x, crate::devtune::f32("sun_y", 0.3)], 1.0)),
			_ => rays,
		};
		self.post.rays_tight = self.volclouds.sky.skip() != 0;
		let sp_wf = super::profile::span("d_fx_wf");
		let water_frame = water_on.then(|| {
			let rows = self.light_rows();
			let (a, b, t, _) = self.hero_env;
			super::waterfx::WaterFrame {
				vp: u.view_proj,
				eye: cam.pos,
				proj: [cam.tan_half * aspect, cam.tan_half, RETAIL_NEAR, wfar],
				key: super::sunshadow::key_light(&rows, a, b, t),
				fog: [u.fog_colour[0], u.fog_colour[1], u.fog_colour[2]],
				level: gfx.water_q,
				game: self.level,
				waves: gfx.waves,
			}
		});
		drop(sp_wf);
		Some(DrawFx { water_on, wrec, strips_water, strip_flows, river, river_groups, part_on, rays, water_frame })
	}

	pub(super) fn frame_target(&mut self, cam: &Camera, dc: &DrawFrame) -> Option<(DrawTarget, Vec<Quad>)> {
		self.scene.as_ref()?;
		let (aspect, post_on, gfx, sun) = (dc.aspect, dc.post_on, dc.gfx, &dc.sun);
		let sp_warp = super::profile::span("d_warp");
		self.write_warp_uniforms(cam, aspect);
		let warp_hud = self.warp_hud(self.config.width as f32, self.config.height as f32);
		drop(sp_warp);
		super::profile::lap(super::profile::Phase::Cull);
        #[cfg(feature="scene-winner")]
        let staged_as = if dc.u.eye[3] < 0. && self.screen.image_requested()
            && !crate::splitview::classic() && self.metalenv.studio.winner.as_ref().is_some_and(|w| w.active()) {
            self.metalenv.studio.trace.as_mut().and_then(|t| t.stage_chunks(&self.queue))
        } else { None };
        #[cfg(not(feature="scene-winner"))]
        let staged_as = None;
		// [PC] Split view (split.rs): the Classic pass draws into the offscreen target and acquires / presents nothing.
		let frame = match crate::splitview::classic() {
			true => None,
			false => Some(self.acquire_frame(staged_as.is_some())?),
		};
		let view = match &frame {
			// [PC] Render scale (rscale.rs): below / above 100 % the frame is drawn into the offscreen picture and copied to `frame` in frame_finish.
			Some(f) => self.rscale_view().or_else(|| self.abox_view()).unwrap_or_else(|| f.texture().create_view(&Default::default())), // [PC] or the Aspect ratio box picture (aspect_pass.rs)
			None => super::split::view()?,
		};
		let (frame, view) = self.frame_sizes_check(frame, view)?; // [PC] frame_sizes.rs: targets of another plan = frame skipped, planned again
		let scene = self.scene.as_ref()?;
		let sp_tgt = super::profile::span("e_tgt");
		let mut enc = self.device.create_command_encoder(&Default::default());
		{ let pg = &mut self.props_gpu; pg.lean.record(&self.device, &self.queue, &mut enc, &pg.pose); }
		crate::viewer::furfx::prop::record(scene,&self.props_gpu,&self.device,&self.queue,&mut enc);
		if let Some(trace)=&mut self.metalenv.studio.trace {
			let stamp=crate::viewer::passtime::open(&mut enc,"live AS");
			#[cfg(feature="scene-winner")]
			if let Some(w)=self.metalenv.studio.winner.as_ref() { let _s=super::profile::span("as_guests"); trace.follow_moved(&self.device,&mut enc,w.coverage.guests()); }
            {
                let _span=super::profile::span("as_prepare");
                #[cfg(feature="scene-winner")]
                let direct = (dc.u.eye[3] < 0. && self.metalenv.studio.winner.is_some()
                    && crate::devtune::f32("r5_direct_as", 0.) > 0.5)
                    .then(|| self.queue.direct_batch());
                #[cfg(not(feature="scene-winner"))]
                let direct = None;
                trace.record(direct.as_ref().unwrap_or(&self.queue), &mut enc, dc.u.eye[3] < 0., staged_as);
                #[cfg(feature="scene-winner")]
                if let Some(map)=self.metalenv.studio.winner.as_ref().and_then(|stage|stage.shadow_map.as_ref()) {
                    map.record(&self.queue,&mut enc,trace,self.studio_anchor);
                }
                if crate::viewer::studio::tap28::replay() { trace.capture_final(); }
            }
            crate::viewer::passtime::close(&mut enc,stamp);
			if let Some(rx) = &mut self.receivers {
				rx.encode(&self.device, &mut enc, &self.ubind, scene, &self.props_gpu.bind, self.depth.texture().size(),
					dc.u.view_proj, dc.world_eye(), dc.u.eye[3] < -0.5 && !scene.warp_shown, trace.receivers.as_ref());
			}
		}
		#[cfg(feature="scene-winner")]
        if super::pass_water::dump_field() {
            eprintln!("quad_matrix {:?} eye {:?}",dc.u.view_proj,dc.u.eye);
        }
        let display_size=self.win_size();
        let mut fire_rows=None;
        #[cfg(feature="scene-winner")]
        let retail_fire=if self.metalenv.studio.winner.is_some() && dc.post_on && gfx.particles {
            self.retail_fx_lights(true,cam.pos,gfx.particles_q)
        }else{crate::viewer::partfx::FxLights::default()};
        #[cfg(feature="scene-winner")]
        let air_share=super::super::fardraw::air(self.far_draw(),self.level);
        #[cfg(feature="scene-winner")]
        let film_rows=self.film_rows();
        #[cfg(feature="scene-winner")]
        if let Some(stage)=&mut self.metalenv.studio.winner {
            let allow=dc.u.eye[3]< -0.5 && !scene.warp_shown && scene.p5.as_ref().is_some_and(|s|s.chunk==stage.chunk) && dc.post_on
                && !self.ship_fight && crate::splitview::fx(true);
            let volumes=self.volume_buf.is_some() && self.volume_counts!=(0,0) && dc.sun.is_none()
                && !super::super::pipe_guard::off(super::super::pipe_guard::Effect::ShadowVol)
                && ((scene.props_shown && !scene.props_late.is_empty()) || (self.shadow.marker_late && scene.marker_shown));
            let cells=&self.water_quads[..crate::viewer::shieldfx::water_quads_drawn(self.water_quads.len())];
            let cover=water_cover::Cover::of(self.level,cells,cam.pos);
            let liquid=allow && gfx.water && (crate::looks::get().split_water_quads)(self.level) &&
                !self.under_flag && !self.under.active() && !dskip("quads") &&
                !super::super::pipe_guard::off(super::super::pipe_guard::Effect::Water);
            let queue={let _span=super::profile::span("winner_flush");self.queue.sync()};
            // An atmospheric ocean can be separate from the game's local liquid pass.
            let offshore=allow && !self.under_flag && !self.under.active() && !dskip("quads")
                && (gfx.water || !(crate::looks::get().split_water_quads)(self.level))
                && !super::super::pipe_guard::off(super::super::pipe_guard::Effect::Water);
            stage.water_cells(&self.device,queue,self.level,scene,liquid,cells,cover.is_some(),offshore,gfx.waves,|a|{
                self.fx_tex.contains_key(&crate::prims::plain_tex(a.tex)) && !cover.as_ref().is_some_and(|c|c.hides(a))
            });
            // The wakes and rings on the water drawn here (waterfx/touch.rs).
            if let Some(b)=stage.water_box() {
                let now=self.waterfx.clock();
                let fx=&mut self.waterfx;
                stage.water_touch(queue,&fx.touch.rows(now,b,&mut fx.thrown));
            }
            let visible=allow && gfx.particles && !self.under_flag && !self.under.active();
            let enabled=visible && gfx.gi_q>0;
            if enabled {
                // Gather before extracting the current view. draw_passes consumes this same set once.
                self.firefx.gather(self.level,&self.fx_quads,cam,self.post.scene().is_some() && self.post.glow().is_some());
                fire_rows=Some(self.firefx.surface_lights(gfx.gi_q,dc.post_on && gfx.shadows,cam.pos));
            }
            stage.air_share(queue,air_share);
            if self.level==26 {
                stage.retail_veil(dc.u.fog_colour,dc.u.fog,dc.fog.map(|_| super::super::volfog::retail_fog_scale(dc.fog)));
            } else {
                stage.distant_veil(self.fog_live, self.fog_film);
            }
            stage.film_light(film_rows);
            // The fast stage runs selective RT reflections on every active view.
            // Original, a skipped view, and an empty source set all upload zero.
            self.wfx.with_reflection_cores(allow && gfx.enhanced() && gfx.particles,
                |cores|stage.set_wfx_cores(cores));
            self.wfx.with_lights(enabled,crate::viewer::shieldfx::kit_light_count(),|lamps|stage.feed_lamps(enabled,visible,lamps,fire_rows.as_deref().unwrap_or(&[]),&retail_fire,cam,self.metalenv.studio.lighting.emitters()));
            stage.l01_lights(&self.metalenv.studio.lighting, enabled);
            let _span=super::profile::span("winner_cpu");
            if crate::viewer::studio::tap28::field(){
                if let Some(b)=&self.metalenv.studio.probe28 {queue.write_buffer(b,0,bytemuck::cast_slice(&[0u32,400]));}
                eprintln!("tap fog {:?} colour {:?} grade {}",dc.u.fog,dc.u.fog_colour,self.metalenv.studio.grade);
            }
            {let _s=super::profile::span("w_boxes"); stage.surface_anchor(self.studio_anchor,self.metalenv.studio.trace.as_ref());}
            stage.shown=display_size.0;
            stage.record(&self.device,queue,&mut enc,cam,self.studio_anchor[3],dc.wfar,self.msaa.texture().format(),&self.depth,allow,self.upscale.outputs().map_or([0.;2],|o|o.2),scene,volumes,&self.props_gpu,dc.u.view_proj);
        }
        #[cfg(feature="scene-winner")]
        let replaced=self.metalenv.studio.winner.as_ref().is_some_and(|s|s.active());
        #[cfg(not(feature="scene-winner"))]
        let replaced=false;
        if !replaced && let Some(layers)=&scene.p5 {
            layers.classify(&self.device,&self.depth,&self.queue,&mut enc,dc.u.view_proj,dc.world_eye());
        }
		if let Some(g) = &scene.tie_gpu {
			g.encode(&mut enc);
		}
		if let Some(h) = &scene.marker_gpu {
			h.record(&mut enc);
		}
		let mut cuts = super::presenter::Cuts::new();
		// [PC] Global illumination (post.rs `fs_gi`): with Lighting Enhanced, not under water (the underwater look replaces the light).
		let gi_level = if post_on && !self.under_flag && !self.under.active() { gfx.gi_q } else { 0 };
		if post_on {
			self.post.prepare(&self.device, self.config.width, self.config.height, &self.depth, gi_level);
			// [PC] Volumetric fog (volfog/soft.rs): the no-Z texel buffer emptied for this frame; a new one is rebound in group 0.
			// Without a fog plan this frame its header is zeroed instead and nothing is emptied (b104 RV2c-F1).
			// [PC] b119 M find-out (metalfx/diag.rs, RAC_METAL_DIAG; off = both calls return at once, fog flag unchanged).
			let md_size = (self.config.width, self.config.height);
			crate::viewer::metalfx::diag::before(&self.device, &mut enc, self.volfog.soft.buffer(), md_size);
			if self.volfog.soft.prepare(&self.device, &self.queue, &mut enc, md_size, dc.fog.is_some() || crate::viewer::metalfx::diag::on()) {
				// (None = too large for a storage binding: the off buffer, as at start-up.)
				self.ubind = level_bind(&self.device, &self.volfog.soft, &self.sun, &self.ubuf, &self.metalenv);
			}
			crate::viewer::metalfx::diag::after(&mut enc, self.volfog.soft.buffer(), md_size);
		}
		drop(sp_tgt);
		if let Some(f) = &sun {
			let skin = Some((&self.props_gpu.bind, scene.props_sj.as_ref()));
			self.sun.encode(&self.device, &self.queue, &mut enc, scene, f, skin);
			if dc.u.sun_texel[3].fract() > 0.125 {
				self.sun.roof_encode(&self.queue, &mut enc, scene, self.level, [dc.u.eye[0], dc.u.eye[1], dc.u.eye[2]]); // [PC] b75 SH: the roof map (redrawn only when the camera left its window)
			}
			cuts.cut(&self.device, &mut enc, "f_sun");
		}
		let sp_tgt = super::profile::span("e_tgt");
		self.draw_item_panel(&mut enc, cam, scene);
		cuts.cut(&self.device, &mut enc, "f_pre");
		drop(sp_tgt);
		let rs = !crate::splitview::classic() && !self.rscale.scaled() && !self.upscale.slot_on() && !self.abox_on() && self.reshade_begin(); // ReShade only at render scale 100 %, never with RAC_UPSCALE or an Aspect ratio box
		Some((DrawTarget { frame, view, enc, cuts, gi_level, rs, fire_rows }, warp_hud))
	}

	/// The next window image. The surface holds one acquired image at a time: the previous frame's present (on the present thread)
	/// must have returned before the next acquire, or wgpu panics "Surface image is already acquired"
	/// None = skip the frame (surface outdated / lost: reconfigured).
	pub(super) fn acquire_frame(&mut self, staged_as: bool) -> Option<crate::viewer::fgen::present::FrameImage> {
		use crate::viewer::fgen::present::Acquired;
		{
            let _span=super::profile::span("present_drain");
            self.presenter.flush();
        }
        self.screen.clear_pending(); // [PC] fgen/present.rs: a dropped frame's generation inputs never reach this frame
		// Submit N-1 has settled. Stage this frame's existing writes while
		// the present worker acquires the image. No command submission here.
		#[cfg(feature="scene-winner")]
		let staged = self.screen.image_requested()
			&& self.metalenv.studio.winner.as_ref().is_some_and(|s| s.active())
			&& crate::devtune::f32("r5_overlap", 0.) > 0.5;
		#[cfg(not(feature="scene-winner"))]
		let staged = false;
		if staged {
			let _span = super::profile::span("r5_stage");
			self.queue.sync();
		}
		let acquire = crate::runlog::waiting("the GPU driver's next window image (vsync / swapchain)");
		self.screen.sl_begin(); // [S3] fgen/sl.rs: DLSS frame generation's frame token, Reflex sleep and markers
		let image = { let _span=super::profile::span("swap_image"); self.screen.acquire() };
		// An early flush emptied the list that would trigger settle_listed.
		if (staged || staged_as) && !matches!(&image, Acquired::Frame(_)) {
			self.queue.sync().submit(std::iter::empty());
		}
        let frame = match image { // [PC] fgen/present.rs: wgpu's surface texture or our own swapchain's image
			Acquired::Frame(f) => f,
            #[cfg(windows)]
            Acquired::LostOwn => {
                let config=crate::viewer::gpu::rscale::window_config(&self.config,self.real_size());
                self.screen.fall_back(&self.device,&config,"swapchain acquisition failed");
                self.presenter.settle_listed(true);
                return None;
            }
			Acquired::Outdated => {
				self.presenter.flush();
				self.reconfigure_surface();
				self.presenter.settle_listed(true); // [PC] ntex: no hand-over for this frame: its writes are applied, not kept
				return None;
			}
			_ => {
				self.presenter.settle_listed(true);
				return None;
			}
		};
		drop(acquire);
		super::profile::lap(super::profile::Phase::Acquire);
		Some(frame)
	}

	pub(super) fn frame_buffers(&mut self, warp_hud: Vec<Quad>, dc: &DrawFrame) -> Option<DrawBufs> {
		let _sp = super::profile::span("e_bufs");
		self.ach_icons_ensure();
		let scene = self.scene.as_ref()?;
		// Overlay quads to clip space, one draw per run of the same texture.
		let (sw, sh) = (self.config.width as f32, self.config.height as f32);
		crate::omni::draw::note_view(&self.hud, RETAIL_OV_TEX, sw, sh);
		let (mut hv, mut hi, mut hd) = (Vec::new(), Vec::new(), Vec::<(Draw, bool)>::new());
		// BRIDGE-36 (c4): the draw group of the first quad after the prompt model (`hud_split`).
		let (split, mut split_group) = (self.hud_split.filter(|&s| s <= self.hud.len()), None);
		for (qi, q) in self.hud.iter().chain(&warp_hud).enumerate() {
			let at_split = split == Some(qi);
			if at_split {
				split_group = Some(hd.len());
			}
			let [x, y, w, h] = q.rect;
			let base = hv.len() as u32;
			// [PC] Sharp title / main menu (hudsharp.rs): the quad's UV rectangle rides in the flat vertex light; off: zero as before.
			let sharp = super::hudsharp::wants(q.tex, self.hud_textures.len());
			let (cx, cy, (sa, ca)) = (x + w / 2.0, y + h / 2.0, q.angle.sin_cos());
			for (k, (px, py, u, v)) in [(x, y, q.uv[0], q.uv[1]), (x + w, y, q.uv[2], q.uv[1]), (x + w, y + h, q.uv[2], q.uv[3]), (x, y + h, q.uv[0], q.uv[3])].into_iter().enumerate() {
				// BRIDGE-74: four free corners (window pixels) replace the rotated rect, with the same UV pattern.
				let (px, py) = match q.corners {
					Some(c) => (c[k][0], c[k][1]),
					None => {
						let (dx, dy) = (px - cx, py - cy);
						(cx + dx * ca - dy * sa, cy + dx * sa + dy * ca)
					}
				};
				let [r, g, b, a] = q.colour;
				hv.push(Vertex { pos: [px / sw * 2.0 - 1.0, 1.0 - py / sh * 2.0, 0.0], uv: [u, v], normal: [0.0; 3], colour: [r, g, b, a.abs()], light: if sharp { q.uv } else { [0.0; 4] } });
			}
			let add = q.colour[3] < 0.0;
			if let Some((d, _)) = hd.last_mut().filter(|(d, a)| !at_split && d.texture == q.tex && *a == add && (d.inst != 0) == sharp) {
				d.count += 6;
			} else {
				// `inst` (unused by the HUD pipelines) marks a sharp group.
				hd.push((Draw { inst: sharp as u32, cull: 0, texture: q.tex, start: hi.len() as u32, count: 6 }, add));
			}
			hi.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
		}
		if split == Some(self.hud.len()) && split_group.is_none() {
			split_group = Some(hd.len());
		}
		// [PC] perf round 3 (bindless.rs): this frame's tie and shrub draw lists as indirect arguments (multi-draw runs).
		let sp_args = super::profile::span("d_args");
		let multi = match (&mut self.bindless, &scene.tex_array) {
			(Some(bl), Some(_)) if bl.indirect.is_some() => {
				let mut args = Vec::with_capacity(scene.ties.draws.len() + scene.shrub_opaque.len() + scene.shrub_faded.len());
				let ties = super::bindless::push_args(&mut args, scene.ties.draws.iter().copied(), true);
				let opaque = super::bindless::push_args(&mut args, scene.shrub_opaque.iter().map(|&k| scene.shrubs.draws[k]), true);
				let faded = super::bindless::push_args(&mut args, scene.shrub_faded.iter().map(|&k| scene.shrubs.draws[k]), false);
				bl.tie_alpha = if dc.post_on && !scene.warp_shown {
					crate::viewer::tie_alpha::build(&mut args, &ties, scene, &dc.u.view_proj, bl.tiez.is_some())
				} else { Default::default() };
				bl.write_args(&self.device, &self.queue, &args);
				Some((ties, opaque, faded))
			}
			_ => None,
		};
		drop(sp_args);
		let sharp_pipes = hd.iter().any(|(d, _)| d.inst != 0).then(|| super::hudsharp::pipelines(&self.device, &self.pipeline, &self.tex_layout, self.config.format, self.depth_format)).flatten();
		let hud_buffers = (!hv.is_empty()).then(|| {
			let vb = crate::viewer::framebuf::upload(&self.device, &self.queue, "hud vertices", bytemuck::cast_slice(&hv), wgpu::BufferUsages::VERTEX);
			let ib = crate::viewer::framebuf::upload(&self.device, &self.queue, "hud indices", bytemuck::cast_slice(&hi), wgpu::BufferUsages::INDEX);
			(vb, ib)
		});
		Some(DrawBufs { sw, sh, hd, split_group, multi, sharp_pipes, hud_buffers })
	}

}

/// Group 0 of the level pass: the fog's no-Z buffer when there is one (volfog/soft.rs), else the off buffer. (Free fn over the parts:
/// the callers hold `scene`, a borrow of `self.scene`.)
fn level_bind(device: &wgpu::Device, soft: &super::super::volfog::soft::Soft, sun: &super::sunshadow::SunShadow, ubuf: &wgpu::Buffer, metal: &super::metalenv::MetalEnv) -> wgpu::BindGroup {
	let layout = soft.layout();
	match soft.buffer() {
		Some(buf) => device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("uniforms"), layout, entries: &sun.entries_soft(ubuf, buf, metal, true) }),
		None => device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("uniforms"), layout, entries: &sun.entries_level(ubuf, metal) }),
	}
}

/// The first frame with Metal On made the real sources (metalenv.rs `alloc`): the persistent group 0 that hold the 1 x 1 stand-ins
/// (the 8 preview panels', the mirrors' and the mirror bed's; the level's is `level_bind`) are rebuilt over the same uniform buffers.
fn rebind_metal(device: &wgpu::Device, soft: &super::super::volfog::soft::Soft, sun: &super::sunshadow::SunShadow, metal: &super::metalenv::MetalEnv, (pbind, pbuf): (&mut [wgpu::BindGroup; 8], &[wgpu::Buffer; 8]), (mirror, bed): (&mut Vec<super::mirror::Mirror>, &mut super::mirror::Mirror)) {
	let layout = soft.layout();
	for (bind, buf) in pbind.iter_mut().zip(pbuf) {
		*bind = device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("preview uniforms"), layout, entries: &sun.entries(buf, metal) });
	}
	for m in mirror.iter_mut().chain(std::iter::once(bed)) {
		m.rebind(device, layout, sun, metal);
	}
}
