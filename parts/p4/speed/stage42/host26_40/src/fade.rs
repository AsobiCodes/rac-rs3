//! Defer the last fade step until opaque lighting is available. The backdrop
//! lives only between the visibility update and the ordinary reflection pass.
use super::*;

pub(super) struct Layer {
    previous: TextureView,
    blend: DrawJob,
}

impl Layer {
    pub(super) fn pipeline(d: &Device) -> RenderPipeline {
        let shader=crate::programs::shader(d, ShaderModuleDescriptor{
            label:Some("Cast fade"),source:ShaderSource::Wgsl(include_str!("../fade.wgsl").into()),
        });
        let channel=BlendComponent{src_factor:BlendFactor::Constant,
            dst_factor:BlendFactor::OneMinusConstant,operation:BlendOperation::Add};
        let pipeline=crate::programs::render(d, &RenderPipelineDescriptor{
            label:Some("Cast backdrop"),layout:None,vertex:VertexState{
                module:&shader,entry_point:Some("vertex"),buffers:&[],compilation_options:Default::default(),
            },
            fragment:Some(FragmentState{
                module:&shader,entry_point:Some("fragment"),compilation_options:Default::default(),
                targets:&[Some(ColorTargetState{
                    format:TextureFormat::Rgba16Float,write_mask:ColorWrites::COLOR,
                    blend:Some(BlendState{color:channel,alpha:BlendComponent::REPLACE}),
                })],
            }),
            primitive:Default::default(),depth_stencil:None,multisample:Default::default(),
            multiview_mask:None,cache:None,
        });
        pipeline
    }

    pub(super) fn new(d:&Device, spec:&TextureView, gb:&TextureView, frame:&Buffer) -> Self {
        let pipeline = Self::pipeline(d);
        let inputs=group(d,&pipeline.get_bind_group_layout(0),vec![
            (0,frame.as_entire_binding()),(1,BindingResource::TextureView(gb)),(2,BindingResource::TextureView(spec)),
        ]);
        Self{previous:spec.clone(),blend:(pipeline,inputs)}
    }

    fn resident(view:&TextureView)->Option<RenderPassColorAttachment<'_>>{
        Some(RenderPassColorAttachment{view,resolve_target:None,depth_slice:None,
            ops:Operations{load:LoadOp::Load,store:StoreOp::Store}})
    }

    pub(super) fn draw(&self,e:&mut CommandEncoder,mesh:&MovingMesh,range:std::ops::Range<u32>,
        gb:&TextureView,velocity:&TextureView,depth:&TextureView,radiance:&TextureView,
        sun:&ComputeJob,actor:&ComputeJob) -> u32 {
        let count=range.end-range.start;
        let (_,_,posed,indices,_,raster,_,_,_)=mesh;
        {
            let mut p=e.begin_render_pass(&RenderPassDescriptor{
                label:Some("Cast final fade step"),
                color_attachments:&[Self::resident(gb),Self::resident(velocity)],
                depth_stencil_attachment:Some(RenderPassDepthStencilAttachment{
                    view:depth,depth_ops:Some(Operations{load:LoadOp::Load,store:StoreOp::Store}),
                    stencil_ops:None,
                }),..Default::default()
            });
            p.set_pipeline(&raster.0);
            p.set_bind_group(0,&raster.1,&[]);
            p.set_vertex_buffer(0,posed.slice(..));
            p.set_index_buffer(indices.slice(..),IndexFormat::Uint32);
            p.draw_indexed(range,0,0..1);
        }
        // Re-evaluate the sun on the new depth. Specular scratch is written
        // anew by gloss after this draw. Do not retain any prior-frame data.
        let (x,y)=extent::groups(8);
        compute(e,sun,x,y);
        e.copy_texture_to_texture(radiance.texture().as_image_copy(),
            self.previous.texture().as_image_copy(),size(extent::w(),extent::h(),1));
        compute(e,actor,x,y);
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
