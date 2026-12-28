//! Defer the last fade step until opaque lighting is available. The backdrop
//! lives only between the visibility update and the ordinary reflection pass.
//! With fade_target the first light stays in radiance and the second writes
//! the actors directly into the unused gloss image instead of copying a frame.
use super::*;

fn requested()->bool {
    programs::geology::tuned("fade_target",0.)>0.5
        && programs::geology::tuned("fade_reuse",0.)==0.
        && ["RAC_WGSL_DIR","RAC_E28_TAP"].iter().all(|k|std::env::var_os(k).is_none())
}

// The caller excludes the raster scenery pass: set_pixel reads spec as a
// packed distance there. With ordinary query scenery, gloss is the next
// writer after the actor blend. Reject aliases and incompatible targets.
pub(super) fn can_redirect(spec:&TextureView,b:&[(u32,Res<'_>)])->bool {
    if !requested() {return false;}
    let target=spec.texture();
    if target.format()!=TextureFormat::Rgba16Float || target.sample_count()!=1
        || !target.usage().contains(TextureUsages::STORAGE_BINDING|TextureUsages::TEXTURE_BINDING)
    {return false;}
    let mut found=false;
    for (slot,res) in b {
        if let BindingResource::TextureView(view)=res {
            let texture=view.texture();
            if texture==target {return false;}
            if *slot==7 {
                if found || texture.size()!=target.size() || texture.format()!=target.format() {return false;}
                found=true;
            }
        }
    }
    found
}

pub(super) struct Layer {
    copy_to: Option<TextureView>,
    blend: DrawJob,
    partial: Option<ComputeJob>,
}

impl Layer {
    pub(super) fn pipeline(d: &Device) -> RenderPipeline {
        Self::blend_pipeline(d,requested())
    }

    fn blend_pipeline(d:&Device,redirect:bool)->RenderPipeline {
        let shader=crate::programs::shader(d, ShaderModuleDescriptor{
            label:Some("Cast fade"),source:ShaderSource::Wgsl(include_str!("../fade.wgsl").into()),
        });
        // RGB = old/128 + new*127/128. In both paths alpha is the new
        // receiver's reflection strength. The ordinary path already has
        // that alpha in the attachment. The redirected path must store it.
        let (src_factor,dst_factor,write_mask)=if redirect {
            (BlendFactor::OneMinusConstant,BlendFactor::Constant,ColorWrites::ALL)
        } else {
            (BlendFactor::Constant,BlendFactor::OneMinusConstant,ColorWrites::COLOR)
        };
        let channel=BlendComponent{src_factor,dst_factor,operation:BlendOperation::Add};
        let pipeline=crate::programs::render(d, &RenderPipelineDescriptor{
            label:Some("Cast backdrop"),layout:None,vertex:VertexState{
                module:&shader,entry_point:Some("vertex"),buffers:&[],compilation_options:Default::default(),
            },
            fragment:Some(FragmentState{
                module:&shader,entry_point:Some("fragment"),compilation_options:Default::default(),
                targets:&[Some(ColorTargetState{
                    format:TextureFormat::Rgba16Float,write_mask,
                    blend:Some(BlendState{color:channel,alpha:BlendComponent::REPLACE}),
                })],
            }),
            primitive:Default::default(),depth_stencil:None,multisample:Default::default(),
            multiview_mask:None,cache:None,
        });
        pipeline
    }

    pub(super) fn new(d:&Device, spec:&TextureView, gb:&TextureView, frame:&Buffer,
        partial:Option<ComputeJob>, actor:&actor_pass::Light) -> Self {
        let redirect=actor.fade_target();
        if requested() {
            eprintln!("winner: final fade target {}",if redirect {"spec"} else {"radiance (copy fallback)"});
        }
        let pipeline = Self::blend_pipeline(d,redirect);
        let inputs=group(d,&pipeline.get_bind_group_layout(0),vec![
            (0,frame.as_entire_binding()),(1,BindingResource::TextureView(gb)),(2,BindingResource::TextureView(spec)),
        ]);
        Self{copy_to:(!redirect).then(||spec.clone()),blend:(pipeline,inputs),partial}
    }

    fn resident(view:&TextureView)->Option<RenderPassColorAttachment<'_>>{
        Some(RenderPassColorAttachment{view,resolve_target:None,depth_slice:None,
            ops:Operations{load:LoadOp::Load,store:StoreOp::Store}})
    }

    pub(super) fn draw(&self,e:&mut CommandEncoder,mesh:&MovingMesh,range:std::ops::Range<u32>,
        gb:&TextureView,velocity:&TextureView,depth:&TextureView,radiance:&TextureView,
        sun:&ComputeJob,actor:&actor_pass::Light,cast_runs:&[std::ops::Range<u32>]) -> u32 {
        let count=range.end-range.start;
        let (_,_,posed,indices,_,raster,_,_,_)=mesh;
        actor.save(e,depth);
        // Keep the regular path if any later pass needs the full sun map.
        let late=self.partial.as_ref().and(actor.delta.as_ref()).zip(raster.mark.as_ref());
        {
            let attachments=[Self::resident(gb),Self::resident(velocity),
                late.map(|(l,_)| RenderPassColorAttachment{
                    view:&l.mark,resolve_target:None,depth_slice:None,
                    ops:Operations{load:LoadOp::Clear(Color::TRANSPARENT),store:StoreOp::Store}
                })];
            let mut p=e.begin_render_pass(&RenderPassDescriptor{
                label:Some("Cast final fade step"),
                color_attachments:&attachments[..if late.is_some(){3}else{2}],
                depth_stencil_attachment:Some(RenderPassDepthStencilAttachment{
                    view:depth,depth_ops:Some(Operations{load:LoadOp::Load,store:StoreOp::Store}),
                    stencil_ops:None,
                }),..Default::default()
            });
            p.set_vertex_buffer(0,posed.slice(..));
            p.set_index_buffer(indices.slice(..),IndexFormat::Uint32);
            if let Some((_,draw))=late {
                p.set_pipeline(&draw.0);
                p.set_bind_group(0,&draw.1,&[]);
                p.draw_indexed(range,0,0..1);
            } else {raster.draw(&mut p,range,cast_runs);}
        }
        // Re-evaluate the sun on the new depth. Specular scratch is written
        // anew by gloss after this draw. Do not retain any prior-frame data.
        let (x,y)=extent::groups(8);
        compute(e,late.map(|(l,_)|&l.sun).or(self.partial.as_ref()).unwrap_or(sun),x,y);
        if let Some(previous)=&self.copy_to {
            e.copy_texture_to_texture(radiance.texture().as_image_copy(),
                previous.texture().as_image_copy(),size(extent::w(),extent::h(),1));
        }
        // Both actorLight and the optional castStyled use the same current
        // gb and frame tag (128) as fade.wgsl. Together they write every
        // selected pixel. Other spec pixels are discarded by the fragment.
        if let Some((l,_))=late {compute(e,&l.actor,x,y);} else {actor.relight(e,x,y);}
        let mut p=e.begin_render_pass(&RenderPassDescriptor{
            label:Some("Cast underlay"),color_attachments:&[Self::resident(radiance)],
            ..Default::default()
        });
        let a=1./128.;
        p.set_blend_constant(Color{r:a,g:a,b:a,a});
        p.set_pipeline(&self.blend.0);
        p.set_bind_group(0,&self.blend.1,&[]);
        p.draw(0..3,0..1);
        count
    }
}
