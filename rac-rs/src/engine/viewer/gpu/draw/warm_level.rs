//! PAL upload handover. Never acquire a surface or advance the game for warm-up.
use super::*;

impl Gpu {
	pub fn prepare_native_level(&mut self, camera: Option<&Camera>) {
		let started = std::time::Instant::now();
		// The scene can be installed before modern_ok switches on. Do
        // this once when the level declares panes, before releasing upload.
        #[cfg(feature="scene-winner")]
        {
            let studio=&mut self.metalenv.studio;
            if let Some(cache)=studio.winner.as_mut().and_then(|w|w.optics.as_mut()) {
                cache.warm(&self.device,&self.props_gpu,studio.family as usize & 3);
            }
        }
        // Base pipelines are already queued by App::attach.
		let gfx = crate::gfx::graphics();
		let post = crate::splitview::fx(gfx.enhanced() && self.modern_ok &&
			!crate::viewer::pipe_guard::off(crate::viewer::pipe_guard::Effect::Post));
		let warm_cards = post && gfx.particles && !crate::viewer::wfx::feed::wanted()
			&& !(crate::pack::get().wfx_rows)(self.level).is_empty()
			&& std::env::var("RAC_WFX").map_or(true, |v| v.trim() != "0");
		if warm_cards { crate::viewer::wfx::atlas::prewarm(); }
		self.swap_available(true);
		let (w, h) = (self.config.width, self.config.height);
		if post && w > 0 && h > 0 {
			self.post.prepare(&self.device, w, h, &self.depth, gfx.gi_q);
			let _ = self.post.comp_grade(&self.device, self.msaa.texture().format());
			self.volsmoke.warm(&self.device, &self.queue);
			self.firefx.haze.warm(&self.device, self.config.format);
			self.volclouds.warm(&self.device, gfx.clouds_q, self.level);
			if gfx.particles {
				let fallback = Camera { pos: [0.;3], yaw: 0., pitch: 0., tan_half: 0.6, up: [0.,0.,1.] };
				self.warm_particles(camera.unwrap_or(&fallback), warm_cards);
			}
		}
		// Do not synchronously build optional shadow variants on the upload ticket.
		self.swap_available(true);
		#[cfg(feature="scene-winner")]
		if crate::vram_stores::before_play()
			&& let (Some(stage), Some(scene)) = (&mut self.metalenv.studio.winner, &self.scene) {
			stage.warm_layers(scene, self.queue.sync());
		}
		if crate::devtune::f32("art_ahead", 0.) > 0.5 {
			self.ui_gpu.warm_art(&self.device, &self.queue);
		}
		// Finish the loader's copies before empty upload blocks start being kept.
		if crate::vram_stores::before_play() && crate::devtune::f32("vram_drain", 0.) > 0.5 {
			let submitted = self.queue.sync().submit(std::iter::empty());
			let _ = crate::viewer::gpu_lost::poll(&self.device, wgpu::PollType::Wait {
				submission_index: Some(submitted), timeout: None,
			});
		}
		eprintln!("native warm: level {} post {post} cards {warm_cards} {:.1} ms", self.level, started.elapsed().as_secs_f64()*1000.);
	}

	fn warm_particles(&mut self, cam: &Camera, cards: bool) {
		let (Some(resolve), Some(glow)) = (self.post.scene(), self.post.glow()) else { return };
		let generation = self.post.water_inputs().map_or(0, |w| w.3);
		let size = (self.config.width, self.config.height);
		let far = self.world_far();
		let eye = Camera { pos: [0.;3], ..*cam };
		let vp = self.uniforms(cam, &eye, size.0 as f32 / size.1 as f32, (RETAIL_NEAR, far)).view_proj;
		if cards {
			// Only before the first feed subscription. Never consume a live field to warm a pipeline.
			drop(crate::viewer::wfx::atlas::chain());
			self.wfx.begin(self.level, &[], None, cam.pos);
			self.wfx.settle(&mut Default::default(), true);
		}
		let mut enc = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("load particles") });
		{
			let mut pass = self.partfx.begin(&self.device, &self.queue, &mut enc, &self.msaa, &self.depth,
				resolve, glow, generation, &super::partfx::FxLights::default(), far);
			pass.set_bind_group(0, &self.ubind, &[]);
			if cards {
				let env = super::firefx::FireEnv { device: &self.device, queue: &self.queue, pipeline: &self.pipeline,
					partfx: &self.partfx, format: self.config.format, depth_format: self.depth_format, view_proj: vp };
				self.wfx.draw_marks(&mut pass, &env, cam, size, (&self.ubuf, &self.metalenv.studio.plates), &self.ubind);
			}
		}
		crate::viewer::scene_msaa::flush(&mut enc);
		self.queue.sync().submit([enc.finish()]);
	}
}
