//! [PC] Issue #29 (Qwark's TV): the draws of the blended texels (retail's ABE pass) and the late rounds of the mobys ranked after a
//! blended no-Z tail (`tail_order.rs`).

use super::*;
use crate::viewer::gpu::moby_add::AddPart;
use crate::viewer::passtime::draw_cost;

/// The props batch's pose bind and pipelines when it is posed by `vs_props` (`pass_world`'s `skinned`, kept for the props batch only).
pub(super) type Skinned<'a> = Option<(&'a crate::viewer::gpuskin::PropsGpu, &'a wgpu::Buffer)>;

/// The moby batches of one level pass (`pass_world`): what the blend pass and the late rounds draw.
pub(super) struct Mobies<'a> {
	pub family: Option<usize>,
	pub scene: &'a Scene,
	pub skinned: Skinned<'a>,
	/// Moby draw instance word (`pass_world`'s `moby_inst`).
	pub inst: &'a dyn Fn(&Draw) -> u32,
	pub marker: Option<&'a Batch>,
	pub props: Option<&'a Batch>,
	pub clipped: Option<&'a Batch>,
	pub debris: Option<&'a Batch>,
	pub warp: Option<&'a Batch>,
	pub metal: Option<(&'a Batch, &'a [wgpu::BindGroup; 2])>,
}

/// One blend pass: the draws of each batch it covers (`marker`, `debris` and `warp` draw their batch whole).
pub(super) struct Blend<'a> {
    pub filtered:Option<&'a super::super::props_live::Ordered>,
	pub marker: bool,
	pub props: &'a [Draw],
	pub clip: &'a [Draw],
	pub debris: bool,
	pub warp: bool,
	pub metal: &'a [Draw],
}

impl Blend<'_> {
	pub(super) const NONE: Blend<'static> = Blend { filtered:None, marker: false, props: &[], clip: &[], debris: false, warp: false, metal: &[] };
}

/// A late round: the draws of the mobys of one group of `tail_order.rs` (props, their CPU-clipped faces and their metal faces).
pub(super) struct Round<'a> {
	pub props: &'a [Draw],
	pub clip: &'a [Draw],
	pub metal: &'a [Draw],
}

impl Round<'_> {
	pub(super) fn is_empty(&self) -> bool {
		self.props.is_empty() && self.clip.is_empty() && self.metal.is_empty()
	}
}

impl Gpu {
	/// Retail draws every moby texel through one ABE pass: one batch's texels below alpha 0x80 blend here (MOBY-GS), `draws` through
	/// both moby pipelines. `skinned`: the props batch's pose (None for every other batch).
	pub(super) fn abe_batch(&self, pass: &mut wgpu::RenderPass<'_>, scene: &Scene, batch: &Batch, skinned: Skinned, draws: &[Draw], filtered:Option<&super::super::props_live::Ordered>, inst: &dyn Fn(&Draw) -> u32, family: Option<usize>) {
		if draws.is_empty() && filtered.is_none() { return; }
		pass.set_vertex_buffer(0, batch.vbuf.slice(..));
		pass.set_index_buffer(batch.ibuf.slice(..), wgpu::IndexFormat::Uint32);
		let _span = crate::viewer::metalpipe::review_span("r8_blended");
        let (pipelines, culled) = match skinned {
			Some((pg, sj)) => {
				pass.set_bind_group(2, &pg.bind, &[]);
				pass.set_vertex_buffer(1, sj.slice(..));
				(&pg.moby_pipelines, &pg.moby_cull)
			}
			None => (&self.moby_pipelines, &self.moby_cull),
		};
        let kinds = filtered.and_then(|pair|pair.family_culls);
        let pipelines=family.filter(|_|kinds.map_or_else(||draws.iter().any(|d|d.cull==0),|k|k[0]))
            .map_or(pipelines,|f|pipelines.for_family(f));
        let culled=family.filter(|_|kinds.map_or_else(||draws.iter().any(|d|d.cull!=0),|k|k[1]))
            .map_or(culled,|f|culled.for_family(f));
        let glass = if std::ptr::eq(batch,&scene.props) {
            super::super::glass::ranges(Some(scene), &[],false)
        } else if std::ptr::eq(batch,&scene.clip_batch) {
            super::super::glass::ranges(None, &scene.clip_glass,false)
        } else { Vec::new() };
        #[cfg(feature="scene-winner")]
        let visor=(std::ptr::eq(batch,&scene.props) || std::ptr::eq(batch,&scene.clip_batch)).then(||crate::viewer::studio::visor::slot(scene)).flatten();
        for k in 0..pipelines.len() {
            let draws=filtered.map_or(draws,|pair|pair.lists[k].as_slice());
			let mut bound = None;
			let mut texture = None;
			for (idx,d) in draws.iter().enumerate() {
                #[cfg(feature="scene-winner")]
                if skinned.is_some() || std::ptr::eq(batch,&scene.clip_batch) {
                    let hi=scene.tie_alpha.bound(d.texture).1;
                    if hi==0 || (k==0 && hi<=186) {continue;}
                }
                let mark=if draw_cost::enabled(){
                    let kind=if std::ptr::eq(batch,&scene.props){"prop"}else if std::ptr::eq(batch,&scene.clip_batch){"clip"}else if std::ptr::eq(batch,&scene.marker){"marker"}else{"debris/warp"};
                    draw_cost::begin(pass,Some(scene),kind,k,d)
                }else{None};
                if super::sample_probe::measuring(){
                    let name=if std::ptr::eq(batch,&scene.props){"props"}else if std::ptr::eq(batch,&scene.clip_batch){"clip"}else if std::ptr::eq(batch,&scene.marker){"marker"}else{"debris"};
                    super::sample_probe::draw(self,pass,scene,name,d,inst(d),skinned.is_none(),k as u8,&scene.bind_groups[d.texture]);
                    bound=None;texture=None;
                }
                #[cfg(feature="scene-winner")]
                if visor==Some(d.texture) {
                    if k==1 && let Some(w)=self.metalenv.studio.winner.as_ref() {
                        pass.set_pipeline(w.visor.get(&self.device,&self.props_gpu.maker,skinned.is_none()));
                        pass.set_bind_group(1,&scene.bind_groups[d.texture],&[]);
                        if skinned.is_none() {pass.set_bind_group(2,&self.props_gpu.bind,&[]);}
                        let i=inst(d);
                        pass.draw_indexed(d.start..d.start+d.count,0,i..i+1);
                    }
                    draw_cost::end(pass,mark);
                    bound=None;
                    texture=None;
                    continue;
                }
                #[cfg(feature="scene-winner")]
                if ((skinned.is_some() && std::ptr::eq(batch,&scene.props)) || std::ptr::eq(batch,&scene.clip_batch))
                    && self.metalenv.studio.winner.as_ref().and_then(|s|s.optics.as_ref())
                    .is_some_and(|cache|{
                        cache.draw(pass,scene,d,||inst(d),skinned.is_none().then_some(&self.props_gpu.bind),k)
                    }) {
                    super::submission::issue(if std::ptr::eq(batch,&scene.clip_batch){"clip-ordered"}else{"actor-ordered"},d.texture,&(d.start..d.start+d.count));
                    draw_cost::end(pass,mark);
                    bound=None;
                    texture=None;
                    continue;
                }
                if texture != Some(d.texture) {
                    pass.set_bind_group(1, &scene.bind_groups[d.texture], &[]);
                    texture = Some(d.texture);
                }
                let inst = inst(d);
                if k==0 && filtered.is_some_and(|pair|pair.immediate.get(idx)==Some(&true))
                    && let Some(pipe)=skinned.and_then(|(pg,_)|pg.subject_z.as_ref()) {
                    pass.set_pipeline(pipe);
                    let range=d.start..d.start+d.count;
                    #[cfg(feature="scene-winner")]
                    super::submission::issue("actor-ordered",d.texture,&range);
                    pass.draw_indexed(range,0,inst..inst+1);
                    bound=None;
                    draw_cost::end(pass,mark);
                    continue;
                }
                let spans = if k == 1 {glass.as_slice()} else {&[]};
                super::super::glass::parts(d, spans, |range,h| {
                    if bound != Some((d.cull,h)) {
                        pass.set_pipeline(if d.cull == 0 { &pipelines.glass(h)[k] }
                            else { &culled.glass(h)[2 * (d.cull as usize - 1) + k] });
                        bound = Some((d.cull,h));
                    }
                    #[cfg(feature="scene-winner")]
                    super::submission::issue(if std::ptr::eq(batch,&scene.clip_batch){"clip-ordered"}else{"actor-ordered"},d.texture,&range);
                    pass.draw_indexed(range, 0, inst..inst + 1);
                });
                draw_cost::end(pass,mark);
			}
		}
	}

	/// BRIDGE-45: the metal texels below alpha 0x80 and every metal face drawn with a metal alpha below 0x80 (the ABE pass), `draws`
	/// of the metal batch.
	fn abe_metal(&self, pass: &mut wgpu::RenderPass<'_>, metal: Option<(&Batch, &[wgpu::BindGroup; 2])>, draws: &[Draw], texture: Option<usize>) {
		if let Some((batch, tex)) = metal.filter(|_| !draws.is_empty()) {
			pass.set_vertex_buffer(0, batch.vbuf.slice(..));
			pass.set_index_buffer(batch.ibuf.slice(..), wgpu::IndexFormat::Uint32);
			let pipes = &self.moby_pipelines;
            let glass = super::super::glass::ranges(None, &self.metal.glass_ranges,true);
            let dome = super::super::glass::ranges(None, &self.metal.glass_ranges,false);
            for (k,pipeline) in pipes.iter().enumerate() {
				pass.set_pipeline(pipeline);
				for d in draws.iter().filter(|d| texture.is_none_or(|t| t == d.texture)) {
                    let mark=draw_cost::begin(pass,None,"metal",k,d);
					if super::sample_probe::measuring() {
                        if let Some(scene)=self.scene.as_ref(){
                            super::sample_probe::draw(self,pass,scene,"metal",d,crate::viewer::metalfx::chrome_instance(d),true,k as u8,&tex[d.texture]);
                            pass.set_pipeline(pipeline);
                        }
                    }
                    pass.set_bind_group(1, &tex[d.texture], &[]);
                    let inst = crate::viewer::metalfx::chrome_instance(d);
                    #[cfg(feature="scene-winner")]
                    let cache=if k==1 && d.texture==1 {
                        self.metalenv.studio.winner.as_ref().and_then(|w|w.optics.as_ref())
                    }else{None};
                    #[cfg(feature="scene-winner")]
                    let segments=cache.map(|c|c.subdraws(d)).unwrap_or_default();
                    #[cfg(not(feature="scene-winner"))]
                    let segments:Vec<Draw>=Vec::new();
                    let list=if segments.is_empty(){std::slice::from_ref(d)}else{segments.as_slice()};
                    for d in list{
                        #[cfg(feature="scene-winner")]
                        if cache.is_some_and(|c|c.flat_sheet(pass,d,&tex[1],&self.props_gpu.bind)){
                            super::submission::issue("metal-ordered",d.texture,&(d.start..d.start+d.count));
                            continue;
                        }
                        let spans = if k != 1 {&[][..]} else if d.texture == 0 {glass.as_slice()} else {dome.as_slice()};
                        super::super::glass::parts(d,spans,|range,h| {
                            pass.set_pipeline(&pipes.glass(h)[k]);
                            #[cfg(feature="scene-winner")]
                            super::submission::issue("metal-ordered",d.texture,&range);
                            pass.draw_indexed(range,0,inst..inst+1);
                        });
                    }
                    draw_cost::end(pass,mark);
				}
			}
		}
	}

	/// One blend pass over the batches `b` selects (marker, props, clipped, debris, warp, then the metal faces, as retail's order).
	pub(super) fn abe_round(&self, pass: &mut wgpu::RenderPass<'_>, m: &Mobies, b: &Blend) {
		let scene = m.scene;
		if let Some(batch) = m.marker.filter(|_| b.marker) {
			self.abe_batch(pass, scene, batch, None, &batch.draws, None, m.inst, None);
		}
		for (batch, skinned, draws, filtered) in [(m.props,m.skinned,b.props,b.filtered),(m.clipped,None,b.clip,None)] {
			if let Some(batch) = batch.filter(|_|filtered.map_or(!draws.is_empty(),|r|r.lists.iter().any(|v|!v.is_empty()))) {
                self.abe_batch(pass, scene, batch, skinned, draws, filtered, m.inst, m.family);
			}
		}
		for batch in [m.debris.filter(|_| b.debris), m.warp.filter(|_| b.warp)].into_iter().flatten() {
			self.abe_batch(pass, scene, batch, None, &batch.draws, None, m.inst, None);
		}
		self.abe_metal(pass, m.metal, b.metal, None);
	}

	/// The late rounds `rounds` of the level pass, then the additive mobys of `add` (`moby_add.rs`, retail's ALPHA_1 0x48) over everything blended.
	pub(super) fn tail_rounds_add(&self, pass: &mut wgpu::RenderPass<'_>, m: &Mobies, rounds: &[Round], add: AddPart) {
		for r in rounds {
			self.tail_round(pass, m, r);
		}
		self.add_round(pass, m.scene, m.props, m.skinned, m.inst, add);
	}

	/// Original metal packets in a late round: keep glass before the body (Clank's soft dome rim), but chrome after it.
	/// Chrome is a coplanar reflection over the LOD surface; a later opaque body would erase it.
	fn late_metal(&self, pass: &mut wgpu::RenderPass<'_>, m: &Mobies, draws: &[Draw], texture: usize) {
		if let Some((batch, tex)) = m.metal.filter(|_| !draws.is_empty()) {
			pass.set_vertex_buffer(0, batch.vbuf.slice(..));
			pass.set_index_buffer(batch.ibuf.slice(..), wgpu::IndexFormat::Uint32);
			for d in draws.iter().filter(|d| d.texture == texture) {
				pass.set_pipeline(if d.cull != 0 { &self.pipeline_cull[d.cull as usize - 1] } else { &self.pipeline });
				pass.set_bind_group(1, &tex[d.texture], &[]);
				#[cfg(feature="scene-winner")]
                super::submission::issue("metal-tail",d.texture,&(d.start..d.start+d.count));
                let inst = crate::viewer::metalfx::chrome_instance(d); pass.draw_indexed(d.start..d.start + d.count, 0, inst..inst + 1);
			}
		}
		if !dskip("abe") { self.abe_metal(pass, m.metal, draws, Some(texture)); }
	}

	/// The late mobys' base surfaces, then their original chrome reflection. The order is the same whichever tail group
	/// visibility selects; it does not depend on the optional metal shader or use an opacity/depth offset workaround.
	pub(super) fn tail_round(&self, pass: &mut wgpu::RenderPass<'_>, m: &Mobies, r: &Round) {
		let scene = m.scene;
		self.late_metal(pass, m, r.metal, 1);
		for (batch, skinned, draws) in [(m.props, m.skinned, r.props), (m.clipped, None, r.clip)] {
			let Some(batch) = batch.filter(|_| !draws.is_empty()) else { continue };
			let (pipeline, cull) = match skinned {
				Some((pg, sj)) => {
					pass.set_bind_group(2, &pg.bind, &[]);
					pass.set_vertex_buffer(1, sj.slice(..));
					(&pg.pipeline, &pg.pipeline_cull)
				}
				None => (&self.pipeline, &self.pipeline_cull),
			};
			pass.set_pipeline(pipeline);
			pass.set_vertex_buffer(0, batch.vbuf.slice(..));
			pass.set_index_buffer(batch.ibuf.slice(..), wgpu::IndexFormat::Uint32);
			for d in draws {
				pass.set_pipeline(if d.cull != 0 { &cull[d.cull as usize - 1] } else { pipeline });
				pass.set_bind_group(1, &scene.bind_groups[d.texture], &[]);
				#[cfg(feature="scene-winner")]
                super::submission::issue(if std::ptr::eq(batch,&scene.clip_batch){"clip-tail"}else{"actor-tail"},d.texture,&(d.start..d.start+d.count));
                let inst = (m.inst)(d);
				pass.draw_indexed(d.start..d.start + d.count, 0, inst..inst + 1);
			}
		}
		if !dskip("abe") {
			self.abe_round(pass, m, &Blend { props: r.props, clip: r.clip, ..Blend::NONE });
		}
		self.late_metal(pass, m, r.metal, 0);
	}
}
