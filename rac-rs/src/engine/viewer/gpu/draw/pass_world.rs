//! Level-pass steps that record the world: sky shells and sprites, the opaque world (terrain, ties, shrubs, props, mobies,
//! shadow volumes, ABE texels), and the vendor shop models.

use super::pass_tail::{Blend, Mobies, Round};
use super::*;
use crate::viewer::gpu::moby_add::AddPart;

/// [probe] Lap names of the batch loop in `pass_world` (RAC_GPU_PASSES, passtime.rs `lap`), in loop order.
const LAPS: [&str; 9] = ["world", "tfrags", "ties", "marker", "props", "clipped", "debris", "warp", "tfrags lt"];

fn restore_draws()->bool {
    #[cfg(feature="scene-winner")]
    {crate::viewer::gpu::coverage::enabled()}
    #[cfg(not(feature="scene-winner"))]
    {false}
}
struct PropLists {
    winner: bool,
    remaining: Option<(Vec<Draw>, Vec<Draw>)>,
    regular: (Vec<Draw>, Vec<Draw>, Vec<Draw>),
    #[cfg(feature="scene-winner")]
    visible: Vec<bool>,
    #[cfg(feature="scene-winner")]
    compact: bool,
}

impl Gpu {
    fn prop_lists(&self, pass: &mut wgpu::RenderPass<'_>, scene: &Scene, dc: &DrawFrame,
        warp: bool, shown: bool, volumes: bool, joined: bool) -> PropLists {
        let fallback = || scene.props_level_draws(shown, volumes, |_slot| {
            #[cfg(feature="scene-winner")]
            if !warp && !dskip("world") && self.metalenv.studio.winner.as_ref()
                .is_some_and(|s|s.blended(_slot)||s.faded(_slot)) { return true; }
            false
        });
        // Wait for a successful merge before omitting any work. A failed
        // merge, irregular slot records, volume redraw or diagnostic still
        // receives the full lists. The ordered path below has its own lists
        // whenever blending is enabled and these prerequisites hold.
        #[cfg(feature="scene-winner")]
        let defer = shown && !volumes && scene.props_sj.is_some()
            && scene.props_inst.len()==scene.slot_runs.len()
            && crate::devtune::f32("prop_lists",0.)>0.5
            && super::super::props_live::enabled() && !super::super::props_live::stats_enabled()
            && crate::devtune::f32("studio_roles",0.)<=0.5;
        #[cfg(not(feature="scene-winner"))]
        let defer = false;
        let prior = (!defer).then(&fallback);
        #[cfg(feature="scene-winner")]
        let winner = !warp && !dskip("world") &&
            self.metalenv.studio.winner.as_ref().is_some_and(|s| {
                if !s.active() { return false; }
                crate::viewer::passtime::lap(pass,"sky");
                s.merge(pass,&self.ubind,joined)
            });
        #[cfg(not(feature="scene-winner"))]
        let winner = false;
        #[cfg(feature="scene-winner")]
        let visible = if winner && shown {
            super::super::props_live::frustum::visible(scene,&dc.u.view_proj,&self.props_gpu.lean)
        } else { Vec::new() };
        #[cfg(feature="scene-winner")]
        let remaining = self.metalenv.studio.winner.as_ref()
            .filter(|s|winner && s.has_cast() && shown)
            .map(|s|scene.winner_draws(s,volumes,&visible));
        #[cfg(not(feature="scene-winner"))]
        let remaining:Option<(Vec<Draw>,Vec<Draw>)> = None;
        let compact = defer && remaining.is_some();
        let regular = prior.unwrap_or_else(|| if compact { Default::default() } else { fallback() });
        PropLists {
            winner, remaining, regular,
            #[cfg(feature="scene-winner")]
            visible,
            #[cfg(feature="scene-winner")]
            compact,
        }
    }

	pub(in crate::viewer) fn pass_sky(&self, pass: &mut wgpu::RenderPass<'_>, scene: &Scene, warp: bool, skip: u64, star: bool) {
		self.pass_level_sky(pass, scene, warp, skip, star, false);
	}

	pub(super) fn pass_level_sky(&self, mut pass: &mut wgpu::RenderPass<'_>, scene: &Scene, warp: bool, skip: u64, star: bool, joined: bool) {
			crate::viewer::passtime::lap(pass, "start"); // [probe] RAC_GPU_PASSES laps of the level pass (passtime.rs)
			// The sky first, as retail: the sky pass FUN_0023fbb8 is the first draw of the frame render (our notes;
			// GSPIX play/eudora1_0039 (384,37): sky texel, then the tfrag texel blended over it). It writes no Z, so every world draw
			// covers it, and blended world texels (tfrag texels below alpha 0x60 write no Z) mix with the sky, not the clear colour
			// (Eudora cliff undersides, our notes run 21). ARI-4 (FUN_00289d78): shells 0 and 1, the sky sprites (additive),
			// then shells 2 and 3.
			if let Some(sky) = scene.sky.as_ref().filter(|_| !warp && !dskip("sky")) {
				self.volclouds.sky.backdrop(pass, joined); // [PC] Volumetric clouds: the new sky's backdrop first (volclouds/skymodel.rs)
				#[cfg(feature="scene-winner")]
                {
                let cloud=(0..sky.draws.len()).filter(|i|skip>>(*i).min(63)&1!=0).count();
                super::submission::claim("cloud",cloud);
                super::submission::claim("sky",sky.draws.len()-cloud);
            }
            let split = scene.sky_shells.as_ref().map_or(sky.draws.len(), |s| s.split.min(sky.draws.len()));
				let shells = |pass: &mut wgpu::RenderPass, draws: &[Draw], at: usize| { // [PC] `skip`: shell draws the volumetric clouds replace (volclouds.rs)
					pass.set_pipeline(&self.sky_pipeline);
					pass.set_vertex_buffer(0, sky.vbuf.slice(..));
					pass.set_index_buffer(sky.ibuf.slice(..), wgpu::IndexFormat::Uint32);
					for d in draws.iter().enumerate().filter(|(i, _)| (skip >> (at + i).min(63)) & 1 == 0).map(|(_, d)| d) {
						if self.star_draw(pass, scene, d) { continue; } // [PC] Starfield (starfield.rs): the star texture's shell draw, Enhanced
						pass.set_bind_group(1, &scene.bind_groups[d.texture], &[]);
						let animated = star && self.volclouds.sky.star.begin(pass, d.texture); // [PC] Gemlik's animated star (viewer/star.rs)
						pass.draw_indexed(d.start..d.start + d.count, 0, d.inst..d.inst + 1);
						if animated { pass.set_pipeline(&self.sky_pipeline); }
					}
				};
				shells(&mut pass, &sky.draws[..split], 0);
				if let Some(sp) = scene.sky_sprites.as_ref().filter(|sp| sp.counts.iter().any(|&c| c > 0)) {
					pass.set_pipeline(&self.sky_add_pipeline);
					pass.set_vertex_buffer(0, sp.vbuf.slice(..));
					pass.set_index_buffer(sp.ibuf.slice(..), wgpu::IndexFormat::Uint32);
					let mut first = 0;
					for (k, &n) in sp.counts.iter().enumerate() {
						if n > 0 {
							pass.set_bind_group(1, &scene.bind_groups[sp.bind[k]], &[]);
							#[cfg(feature="scene-winner")]
                super::submission::claim("sky_sprite",1);
                    pass.draw_indexed(first * 6..(first + n) * 6, 0, 0..1);
						}
						first += n;
					}
				}
				shells(&mut pass, &sky.draws[split..], split);
			}
	}

	/// [PC] build 118 C1 (worldz.rs): the exact depth pre-pass of the world, tfrag and tie batches before the world batch, where
	/// wanted (bindless multi-draw path, no warp, none of the three batches skipped). True = the tie batch owes the stencil restore.
	fn world_prepass(pass: &mut wgpu::RenderPass<'_>, scene: &Scene, warp: bool, array: Option<(&super::bindless::Bindless, &wgpu::BindGroup)>, ties: Option<&super::bindless::Runs>, size: wgpu::Extent3d, world_written: bool) -> bool {
		if warp || dskip("world") || dskip("tfrags") || dskip("ties") {
			return false;
		}
		match (array, ties) {
			(Some((bl, tex_array)), Some(ties)) => crate::viewer::worldz::early(pass, bl, scene, ties, tex_array, size, world_written),
			_ => false,
		}
	}

	/// One tie pass `tp` of the level pass (`tie_pipelines`); `owed`: the world pre-pass drew the tie pre-pass (only its restore is left).
	fn tie_batch(&self, pass: &mut wgpu::RenderPass<'_>, scene: &Scene, batch: &crate::viewer::Batch, tp: usize, array: Option<(&super::bindless::Bindless, &wgpu::BindGroup)>, multi: Option<&super::bindless::Runs>, owed: bool, residual:bool) {
		pass.set_vertex_buffer(0, batch.vbuf.slice(..));
		pass.set_index_buffer(batch.ibuf.slice(..), wgpu::IndexFormat::Uint32);
		// [PC] perf round 3 (bindless.rs): the tie draws through the texture array (first instance = slot | word << 16).
		if let Some((bl, tex_array)) = array {
			pass.set_bind_group(1, tex_array, &[]);
			if let Some(ties) = multi.filter(|_|!residual) {
				crate::viewer::tiez::draw_ties(pass, bl, ties, tp, self.msaa.texture().size(), owed); // [PC] + the exact depth pre-pass of the Z-writing tie batch, where it pays
				return;
			}
			for d in &batch.draws {
                #[cfg(feature="scene-winner")]
                if residual && self.metalenv.studio.winner.as_ref().is_some_and(|s|s.coverage.tie(d).1.is_empty()){continue;}
                pass.set_pipeline(&bl.tie[tp][d.cull as usize]);
				let inst = super::bindless::first_instance(d);
				pass.draw_indexed(d.start..d.start + d.count, 0, inst..inst + 1);
			}
			return;
		}
		for d in &batch.draws {
            #[cfg(feature="scene-winner")]
            if residual && self.metalenv.studio.winner.as_ref().is_some_and(|s|s.coverage.tie(d).1.is_empty()){continue;}
            pass.set_pipeline(&self.tie_pipelines[tp][d.cull as usize]);
			pass.set_bind_group(1, &scene.bind_groups[d.texture], &[]);
			pass.draw_indexed(d.start..d.start + d.count, 0, d.inst..d.inst + 1);
		}
	}

    fn opaque_batches(&self,pass:&mut wgpu::RenderPass<'_>,dc:&DrawFrame,db:&DrawBufs,m:&Mobies<'_>,
        flags:(bool,bool,bool,bool),opaque:&[Draw],props_live:&[Draw],clip_first:&[Draw],after_volume:&[Draw]){
        let _span = crate::viewer::metalpipe::review_span("r8_opaque");
        let (warp,winner,has_volumes,marker_late)=flags;
        let (scene,skinned,moby_inst,marker,props,clipped,debris,warp_batch)=(m.scene,m.skinned,m.inst,m.marker,m.props,m.clipped,m.debris,m.warp);
        let post_on=dc.post_on;
            let restore=winner && restore_draws();
        let multi=&db.multi;
        let array=self.bindless.as_ref().zip(scene.tex_array.as_ref());
			// Retail frame order: the tfrag pass, then the tie pass (FUN_0021af28: tfrag_frame, then TieProc), so a blended tie texel
			// mixes with the terrain behind it. The texels that write no Z (tfrag below alpha 0x60, tie below 0x40) come last.
			// `tie`: Some(pass) for the two tie passes (`tie_pipelines`).
			// [PC] build 118 C1 (worldz.rs): the exact depth pre-pass of the world, tfrag and tie batches, drawn at `bi` 0 where wanted;
			// then the tie batch owes the stencil restore.
			let mut world_written = false;
			let mut first_lap = "sky";
            if winner {
                pass.set_bind_group(0,&self.ubind,&[]);
                crate::viewer::passtime::lap(pass,"static merge");
                if !dskip("props") && (!has_volumes || crate::devtune::f32("winner_main_z",1.)>0.5) {
                    self.actor_depth(pass,scene,opaque,moby_inst);
                }
                #[cfg(feature="scene-winner")]
                if let (Some(stage),Some(layers),Some(pipe)) =
                    (&self.metalenv.studio.winner,&scene.p5,&self.p5_pipeline) {
                    if restore || crate::viewer::gpu::coverage::logging() {
                        crate::viewer::passtime::lap(pass,"actor depth");
                        let mut log=crate::viewer::gpu::coverage::Ledger::begin(self.level);
                        let pair=self.bindless.as_ref().and_then(crate::viewer::worldz::surface_depth);
                        let depth=pair.map(|p|p.0);
                        let colour=pair.and_then(|p|p.1).unwrap_or(pipe);
                        layers.residual(pass,colour,depth,pair.and_then(|p|p.2),self.card_pipes.as_ref(),dc.u.view_proj,dc.world_eye(),&stage.coverage,&mut log);
                        if let Some(l)=log {super::ledger::submit(l,scene,stage,m,clip_first,opaque,after_volume);}
                    }
                    if !restore {layers.draw_recess(pass,pipe,dc.u.view_proj,dc.world_eye(),stage.recess_draws());}
                }
                first_lap=if restore {"gf layers"} else {"actor depth"};
            }
            if !winner && !warp && !dskip("world") {
				if let (Some(layers), Some(pipeline)) = (&scene.p5, &self.p5_pipeline) {
					pass.set_bind_group(0, &self.ubind, &[]);
					crate::viewer::passtime::lap(pass, "sky");
					let depth = array.filter(|_| multi.is_some() && !dskip("tfrags") && !dskip("ties"))
						.and_then(|(bl, _)| crate::viewer::worldz::before_layers(pass, bl, scene));
					world_written = depth.is_some();
					if world_written && !has_volumes && dc.u.eye[3] < -0.5 && !dskip("props") {
						self.actor_depth(pass, scene, props_live, moby_inst);
					}
					layers.draw(pass, pipeline, depth, self.card_pipes.as_ref(), dc.u.view_proj, dc.world_eye());
					first_lap = "layers colour";
				}
			}
			let mut wz_owed = false;
			for (bi, (pipeline, batch, tie)) in [(&self.pipeline, Some(&scene.world).filter(|_| !warp), None), (&self.tfrag_pipeline, Some(&scene.tfrags).filter(|_| !warp), None), (&self.pipeline, Some(&scene.ties).filter(|_| !warp), Some(0)), (&self.pipeline, marker.filter(|_| !marker_late), None), (&self.pipeline, props, None), (&self.pipeline, clipped, None), (&self.pipeline, debris, None), (&self.pipeline, warp_batch, None), (&self.tfrag_pipeline_lt, Some(&scene.tfrags).filter(|_| !warp), None), (&self.pipeline, Some(&scene.ties).filter(|_| !warp), Some(1))].into_iter().enumerate() {
					crate::viewer::passtime::lap(pass, if bi == 0 { first_lap } else { LAPS[bi - 1] }); // [probe] RAC_GPU_PASSES laps (passtime.rs): the previous batch's time
					// Only the opaque resident pass is replaced. Keep the low-alpha terrain,
                    // tie tail, live actors, clipped geometry and all later ordered rounds.
                    if winner && !restore && bi<3 {continue;}
                    if bi == 0 && !winner { wz_owed = Self::world_prepass(pass, scene, warp, array, multi.as_ref().map(|(t, _, _)| t), self.msaa.texture().size(), world_written); }
				let Some(batch) = batch else { continue };
				if dskip(["world", "tfrags", "ties", "marker", "props", "clipped", "debris", "warp", "tfrags", "ties"][bi]) {
					continue;
				}
				if let Some(tp) = tie {
					self.tie_batch(pass, scene, batch, tp, array, multi.as_ref().map(|(t, _, _)| t), wz_owed && tp == 0,restore && tp==0);
					continue;
				}
				// [PC] perf round 3: the props batch is posed by `vs_props` (gpuskin.rs).
				let (pipeline, cull) = match skinned.filter(|_| std::ptr::eq(batch, &scene.props)) {
					Some((pg, sj)) => {
						pass.set_bind_group(2, &pg.bind, &[]);
						pass.set_vertex_buffer(1, sj.slice(..));
						(&pg.pipeline, &pg.pipeline_cull)
					}
					None => (pipeline, &self.pipeline_cull),
				};
				pass.set_vertex_buffer(0, batch.vbuf.slice(..));
				pass.set_index_buffer(batch.ibuf.slice(..), wgpu::IndexFormat::Uint32);
				let draws: &[Draw] = if std::ptr::eq(batch, &scene.props) { opaque } else if std::ptr::eq(batch, &scene.clip_batch) { clip_first } else { &batch.draws };
				#[cfg(feature="scene-winner")]
                let world_gap;
                #[cfg(feature="scene-winner")]
                let draws=if bi==0 && restore && let Some(s)=self.metalenv.studio.winner.as_ref(){
                    world_gap=s.coverage.world.iter().filter_map(|(d,_,why)|(!why.is_empty()).then_some(*d)).collect::<Vec<_>>();
                    &world_gap[..]
                }else{draws};
                // The moby batches (marker, props, clipped props, debris) carry the material's TEX1 K word as the first instance
				// (`moby_word`); the world and tfrag batches keep theirs (the tfrag pass reads its own word from it).
				let moby_pass = matches!(bi, 3 | 4 | 5 | 6);
				let specialize = matches!(bi, 0 | 4) && !draws.is_empty() && dc.u.eye[3] < -0.5 && self.p5_pipeline.is_some()
					&& (crate::devtune::f32("studio_family",0.)>0.5 || crate::devtune::f32("studio_room",0.)>0.5);
				let (family,room)=((dc.u.metal[13][3] as usize)&3,self.metalenv.studio.room_tag);
				let p = if specialize && draws.iter().any(|d| d.cull == 0) { pipeline.specialized(family,room) } else { None };
				let q = if specialize && draws.iter().any(|d| d.cull != 0) { cull.specialized(family,room) } else { None };
                if winner && bi==4 && dc.u.eye[3]< -0.5 && !draws.is_empty()
                    && std::ptr::eq(batch,&scene.props)
                    && let Some(front)=skinned.and_then(|(pg,_)|pg.front.as_ref()) {
                    front.draw(pass,scene,draws,moby_inst);
                    continue;
                }
                let groups=if bi==4 && std::ptr::eq(batch,&scene.props) {
                    self.metalenv.studio.trace.as_ref().filter(|t|t.profile_roles())
                        .and_then(|t|super::roles::split(scene,draws,&t.roles))
                } else {None};
                let clipped_opaque;
                let draws=if winner && bi==5 {
                    clipped_opaque=draws.iter().copied().filter(|d|scene.tie_alpha.bound(d.texture).1>60).collect::<Vec<_>>();
                    clipped_opaque.as_slice()
                }else{draws};
                let issue=|pass:&mut wgpu::RenderPass<'_>,list:&[Draw]| {
                    crate::viewer::material::direct(pass,p.as_ref().unwrap_or(pipeline),q.as_ref().unwrap_or(cull),
                        &scene.bind_groups,list.iter(),|d|if moby_pass{moby_inst(d)}else{d.inst},
                        |c|c as usize-1,post_on && !warp && !list.is_empty(),false);
                };
                if let Some(groups)=groups {
                    for (role,list) in groups {
                        if super::sample_probe::active(){
                            for d in &list {super::sample_probe::draw(self,pass,scene,["other","player","held"][role as usize],d,moby_inst(d),skinned.is_none(),2,&scene.bind_groups[d.texture]);}
                        }
                        if crate::viewer::framecsv::FIELD.load(std::sync::atomic::Ordering::Relaxed)==400 && crate::devtune::f32("studio_sweep",0.)>=3. {
                            eprintln!("level role {} draws {} triangles {}",role,list.len(),list.iter().map(|d|d.count as u64/3).sum::<u64>());
                        }
                        if role==0 && crate::viewer::passtime::draw_cost::enabled(){
                            for d in &list {
                                let mark=crate::viewer::passtime::draw_cost::begin(pass,Some(scene),"opaque",0,d);
                                issue(pass,std::slice::from_ref(d));
                                crate::viewer::passtime::draw_cost::end(pass,mark);
                            }
                        }else{issue(pass,&list);}
                        crate::viewer::passtime::lap(pass,super::roles::label(role));
                    }
                } else {issue(pass,draws);}
			}
			self.pass_layer_replace(pass, warp); // [PC] R&C2's replace-blend world layers (the level-14 lava; layer_fx.rs): after the world, before the blended mobys and the shadow volumes
    }
    fn draw_late_marker(&self,pass:&mut wgpu::RenderPass<'_>,scene:&Scene,marker_late:Option<&Batch>,moby_inst:&dyn Fn(&Draw)->u32){
			// M3a shadows: the hero on retail's deferred path, drawn opaque after the darken.
			if let Some(batch) = marker_late.filter(|_| !dskip("hlate")) {
				pass.set_pipeline(&self.pipeline);
				pass.set_vertex_buffer(0, batch.vbuf.slice(..));
				pass.set_index_buffer(batch.ibuf.slice(..), wgpu::IndexFormat::Uint32);
				for d in &batch.draws {
					pass.set_pipeline(if d.cull != 0 { &self.pipeline_cull[d.cull as usize - 1] } else { &self.pipeline });
					pass.set_bind_group(1, &scene.bind_groups[d.texture], &[]);
					let inst = moby_inst(d);
					pass.draw_indexed(d.start..d.start + d.count, 0, inst..inst + 1);
				}
			}
    }

	pub(super) fn pass_world(&self, mut pass: &mut wgpu::RenderPass<'_>, scene: &Scene, warp: bool, dc: &DrawFrame, db: &DrawBufs, water_on: bool, wrec: &mut Vec<super::waterfx::WaterDraw>, joined: bool, early: Option<&dyn Fn(&mut wgpu::RenderPass<'_>, &mut Vec<super::waterfx::WaterDraw>)>) {
		let role_laps=self.metalenv.studio.trace.as_ref().is_some_and(|t|t.profile_roles());
        let mut early = early; // [b71 C2] the oceans + effect quads, run before the first blended moby round (`Looks::quads_before_blend`)
		let (post_on, sun) = (dc.post_on, &dc.sun);
		let multi = &db.multi;
		// Moby draws: the material's TEX1 word (`moby_word`), so a moby texel takes the level the PS2 picks, only for the Classic
		// picture; Lighting Enhanced keeps the sharper plain sample.
		let moby_inst = move |d: &Draw| { let word = scene.slot_words.get(d.texture).copied().unwrap_or(0); d.inst | if post_on { (word & crate::viewer::metalfx::SURFACE_FLAGS) | if word & crate::viewer::gpu::scene_ctx::GS_LEVELS != 0 { word & !(crate::viewer::metalfx::SURFACE_FLAGS | crate::viewer::gpu::scene_ctx::GS_LEVELS) } else { 0 } } else { word & !crate::viewer::gpu::scene_ctx::GS_LEVELS } };
			let warp_batch = scene.warp_batch.as_ref().filter(|_| warp);
			let marker = (scene.marker_shown && !warp).then_some(&scene.marker);
			let props = (scene.props_shown && !warp).then_some(&scene.props);
			let debris = scene.debris.as_ref().filter(|_| scene.props_shown && !warp);
			let clipped = (scene.props_shown && !warp && !scene.clip_batch.draws.is_empty()).then_some(&scene.clip_batch);
			let skinned = scene.props_sj.as_ref().map(|sj| (&self.props_gpu, sj));
			let array = self.bindless.as_ref().zip(scene.tex_array.as_ref());
			// BRIDGE-64a: with volumes this frame the deferred-list slots leave the opaque props draws for the redraw after them.
			let volumes = self.volume_buf.as_ref().filter(|_| !super::super::pipe_guard::off(super::super::pipe_guard::Effect::ShadowVol) && sun.is_none() && self.volume_counts != (0, 0) && (props.is_some() && !scene.props_late.is_empty() || self.shadow.marker_late && marker.is_some()));
			let marker_late = marker.filter(|_| volumes.is_some() && self.shadow.marker_late);
            let PropLists { winner, remaining, regular:(props_live,props_main,props_late),
                #[cfg(feature="scene-winner")] visible,
                #[cfg(feature="scene-winner")] compact,
            } = self.prop_lists(pass, scene, dc, warp, props.is_some(), volumes.is_some(), joined);
			// BRIDGE-45 (NOV-35b): the props' metal faces (chrome / glass, clamp sampler) after the LOD batches. [PC] #29 (tail_order.rs):
			// `group(g)` = the CPU-clipped and metal draws of the moby group g (0 first round, 1 late main walk, 2 late deferred list).
			let metal = self.metal.props.as_ref().zip(self.metal.tex.as_ref()).filter(|_| scene.props_shown && !warp);
			let group = |g: usize| (scene.clip_group(g), metal.map_or(&[][..], |(b, _)| crate::viewer::gpu::tail_order::TailOrder::group_slice(&scene.tail.metal_ends, g, &b.draws)));
			let (clip_first, metal_first) = group(0);
            let (opaque,after_volume)=if let Some((main,after))=&remaining {
                if crate::devtune::f32("studio_roles",0.)>=2. {
                    let tris=|ds:&[Draw]|ds.iter().map(|d|d.count as u64/3).sum::<u64>();
                    eprintln!("winner fallback: {} / {} opaque triangles",tris(main)+tris(after),tris(&props_live));
                }
                (main,after)
            } else {(if volumes.is_some(){&props_main}else{&props_live},&props_late)};
            let family = (winner && dc.u.eye[3] < -0.5 && self.p5_pipeline.is_some()
                && crate::devtune::f32("winner_family",1.)>0.5)
                .then_some((dc.u.metal[13][3] as usize)&3).filter(|&f|f<3);
            let m = Mobies { family, scene, skinned, inst: &moby_inst, marker, props, clipped, debris, warp: warp_batch, metal };
            self.opaque_batches(pass,dc,db,&m,(warp,winner,volumes.is_some(),marker_late.is_some()),opaque,&props_live,clip_first,after_volume);
			self.pass_pools(&mut pass, warp, metal.map(|(b, tex)| (b, metal_first, tex)), water_on, wrec);
			let restore=winner && restore_draws();
            if !winner || restore { self.pass_shrubs(&mut pass, scene, warp, array, multi,restore); }
            else if !warp && !dskip("veg") {
                crate::viewer::passtime::lap(pass, "pools");
                pass.set_bind_group(0, &self.ubind, &[]);
                self.pass_soft_shrubs(pass, scene);
                if super::passes::fx_laps() > 0 { crate::viewer::passtime::lap(pass, "soft shrubs"); }
                self.veg.encode(pass, scene);
                crate::viewer::passtime::lap(pass, "veg");
            }
			// [PC] #29 (tail_order.rs): the late mobys of retail's main walk draw (opaque, then blended) right after the first round and
			// BEFORE the shadow volumes, so the volumes darken them as in retail; the late ones of the deferred list come last.
			let tail = scene.props_tail_draws(props.is_some());
			let rounds: [Round; 3] = [1, 2, 3].map(|g| { let (clip, metal) = group(g); Round { props: &tail[g - 1], clip, metal } });
			let abe = !dskip("abe") && (scene.props_shown || scene.marker_shown || warp);
			let pre = volumes.is_some() && !rounds[0].is_empty();
            #[cfg(feature="scene-winner")]
            let reduced=if winner && abe && scene.props_shown && scene.props_inst.len()==scene.slot_runs.len(){
                self.metalenv.studio.winner.as_ref().map(|stage| {
                    let mut ordered=scene.ordered_display(|s|visible.get(s)!=Some(&false)
                        && !scene.tail.is_late(s) && !stage.blended(s) && !stage.faded(s)
                        && (!pre || scene.props_late.contains(&s)) && !scene.fully_solid(s),Some(stage));
                    if compact && family.is_some() && ordered.lists.iter().any(|ds|!ds.is_empty()) {
                        ordered.family_culls=Some(scene.family_culls(stage));
                    }
                    ordered
                })
            }else{None};
            #[cfg(not(feature="scene-winner"))]
            let reduced:Option<super::super::props_live::Ordered>=None;
			if pre {
				if let Some(f) = early.take() { f(pass, wrec); }
				if abe {
					self.abe_round(pass, &m, &Blend { filtered:None, marker: marker_late.is_none(), props: &props_main, clip: clip_first, debris: true, warp: true, metal: metal_first });
				}
				self.tail_round(pass, &m, &rounds[0]);
			}
			if volumes.is_some() { self.add_round(pass, scene, props, skinned, &moby_inst, AddPart::Main); } // [PC] #29 (moby_add.rs): the flagged mobys of the main walk, before the volumes
			// BRIDGE-64a: the shadow volumes and the darken, then the deferred-list slots drawn opaque over them.
			if role_laps {crate::viewer::passtime::lap(pass,"pre-volume effects");}
            if let Some(vb) = volumes.filter(|_| !dskip("vol")) {
				pass.set_bind_group(0, &self.ubind, &[]);
				self.shadow.draw(&mut pass, vb, self.volume_counts);
                #[cfg(feature="scene-winner")]
                super::submission::claim("volume",1);
			}
            self.draw_late_marker(pass,scene,marker_late,&moby_inst);
			if role_laps {crate::viewer::passtime::lap(pass,"volume and marker");}
            if let (Some(_), Some(batch)) = (volumes.filter(|_| !dskip("plate")), props) {
                if winner && skinned.is_some() && !after_volume.is_empty() && crate::devtune::f32("winner_late_z",1.)>0.5 {
                    self.actor_depth(pass,scene,after_volume,&moby_inst);
                }
				let (pipeline, cull) = match skinned {
					Some((pg, sj)) => {
						pass.set_bind_group(2, &pg.bind, &[]);
						pass.set_vertex_buffer(1, sj.slice(..));
						(&pg.pipeline, &pg.pipeline_cull)
					}
					None => (&self.pipeline, &self.pipeline_cull),
				};
				let pipeline=family.filter(|_|after_volume.iter().any(|d|d.cull==0)).map_or(pipeline,|f|pipeline.for_family(f));
                let cull=family.filter(|_|after_volume.iter().any(|d|d.cull!=0)).map_or(cull,|f|cull.for_family(f));
                pass.set_vertex_buffer(0, batch.vbuf.slice(..));
                pass.set_index_buffer(batch.ibuf.slice(..), wgpu::IndexFormat::Uint32);
                let mut bound=None;
                let mut texture=None;
                for d in after_volume {
                    if super::sample_probe::active(){
                        super::sample_probe::draw(self,pass,scene,"post",d,moby_inst(d),skinned.is_none(),2,&scene.bind_groups[d.texture]);
                        bound=None;texture=None;
                    }
                    if bound!=Some(d.cull) {bound=Some(d.cull);
					pass.set_pipeline(if d.cull != 0 { &cull[d.cull as usize - 1] } else { pipeline });}
                    if texture!=Some(d.texture) {texture=Some(d.texture);pass.set_bind_group(1, &scene.bind_groups[d.texture], &[]);}
                    let inst = moby_inst(d);
                    pass.draw_indexed(d.start..d.start + d.count, 0, inst..inst + 1);
                }
            }
            if role_laps {crate::viewer::passtime::lap(pass,"post-volume opaque");}
            // Winner has merged its reversed Z into the ordinary level depth.
            // Write the groom here so later glass, water and particles see it.
            if winner && props.is_some() && crate::portrait::enabled() {
                crate::viewer::portrait_world::draw(self, pass, &dc.u);
            }
            if let Some(f) = early.take() { f(pass, wrec); }
            if role_laps {crate::viewer::passtime::lap(pass,"pre-blend remainder");}
			if abe {
				let b = if pre {
					Blend { marker: marker_late.is_some(), props:&props_late, filtered:reduced.as_ref(), ..Blend::NONE } // the rest blended before the volumes
				} else {
					Blend { marker: true, props:&props_live, filtered:reduced.as_ref(), clip: clip_first, debris: true, warp: true, metal: metal_first }
				};
				super::sample_probe::ordered(true);
                self.abe_round(pass, &m, &b);
                super::sample_probe::ordered(false);
			}
			if role_laps {crate::viewer::passtime::lap(pass,"ordered blend");}
            self.tail_rounds_add(pass, &m, &rounds[pre as usize..if self.panes_after(post_on, warp) { 2 } else { 3 }], if volumes.is_some() { AddPart::Deferred } else { AddPart::All });
            if role_laps {crate::viewer::passtime::lap(pass,"late and additive");}
            self.fur_draw(pass, scene, warp);
            if role_laps {crate::viewer::passtime::lap(pass,"fur shells");} // [PC] #29 (moby_add.rs): then the additive mobys (the deferred ones with volumes), over everything blended; [PC] fur (furfx.rs): the hero's blended shells last
	}

	pub(super) fn pass_shop_models(&self, pass: &mut wgpu::RenderPass<'_>, scene: &Scene, cam: &Camera, eye: &Camera, aspect: f32, wfar: f32, warp: bool) {
			crate::viewer::passtime::lap(pass, "quads");
			// NOV-13.3: the vendor shop's item models, world mobies seen by the world camera (our notes
			// "NOV-13.3"). Their meshes are the model-space preview batches, so the view-projection takes the model
			// matrix and the eye, the point lights and the light direction move into the model frame. Lit by the
			// preview's fixed menu light [P] (the shop slots' moby lighting is not mapped).
			for (k, (class, m)) in self.shop_models.iter().take(if warp { 0 } else { 2 }).enumerate() {
				let Some((batch, ..)) = scene.previews.get(class) else { continue };
				let slot = 2 + k;
				let mut pu = self.uniforms(cam, &eye, aspect, (RETAIL_NEAR, wfar));
				let vp = pu.view_proj;
				for (c, col) in pu.view_proj.iter_mut().enumerate() {
					*col = [0, 1, 2, 3].map(|row| (0..4).map(|j| vp[j][row] * m[4 * c + j]).sum());
				}
				let local = |p: [f32; 4]| {
					let d = [p[0] - m[12], p[1] - m[13], p[2] - m[14]];
					let l = [0, 1, 2].map(|c| m[4 * c] * d[0] + m[4 * c + 1] * d[1] + m[4 * c + 2] * d[2]);
					[l[0], l[1], l[2], p[3]]
				};
				pu.eye = local(pu.eye);
				for i in (0..pu.points.len()).step_by(2) {
					pu.points[i] = local(pu.points[i]);
				}
				let (l, c) = (MENU_LIGHT_DIR, MENU_LIGHT_COLOUR);
				let to_light = [0, 1, 2].map(|k| -(m[4 * k] * l[0] + m[4 * k + 1] * l[1] + m[4 * k + 2] * l[2]));
				pu.lights[MENU_LIGHT_SLOT] = [[c[0], c[1], c[2], -0.25], [to_light[0], to_light[1], to_light[2], 0.0], [0.0; 4], [0.0; 4]];
				self.queue.write_buffer(&self.pbuf[slot], 0, bytemuck::bytes_of(&super::super::volfog::fade_retail_fog(pu))); // [PC] the frame's decided fog scale, like the world
				pass.set_pipeline(&self.pipeline);
				pass.set_bind_group(0, &self.pbind[slot], &[]);
				pass.set_vertex_buffer(0, batch.vbuf.slice(..));
				pass.set_index_buffer(batch.ibuf.slice(..), wgpu::IndexFormat::Uint32);
				for d in &batch.draws {
					pass.set_bind_group(1, &scene.bind_groups[d.texture], &[]);
					pass.draw_indexed(d.start..d.start + d.count, 0, 0..1);
				}
				// Texels below alpha 0x80 blend (MOBY-GS), as in the scene pass.
				for pipeline in self.moby_pipelines.iter() {
					pass.set_pipeline(pipeline);
					for d in &batch.draws {
						pass.set_bind_group(1, &scene.bind_groups[d.texture], &[]);
						pass.draw_indexed(d.start..d.start + d.count, 0, 0..1);
					}
				}
			}
	}
}
