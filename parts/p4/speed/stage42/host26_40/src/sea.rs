//! One view-centred grid replaces the single flat cover only for an open
//! ocean. Copy the original Z for contact foam, then let the displaced water
//! write the actual visible Z so actors and sprays can pass behind a crest.
use super::*;
const CELLS:u32=320;
pub(super) struct Sea {
    pipe:RenderPipeline, bind:BindGroup, indices:Buffer, bed:Texture, depth:TextureView,
}
impl Sea {
    pub(super) fn pipeline(d:&Device)->RenderPipeline {
        let code=concat!(include_str!("../ordered.wgsl"),"\n",include_str!("../waves.wgsl"),
            "\n",include_str!("../swell.wgsl"));
        let mut code=code.to_owned();
        if super::hero_on() {
            for (a,b) in [("    let up=select(-1.,1.,cam.eye.z>surface.z);\n","    let touch=heroWater(vec3f(p,v.plane.x),foot,time);\n    let up=select(-1.,1.,cam.eye.z>surface.z);\n"),
                // The swimmer is no shore: no surf round his own body.
                ("let wet=1.-smoothstep(.026,wash,column);","let own=smoothstep(1.2,2.4,distance(p,hero.count.zw));let wet=own*(1.-smoothstep(.026,wash,column));"),
                ("let fringe=1.-smoothstep(","let fringe=own*1.-own*smoothstep("),
                ("normalize(vec3f(-chop,1.))","normalize(vec3f(-chop-touch.xy,1.))"),
                ("mix(col,froth,foam)+flash","mix(mix(col,froth,foam),heroFoam(n),touch.z)+flash")] {
                assert_eq!(code.matches(a).count(),1,"open water {a}");
                code=code.replacen(a,b,1);
            }
            code.push_str(include_str!("../hero_water.wgsl"));
        }
        let src=fx_visibility::pool(crate::water_fine::sea(std::borrow::Cow::Owned(code)));
        let shader=crate::programs::shader(d,ShaderModuleDescriptor {
            label:Some("open water"),source:ShaderSource::Wgsl(src),
        });
        crate::programs::render(d,&RenderPipelineDescriptor{
            label:Some("open water"),layout:None,
            vertex:VertexState{module:&shader,entry_point:Some("sea_vertex"),
                compilation_options:Default::default(),buffers:&[Some(VertexBufferLayout{
                    array_stride:48,step_mode:VertexStepMode::Instance,
                    attributes:&vertex_attr_array![0=>Float32x4],
                })]},
            fragment:Some(FragmentState{module:&shader,entry_point:Some("sea_colour"),
                compilation_options:Default::default(),targets:&[Some(ColorTargetState{
                    format:TextureFormat::Rgba16Float,
                    // rgb = water + (-alpha) x what is behind it; alpha stays the water's own mark.
                    blend:Some(BlendState{
                        color:BlendComponent{src_factor:BlendFactor::One,dst_factor:BlendFactor::SrcAlpha,operation:BlendOperation::Subtract},
                        alpha:BlendComponent{src_factor:BlendFactor::One,dst_factor:BlendFactor::Zero,operation:BlendOperation::Add},
                    }),write_mask:ColorWrites::ALL,
                })]}),
            primitive:Default::default(),multisample:Default::default(),multiview_mask:None,cache:None,
            depth_stencil:Some(DepthStencilState{format:TextureFormat::Depth32Float,
                depth_write_enabled:Some(true),depth_compare:Some(CompareFunction::Greater),
                stencil:Default::default(),bias:Default::default()}),
        })
    }
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(d:&Device,uniform:&Buffer,depth:&TextureView,lamps:&Buffer,
        tlas:&Tlas,attrs:&Buffer,library:&TextureView,sampler:&Sampler,flow:&TextureView,repeat:&Sampler)->Self {
        let pipe=Self::pipeline(d);
        let bed=texture(d,depth.texture().size(),TextureFormat::Depth32Float,
            TextureUsages::COPY_DST|TextureUsages::TEXTURE_BINDING);
        let view=bed.create_view(&Default::default());
        let bind=group(d,&pipe.get_bind_group_layout(0),vec![
            (0,uniform.as_entire_binding()),(1,BindingResource::TextureView(&view)),
            (2,lamps.as_entire_binding()),(3,tlas.as_binding()),(4,attrs.as_entire_binding()),
            (5,BindingResource::TextureView(library)),(6,BindingResource::Sampler(sampler)),
            (8,BindingResource::TextureView(flow)),(9,BindingResource::Sampler(repeat)),
        ]);
        let mut ix=Vec::with_capacity((CELLS*CELLS*6) as usize);
        // Small blocks for transform reuse. Share every border vertex across blocks.
        for j in (0..CELLS).step_by(8) {for i in (0..CELLS).step_by(8) {
            for y in j..j+8 {for x in i..i+8 {
                let a=y*(CELLS+1)+x;
                let b=a+CELLS+1;
                ix.extend_from_slice(&[a,a+1,b,b,a+1,b+1]);
            }}
        }}
        let indices=d.create_buffer_init(&util::BufferInitDescriptor{
            label:Some("swell grid"),contents:bytemuck::cast_slice(&ix),usage:BufferUsages::INDEX,
        });
        Self{pipe,bind,indices,bed,depth:depth.clone()}
    }
    pub(super) fn pipe(&self)->&RenderPipeline {&self.pipe}
    pub(super) fn draw(&self,e:&mut CommandEncoder,out:&TextureView,plane:&Buffer,touch:Option<BindGroup>) {
        e.copy_texture_to_texture(self.depth.texture().as_image_copy(),self.bed.as_image_copy(),self.bed.size());
        let mut p=e.begin_render_pass(&RenderPassDescriptor{
            label:Some("ocean waves"),color_attachments:&[Some(RenderPassColorAttachment{
                view:out,depth_slice:None,resolve_target:None,
                ops:Operations{load:LoadOp::Load,store:StoreOp::Store},
            })],depth_stencil_attachment:Some(RenderPassDepthStencilAttachment{
                view:&self.depth,depth_ops:Some(Operations{load:LoadOp::Load,store:StoreOp::Store}),
                stencil_ops:None,
            }),..Default::default()
        });
        p.set_pipeline(&self.pipe);
        p.set_bind_group(0,&self.bind,&[]);
        if let Some(g)=&touch {p.set_bind_group(1,g,&[]);}
        p.set_index_buffer(self.indices.slice(..),IndexFormat::Uint32);
        p.set_vertex_buffer(0,plane.slice(0..48));
        p.draw_indexed(0..CELLS*CELLS*6,0,0..1);
    }
}
