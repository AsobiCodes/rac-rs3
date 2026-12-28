//! [PC] Enhanced image (post.rs), moved out of `draw_passes`: the level pass has ended; the water
//! views and water pass, smoke, fog, underwater, bloom / grade / GI write the graded picture back into the MSAA target, then
//! the HUD pass begins. Split view: `draw_passes` calls `post_frame` only under `DrawFrame.post_on` = `splitview::fx`
//! (prepare.rs), so the Classic half never runs it; its upscaler inputs are paused there too (split.rs, `Prep::pause`).

use super::*;

fn keep_u32() -> wgpu::Operations<u32> {
	wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store }
}

impl Gpu {
    fn complete_sun(&mut self, cuts: &mut super::presenter::Cuts, dc: &DrawFrame, single_view: bool) {
        let scene = self.scene.as_ref().unwrap();
        if cuts.needs_sun() {
            // The current water planes have now been selected, including
            // any held over from the previous frame. No submit has occurred
            // between the reserved cut and this point.
            let mut shadows = self.device.create_command_encoder(&Default::default());
            let skin = Some((&self.props_gpu.bind, scene.props_sj.as_ref()));
            let camera = single_view.then_some(dc.u.view_proj);
            self.sun.encode(&self.device, &self.queue, &mut shadows, scene, dc.sun.as_ref().unwrap(), skin, camera, Some(self.props_gpu.storage()));
            if dc.u.sun_texel[3].fract()>0.125 {
                self.sun.roof_encode(&self.queue, &mut shadows, scene, self.level, [dc.u.eye[0],dc.u.eye[1],dc.u.eye[2]]);
            }
            cuts.insert_sun(shadows);
        }
    }

	/// The post passes of a Lighting Enhanced frame (no pass may be open) and the HUD pass begun after them. `water` = the
	/// level pass's water draws, the water frame and the sun rays; `on` = (part_on, covered, smoke_on); `target` = (view,
	/// gi_level, rs) of the frame. None only without a scene (draw_passes has one).
	#[allow(clippy::too_many_arguments)]
	pub(super) fn post_frame<'e>(&mut self, mut enc: &'e mut wgpu::CommandEncoder, cuts: &mut super::presenter::Cuts, cam: &Camera, dc: &DrawFrame, db: &DrawBufs, water: (&mut Vec<super::waterfx::WaterDraw>, &Option<super::waterfx::WaterFrame>, Option<([f32; 2], f32)>), on: (bool, bool, bool), (fx_lights, smoke_fx): (&super::partfx::FxLights, &super::partfx::FxLights), target: (&mut wgpu::TextureView, u8, bool, Option<&mut Option<crate::viewer::fgen::present::FrameImage>>)) -> Option<wgpu::RenderPass<'e>> {
		let scene = self.scene.as_ref()?;
		let (aspect, wfar, gfx, u, multi) = (dc.aspect, dc.wfar, dc.gfx, &dc.u, &db.multi);
		let ((wrec, water_frame, rays), (part_on, covered, smoke_on), (view, gi_level, rs, window)) = (water, on, target);
		cuts.cut(&self.device, &mut enc, "f_fx");
		let mut feetmist = std::mem::take(&mut self.feetmist); // [PC] the sky the faded feet give way to (feetmist.rs)
		feetmist.sky(self, enc, scene, u, &super::heathaze::View::of(cam, aspect, 0, 0), self.post.scene().map_or((1, 1), |v| (v.texture().width(), v.texture().height())));
		self.feetmist = feetmist;
		// [PC] The planar mirrors (mirror.rs) of the flat water planes below the eye the view looks at most: Water High up to
		// three planes (each its own pass and layer), Medium the one, Low none (the reflection march alone, no second scene pass).
		let picked: Vec<f32> = water_frame.as_ref().map(|f| mirror_pick(self.level, &wrec, cam.pos, &f.vp, mirror_count(gfx.water_q))).unwrap_or_else(|| {
			mirror_forget();
			Vec::new()
		});
		let mirrors = self.waterfx.steady_mirrors(picked); self.firefx.set_water(&wrec); self.wfx.set_water(wrec.iter().filter_map(|d| d.bounds)); self.waterfx.over.see(cam.pos, wrec.iter().filter_map(|d| d.bounds)); self.waterfx.mirror_cull.set_water(&mirrors);
		self.log_water(&wrec, &mirrors, water_frame.as_ref(), cam.pos);
        self.complete_sun(cuts, dc, mirrors.is_empty());
        let scene = self.scene.as_ref()?;
		let water = match (&water_frame, self.post.water_inputs()) {
			// (Also with no water in view but a waterfall, which the water pass draws.)
			(Some(f), Some(inputs)) if !wrec.is_empty() || self.waterfx.has_falls() => {
				// Sludge and molten surfaces read depth only. Lava computes all four
                // shore taps using textureDimensions, so the current full-size
                // depth replaces the half-size bed without losing samples. The ordered
                // position pass has separate depth and leaves the full-size
                // scene depth intact. Hot liquids read the pre-water scene
                // directly. Colour refraction and seas still need the bed.
                self.waterfx.live_depth=false;
				let seen = self.waterfx.wants(f, &wrec); // what this picture's water reads (waterfx/unseen.rs)
				let shown: &[f32] = if seen.mirrors { &mirrors } else { &[] };
                #[cfg(feature="scene-winner")]
                if self.metalenv.studio.winner.as_ref().is_some_and(|s|s.active())
                    && !wrec.is_empty() && shown.is_empty() && !self.waterfx.has_falls()
                    && wrec.iter().all(|d| {
                        use super::waterfx::{OPAQUE_SLOT,SLUDGE_SLOT,LAVA_SLOT,PLASMA_SLOT,MOLTEN_SLOT,STILL_SLOT,STILL_DEEP_SLOT};
                        match d.flow {
                            _ if self.waterfx.idle(f, d) => true,
                            // Zero flow.z never refracts the bed or computes wave
                            // shore fade. Mixed or mirrored views still keep the bed.
                            OPAQUE_SLOT => d.plane.is_none() && matches!(d.kind,"terrain water"|"fogged quads"),
                            // A flat, off-screen basin has no water fragment that
                            // could read bed colour. Keep its flow, wakes and Z pass.
                            0 if d.kind=="inland water" => d.behind_eye,
                            SLUDGE_SLOT => d.plane.is_none(),
                            LAVA_SLOT => crate::looks::get().advanced_liquids && d.plane.is_none(),
                            PLASMA_SLOT | MOLTEN_SLOT => crate::looks::get().advanced_liquids && d.plane.is_none(),
                            // Reads the scene and its full depth, no bed, no mirror.
                            STILL_SLOT | STILL_DEEP_SLOT => true,
                            _ => false,
                        }
                    })
                    && crate::devtune::f32("winner_bed",1.)>0.5 {
                    self.waterfx.live_depth=true;
                }
                self.waterfx.positions(&self.device, &self.queue, &mut enc, &self.depth, inputs, f, &wrec, &mirrors, part_on || covered);
				cuts.cut(&self.device, &mut enc, "f_wpos");
				// Keep the cleared position mask and all consumers, including the GI copies.
				let empty_bed = !wrec.is_empty() && shown.is_empty() && !self.waterfx.has_falls()
					&& wrec.iter().all(|d| d.behind_eye && d.plane.is_none() && d.flow == super::waterfx::LAVA_SLOT);
				if !empty_bed && seen.any {
					self.pass_water_views(enc, cuts, scene, u, shown, multi.as_ref().map(|m| &m.0));
				}
				true
			}
			_ => false,
		};
		// [PC] Graphics -> Underwater look Off (under_choice.rs, read once per frame here): the underwater look and the sky map see a dry
		// camera; the volumetric fog gate (prepare.rs) keeps the raw flag, so under water retail's fog keeps its full strength.
		let under_look = crate::viewer::under_choice::look(self.under_flag);
		self.sky_build(&mut enc, scene, u, cam.pos, water_frame.is_some() && (water || under_look || self.under.active()));
		self.post.bind_water(&self.device, gi_level, if water { self.waterfx.gi_mask() } else { None });
		let wet_room = water && gfx.water_q > 0 && !scene.warp_shown && !wrec.is_empty()
			&& self.metalenv.studio.level == Some(self.level);
		let shore = water_frame.is_some() && self.metalenv.studio.level == Some(self.level)
			&& (crate::looks::get().scenic_water)(self.metalenv.studio.grade);
		self.waterfx.liquid_room(&self.device, &self.metalenv.studio, wet_room || (shore && gfx.water_q > 0));
		// [PC] Thrown water (waterspray.rs): what the water saw this picture; drops that fall back leave rings in the next one.
		let spray_now = self.waterfx.clock();
		self.waterfx.fallen(spray_now, &self.waterspray.fell, &std::mem::take(&mut self.waterspray.dived));
		self.waterspray.begin(self.level, spray_now, std::mem::take(&mut self.waterfx.thrown));
		#[cfg(feature = "scene-winner")]
		{
			let lake = self.metalenv.studio.winner.as_ref().filter(|s| s.active()).and_then(|s| s.water_box());
			self.post.own_lake = crate::viewer::studio::own_lake::row(lake);
		}
		let (panes, scene_ms) = (self.record_panes(scene, dc.post_on, part_on, &dc.u.view_proj), &self.msaa); // glass over the water (pass_panes.rs)
		let waterfx = &self.waterfx;
		let fall_tex =super::waterfx::fall_fx_tex(self.level).first().and_then(|t| self.fx_tex.get(t));
		// [PC] Water Low / Medium / High: the underwater look (underwater.rs), after the water pass, before bloom and the grade.
		let under_in = water_frame.as_ref().map(|f| super::underwater::frame(cam, aspect, under_look, self.under_surf, &wrec, f.fog, f.key.map(|k| k.0), f.level, wfar));
		// [PC] Volumetric fog (volfog.rs): after the water pass, before bloom and the grade; not under water (its own look).
		let fog = super::volfog::Input::new(&self.post, &self.sun, dc.sun.as_ref(), dc.fog, u, (self.level, self.config.width, self.config.height), (cam, aspect, wfar), &self.sun_rows());
		let fog = fog.filter(|_| !crate::viewer::no_world::on()).map(|mut f| { f.water = water.then(|| self.waterfx.gi_mask().map(|m| m.0)).flatten(); f });
		let smoke_in = if smoke_on { super::volsmoke::Input::new(&self.post, &self.sun, dc.sun.as_ref(), u, (self.level, self.config.width, self.config.height), (cam, aspect, wfar), &self.sun_rows()) } else { None };
		// [PC] Heat haze (heathaze.rs; Fire Medium / High): over the fires and the lava oceans, last in `mid`; not under water. Its
		// sources are only gathered while it may draw, and the fire cores once for the smoke and the haze (review N1 / N2).
		let haze_fire = if self.under.active() { 0 } else { crate::fire_option::level() };
		let haze_on = super::heathaze::wanted(haze_fire).is_some();
		let fire_cores = if smoke_on || haze_on { self.firefx.cores() } else { Vec::new() }; // [PC] volsmoke/fire_cut.rs
		if smoke_on { crate::diag::count(crate::diag::SMOKE_FIRES, fire_cores.len()); } // [PC] RAC_DIAG perf.csv
		let (patches, toxic) = if !self.under.active() && super::lavafx::gpu::wanted() {
			self.hot_patches(cam.pos)
		} else { Default::default() };
		let cover = self.lavafx.cover.frame(&self.device, &self.queue, self.level, self.scene.as_ref().map(|s| &s.solid), &patches, cam.pos);
		let mut haze_lava = if haze_on { self.haze_lava() } else { Vec::new() };
		if haze_on && !toxic { haze_lava.extend_from_slice(&patches); }
		let haze_in = super::heathaze::Sources { reactive: self.upscale.marks_wanted(), fire_level: haze_fire, cores: &fire_cores, lava: &haze_lava, t: super::heathaze::clock(self.firefx.shown()), level: self.level, cover: &cover };
		let haze_lin = self.post.water_inputs().map(|i| (i.1, i.3));
		// Prefer the actual depth-tested material over guessing from orange pixels.
		// The position target is already available here, including when GI is off.
		let slot = super::waterfx::liquid_flow(if toxic { crate::looks::Liquid::Sludge } else { crate::looks::Liquid::Lava });
		let material = if water && !patches.is_empty() && wrec.iter().any(|d| d.flow == slot) {
			waterfx.gi_mask().map(|m| (m.0, slot))
		} else { None };
		let craters = if patches.is_empty() { Vec::new() } else { self.groundfx.borrow().shown_craters() };
		let lava_in = super::lavafx::gpu::Input {
            traced_surface: waterfx.has_liquid_rays(),
			vapour: (crate::looks::get().sludge_air)(self.level),
			material,
			boxes: &patches, style: if toxic { super::lavafx::fumes::STYLE } else {
				(crate::looks::get().lava_style)(self.level).unwrap_or(crate::looks::LavaStyle::DEFAULT)
			},
			t: super::heathaze::clock(self.firefx.shown()),
			rocks: super::lavafx::RockIn { quality: gfx.particles_q, near: crate::viewer::projection::RETAIL_NEAR, far: wfar },
			depth: &self.depth, trusted: if toxic { patches.len() } else { 0 }, toxic, craters: &craters, cover: &cover,
		};
		let lavafx = &mut self.lavafx;
		// [PC] The feet the game fades into the sky (feetmist.rs); not under water.
		let mist = scene.mist.as_ref();
		let (feetmist, mist_sun, mist_t) = (&mut self.feetmist, crate::viewer::post::sky_sun(self.level), super::heathaze::clock(self.firefx.shown()));
		let mut spray = (!scene.warp_shown && self.waterspray.live()).then_some(&mut self.waterspray);
		// [PC] Our own rain (rainfx.rs): in the open air, not from under the water.
		let rain = (!scene.warp_shown && !self.under.active() && self.rainfx.falls(self.level, mist_t, cam.pos)).then_some((&mut self.rainfx, &scene.solid));
		let upscale = &mut self.upscale;
		upscale.liquid_depth(if water { waterfx.gi_mask().map(|m| m.0) } else { None });
		let mark = water && gi_level > 0 && self.post.water_bound(); // [PC] tb17: post.rs `gi_skip` reads the scene as the water pass left it (only while GI runs)
		// [PC] volsmoke.rs runs before the fog, which covers it.
		let (volfog, volsmoke, under, heathaze, device, queue, depth) = (&mut self.volfog, &mut self.volsmoke, &mut self.under, &mut self.firefx.haze, &self.device, &self.queue, &self.depth);
		if crate::viewer::studio::tap28::replay() && let Some(view) = self.post.scene() {
				crate::viewer::studio::tap28::surface(&self.device, enc, "forward_scene", view);
				crate::viewer::studio::tap28::forward_depth(&self.device, enc, depth);
			}
			// The fast stage has its own secondary rays and receives the chain in prepare.
			#[cfg(feature = "scene-winner")]
			let forward_lash = !self.metalenv.studio.winner.as_ref().is_some_and(|s| s.active());
			#[cfg(not(feature = "scene-winner"))]
			let forward_lash = true;
			let lash = self.wfx.lash_receivers(forward_lash && part_on && !scene.warp_shown);
			self.post.encode(&self.queue, &mut enc, cam, aspect, gfx.ao_q, gfx.sun_q, gfx.particles_q, part_on, &fx_lights, lash, rays, gi_level, wfar, if !scene.warp_shown && self.metalenv.studio.level==Some(self.level) {self.metalenv.studio.grade} else {0}, self.fog_film, water && waterfx.uses_post_ao(), |enc, scene, bloom| self.retail_glow.shine_halo(&self.device, enc, scene, bloom), |enc, scene, ao| {
			if water {
				waterfx.shade(enc, scene, ao, fall_tex);
			}
			if let Some(p) = &panes { super::pass_panes::paint(p, enc, scene, scene_ms, depth); }
			if mark {
				waterfx.mark_water(enc, scene);
			}
			let lava_drawn = !patches.is_empty() && haze_lin.is_some_and(|lin| {
				if !toxic { upscale.mark_before(device, enc, scene); }
				let drawn = lavafx.run_surface(device, queue, enc, scene, lin, cam, aspect, &lava_in);
				if drawn && !toxic {
					upscale.mark_after(device, enc, scene, crate::viewer::upscale::fx_marks::Kind::Surface);
				}
				drawn
			});
			if let Some(si) = &smoke_in {
				volsmoke.run(device, queue, enc, si, smoke_fx, &fire_cores); // [PC] the fires of the surface light list (flitlist.rs `smoke`)
			}
			if let Some(field) = mist {
				let v = super::heathaze::View::of(cam, aspect, 0, 0);
				feetmist.run(device, queue, enc, scene, depth, &v, wfar, mist_t, field);
			}
			if let Some(fog) = &fog { volfog.run(device, queue, enc, fog, depth); }
			// Under the water its look goes over the picture first, then the bubbles alone.
			let below = under.active();
			if let Some(spray) = spray.as_mut().filter(|_| !below) {
				upscale.mark_before(device, enc, scene);
				spray.run(device, queue, enc, scene, depth, &super::heathaze::View::of(cam, aspect, 0, 0), wfar, mist_sun, spray_now, false);
				upscale.mark_after(device, enc, scene, crate::viewer::upscale::fx_marks::Kind::Parts);
			}
			if let Some((rain, solid)) = rain {
				upscale.mark_before(device, enc, scene);
				rain.run(device, queue, enc, scene, depth, &super::heathaze::View::of(cam, aspect, 0, 0), wfar, mist_t, gfx.particles_q, solid);
				upscale.mark_after(device, enc, scene, crate::viewer::upscale::fx_marks::Kind::Parts);
			}
			if let Some(uf) = &under_in {
				under.run(device, queue, enc, scene, depth, uf, waterfx.sky());
				// The underwater look counts as the water pass's (as before tb17; the smoke and the bounce light are off while it shows).
				if mark && under.active() {
					waterfx.mark_water(enc, scene);
				}
			}
			if let Some(spray) = spray.as_mut().filter(|_| below && super::waterspray::bubbles::on()) {
				spray.run(device, queue, enc, scene, depth, &super::heathaze::View::of(cam, aspect, 0, 0), wfar, mist_sun, spray_now, true);
			}
			if lava_drawn {
				upscale.mark_before(device, enc, scene);
				lavafx.run_parts(enc, scene);
				upscale.mark_after(device, enc, scene, crate::viewer::upscale::fx_marks::Kind::Parts);
			}
			if let Some(lin) = haze_lin {
				heathaze.run(device, queue, enc, scene, lin, cam, aspect, &haze_in);
			}
		});
		self.upscale.set_heat(self.firefx.haze.take_mask()); // [PC] FSR 3: the hazed pixels go into the reactive mask (review S5)
		// [PC] Metal On: next frame's reflection source (metalenv.rs).
		self.metal_capture_ssr(enc, u);
		cuts.cut(&self.device, &mut enc, "f_pe");
		// [PC] Brightness / Contrast (grade_pass.rs): folded into the composite unless the upscaler slot's copy grades (it runs after).
		let grade = self.grade_k().filter(|_| self.upscale.hud_targets().is_none());
		// Only the final composite is disposable. Keep scene history, all effects,
		// overlay depth, MSAA alpha and the HUD pass alive across menu transitions.
		let covered = !rs && !self.upscale.slot_on() && !self.rscale.scaled() && !self.abox_on()
			&& !scene.warp_shown && !crate::viewer::reveal::covering()
			&& db.hud_buffers.is_some() && self.opaque_hud_cover(db.sw, db.sh)
			&& crate::devtune::f32("post_opaque_skip", 1.) > 0.5;
        let glow = self.retail_glow_on(true) && !scene.warp_shown;
        let slot=if !glow && !rs && !crate::splitview::active() && !self.screen.fg_wants()
            && !scene.warp_shown && !self.abox_on() && !self.rscale.scaled() {
            self.upscale.post_input(&self.msaa)
        } else {None};
        let resolved=if covered {
			static LOG: std::sync::Once = std::sync::Once::new();
			LOG.call_once(|| eprintln!("post: opaque retail HUD covers native composite"));
			drop(enc.begin_render_pass(&wgpu::RenderPassDescriptor {
				label: Some("post covered"),
				color_attachments: &[Some(wgpu::RenderPassColorAttachment {
					view: &self.msaa, resolve_target: None, depth_slice: None,
					ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
				})],
				depth_stencil_attachment: None, timestamp_writes: crate::viewer::passtime::rw("post covered"),
				occlusion_query_set: None, multiview_mask: None,
			}));
            false
		} else {
			// Only choose the final pipeline. Earlier water draws and liquid
            // ray bindings keep the full wet-room and shoreline decision.
            let plain = shore && grade.is_none() && !scene.warp_shown
                && self.post.shore_absent(self.metalenv.studio.grade, cam.pos);
            self.post.composite(&self.device, &self.queue, &mut enc, &self.msaa, gi_level, grade, (shore && !plain).then_some(&self.waterfx), slot)
		};
		cuts.cut(&self.device, &mut enc, "f_post");
		// [b18 E2] The retail glow under post (a pack that asks for it, `retail_glow_on`), as the Classic path does (passes.rs).
		// [b19 B, review 18 A m3] Into the scene picture before the upscaler, the frame generation inputs and ReShade read it.
		// [b20 F2, review 19 A m3] With the upscaler slot (and no ReShade) the chain is still made here but added after the slot's copy.
		let late = glow && self.glow_late(rs);
		if glow {
			self.retail_glow_scene(enc, u, !late);
		}
        // A Vulkan evaluator only records raw offscreen commands. The
        // external-hook path always waits for the image first.
        if let Some(slot)=window {
            let early=self.upscale.pre_window_upscale();
            if early { self.upscale_encode(enc,cuts,late,resolved); }
            self.attach_window(enc,cuts,slot,view)?;
            if !early { self.upscale_encode(enc,cuts,late,resolved); }
        } else {
            self.upscale_encode(enc,cuts,late,resolved);
        }
		let pass = self.hud_pass(enc, cuts, view, rs);
		Some(pass)
	}

	/// [b19 B, review 18 A m3] The retail glow of a pack that feeds it (retail_glow.rs; only R&C3 does: `set_retail_glow` /
	/// `set_glow_*` have no other caller, so `retail_glow_on` is false for R&C1 / R&C2): the tie layers and the chain from the scene's
	/// own colour / depth targets, composited into them in a pass of its own. It runs before `upscale_encode` (the upscaler and the
	/// frame generation inputs) and before the HUD pass (ReShade copies the scene first), so all of them see the glow as part of the
	/// scene, not as UI. No pass may be open.
	/// [b20 F2, review 19 A m3] `into_scene` false: only the tie layers and the chain; the chain is added by `retail_glow_window`
	/// after the upscaler slot's copy (`glow_late`).
	pub(super) fn retail_glow_scene(&mut self, enc: &mut wgpu::CommandEncoder, u: &Uniforms, into_scene: bool) {
		self.retail_glow.encode(&self.device, &self.queue, enc, &self.depth, (&self.msaa, &self.depth), u);
		if !into_scene {
			return;
		}
		let keep = wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store };
		let stencil = self.depth.texture().format().has_stencil_aspect().then_some(keep_u32());
		let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
			label: Some("retail glow composite"),
			color_attachments: &[Some(crate::viewer::scene_msaa::att(&self.msaa, None, keep))],
			depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: &self.depth, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store }), stencil_ops: stencil }),
			timestamp_writes: None,
			occlusion_query_set: None,
			multiview_mask: None,
		});
		self.retail_glow.composite(&mut pass);
	}

	/// [b20 F2, review 19 A m3] The retail glow goes over the upscaler's window-size picture (between the slot's copy and the frame
	/// generation inputs, `upscale_encode`) instead of into the scene before it: the upscaler slot runs and ReShade does not (ReShade
	/// copies the render-size scene, so with it the glow stays in the scene as in build 19). Vendor guidance puts bloom after the
	/// upscaler; the slot copy's grade then no longer takes it, so the glow is ungraded on every path (Classic / post, with or
	/// without the upscaler). Only reached with `retail_glow_on` (R&C3).
	pub(super) fn glow_late(&self, rs: bool) -> bool {
		!rs && self.upscale.active() && self.upscale.hud_targets().is_some()
	}

	/// [PC] Heat haze: the boxes of this frame's lava oceans, from the ocean draws themselves (as pass_oceans draws them), so the haze
	/// needs no Water Enhanced (review S4). The level ocean only when it is drawn and no fog sheet; nothing in the warp.
	fn haze_lava(&self) -> Vec<[f32; 6]> {
		if self.scene.as_ref().is_none_or(|s| s.warp_shown) {
			return Vec::new();
		}
		let lava = |pos: &mut dyn Iterator<Item = [f32; 3]>| super::waterfx::lava_ocean_box(self.level, pos);
		let level_ocean = (self.ocean_tex.is_some() && !super::waterfx::fog_sheet_ocean(self.level)).then(|| lava(&mut self.ocean_draws.iter().filter(|s| s.pos.len() >= 3).flat_map(|s| s.pos.iter().copied()))).flatten();
		let ram = self.ocean_ram.iter().flat_map(|b| [(!b.idx.is_empty()).then_some(&b.verts), (!b.pidx.is_empty()).then_some(&b.pverts)]).flatten();
		// [b47 X2] + the pack's lava boxes (viewer/haze_lava.rs: R&C2's lava sheet; none for R&C1).
		level_ocean.into_iter().chain(ram.filter_map(|v| lava(&mut v.iter().map(|x| x.pos)))).chain(crate::viewer::haze_lava::boxes()).collect()
	}
}
