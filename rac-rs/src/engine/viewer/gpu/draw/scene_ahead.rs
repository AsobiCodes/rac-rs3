//! Record only the offscreen part of a live frame during an outstanding
//! surface request. Never get another image or extend the queue. The original
//! encoder is returned intact unless the separate early submit is selected.
use super::*;

impl Gpu {
    pub(super) fn overlap_scene(&self, dc: &DrawFrame) -> bool {
        #[cfg(feature="scene-winner")]
        return dc.u.eye[3] < -0.5 && self.screen.image_requested() && !self.screen.fg_wants()
            && !crate::splitview::classic() && !self.ship_fight && dc.post_on
            && self.metalenv.studio.winner.as_ref().is_some_and(|s| s.active())
            && crate::devtune::f32("scene_ahead", 0.) > 0.5;
        #[cfg(not(feature="scene-winner"))]
        { let _ = dc; false }
    }

    /// Optional queue boundary. Up to here the encoder contains only the
    /// scene, its immutable inputs and its own depth, never an acquired image.
    /// No later command can enter the queue before the scene is submitted.
    pub(super) fn send_scene_head(&self, enc: wgpu::CommandEncoder) -> wgpu::CommandEncoder {
        let worker = crate::devtune::f32("scene_worker",0.) > 0.5;
        if (!worker && crate::devtune::f32("scene_submit",0.) < 0.5)
            || std::env::var_os("RAC_GPU_PASSES").is_some()
            || std::env::var_os("RAC_E28_TAP").is_some()
            || crate::devtune::f32("body_ready",0.) > 0.5
        { return enc; }
        let _span = super::profile::span("scene_submit");
        if worker && self.queue.defers_writes() {
            self.presenter.flush();
            self.queue.offscreen(enc);
        } else {
            let done = enc.finish();
            self.queue.sync().submit(Some(done));
        }
        self.device.create_command_encoder(&Default::default())
    }

    pub(super) fn record_scene_head(&mut self, cam: &Camera, dc: &DrawFrame, staged_as: Option<(u64,u64)>)
        -> Option<(wgpu::CommandEncoder, Option<Vec<crate::viewer::flitlist::Light>>)>
    {
        let gfx = dc.gfx;
		let scene = self.scene.as_ref()?;
		let sp_tgt = super::profile::span("e_tgt");
		let mut enc = self.device.create_command_encoder(&Default::default());
        self.veg.plant_step(&mut enc);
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
            {let _s=super::profile::span("w_boxes"); stage.surface_anchor(self.studio_anchor,cam.pos,self.metalenv.studio.trace.as_ref());}
            stage.shown=display_size.0;
            stage.record(&self.device,queue,&mut enc,cam,self.studio_anchor[3],dc.wfar,self.msaa.texture().format(),&self.depth,allow,self.upscale.outputs().map_or([0.;2],|o|o.2),scene,volumes,&self.props_gpu,dc.u.view_proj);
            if allow && !dskip("world") && !dskip("veg") && !crate::splitview::active()
                && crate::devtune::f32("plant_depth",0.)>0.5
                && let Some((depth,planes,size))=stage.plant_depth() {
                self.veg.plant_occlude(&self.device,&mut enc,depth,planes,size);
            }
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
        drop(sp_tgt);
        Some((enc, fire_rows))
    }
}
