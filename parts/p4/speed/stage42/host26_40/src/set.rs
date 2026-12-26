//! Compact position-only batches. Each draw binds a local vertex slice so
//! instance_index + vertex_index / 3 is the original room primitive number.
use super::*;

#[derive(Clone)]
pub struct SceneryMesh {
    vertices: Buffer,
    spans: Vec<(u32,u32)>,
}
impl SceneryMesh {
    pub fn from_room(d:&Device, positions:&[u8], hits:&[u8])->Option<Self>{
        if hits.len()%16!=0 || positions.len()!=hits.len()/16*36 {return None;}
        let mut spans:Vec<(u32,u32)>=Vec::new();
        for (i,b) in hits.chunks_exact(16).enumerate() {
            if b[13]&14!=12 {continue;}
            let i=i as u32;
            if let Some((start,n))=spans.last_mut() && *start+*n==i {*n+=1;}
            else {spans.push((i,1));}
        }
        let count:usize=spans.iter().map(|&(_,n)|n as usize).sum();
        if count==0 {return None;}
        let mut bytes=Vec::with_capacity(count*36);
        for &(start,n) in &spans {
            bytes.extend_from_slice(&positions[start as usize*36..(start+n) as usize*36]);
        }
        let vertices=d.create_buffer_init(&util::BufferInitDescriptor{
            label:Some("Studio scenery positions"),contents:&bytes,usage:BufferUsages::VERTEX,
        });
        eprintln!("winner: scenery raster {count} triangles, {} bytes, {} spans",bytes.len(),spans.len());
        Some(Self{vertices,spans})
    }
}
pub(super) struct Batch {raster:Option<(SceneryMesh,DrawJob)>, blend:DrawJob}
impl Batch {
    pub(super) fn pipeline(d:&Device, draw:bool)->RenderPipeline {
        let module=crate::programs::shader(d, ShaderModuleDescriptor{
            label:Some("Studio scenery raster"),
            source:ShaderSource::Wgsl(concat!(include_str!("../visibility.wgsl"),include_str!("../set.wgsl")).into()),
        });
            let vb=[Some(VertexBufferLayout{array_stride:12,step_mode:VertexStepMode::Vertex,
                attributes:&vertex_attr_array![0=>Float32x3]})];
            let target=|format,blend|Some(ColorTargetState{format,blend,write_mask:ColorWrites::ALL});
            let opaque=[target(TextureFormat::Rgba32Uint,None),target(TextureFormat::Rg16Float,None)];
            // Do not treat opacity as the receiver's gloss coefficient.
            let over=[target(TextureFormat::Rgba16Float,Some(BlendState{
                color:BlendState::PREMULTIPLIED_ALPHA_BLENDING.color,
                alpha:BlendComponent{src_factor:BlendFactor::Zero,dst_factor:BlendFactor::Zero,
                    operation:BlendOperation::Add},
            }))];
            let p=crate::programs::render(d, &RenderPipelineDescriptor{
                label:Some(if draw {"Studio scenery depth"} else {"Studio scenery cover"}),layout:None,
                vertex:VertexState{module:&module,entry_point:Some(if draw {"set_vertex"} else {"set_cover"}),
                    buffers:if draw {&vb} else {&[]},compilation_options:Default::default()},
                fragment:Some(FragmentState{module:&module,entry_point:Some(if draw {"set_pixel"} else {"set_blend"}),
                    targets:if draw {&opaque} else {&over},compilation_options:Default::default()}),
                primitive:Default::default(),multisample:Default::default(),multiview_mask:None,cache:None,
                depth_stencil:draw.then_some(DepthStencilState{format:TextureFormat::Depth32Float,
                    depth_write_enabled:Some(true),depth_compare:Some(CompareFunction::Greater),
                    stencil:Default::default(),bias:Default::default()}),
            });
        p
    }

    pub(super) fn new(d:&Device,mesh:Option<SceneryMesh>,frame:&Buffer,spec:&TextureView)->Self{
        let make=|draw:bool|{
            let p = Self::pipeline(d, draw);
            let mut resources=vec![(17,BindingResource::TextureView(spec))];
            if draw {resources.push((0,frame.as_entire_binding()));}
            let b=group(d,&p.get_bind_group_layout(0),resources);
            (p,b)
        };
        Self{raster:mesh.map(|m|(m,make(true))),blend:make(false)}
    }
    fn attachment(view:&TextureView)->Option<RenderPassColorAttachment<'_>>{
        Some(RenderPassColorAttachment{view,resolve_target:None,depth_slice:None,
            ops:Operations{load:LoadOp::Load,store:StoreOp::Store}})
    }
    pub(super) fn record(&self,e:&mut CommandEncoder,gb:&TextureView,motion:&TextureView,depth:&TextureView){
        let Some((mesh,draw))=&self.raster else{return};
        let mut p=e.begin_render_pass(&RenderPassDescriptor{
            label:Some("Studio scenery visibility"),
            color_attachments:&[Self::attachment(gb),Self::attachment(motion)],
            depth_stencil_attachment:Some(RenderPassDepthStencilAttachment{view:depth,
                depth_ops:Some(Operations{load:LoadOp::Load,store:StoreOp::Store}),stencil_ops:None}),
            ..Default::default()
        });
        p.set_pipeline(&draw.0);
        p.set_bind_group(0,&draw.1,&[]);
        let mut offset=0;
        for &(base,n) in &mesh.spans {
            let end=offset+u64::from(n)*36;
            p.set_vertex_buffer(0,mesh.vertices.slice(offset..end));
            p.draw(0..3*n,base..base+1);
            offset=end;
        }
    }
    pub(super) fn cover(&self,e:&mut CommandEncoder,lit:&TextureView){
        let mut p=e.begin_render_pass(&RenderPassDescriptor{label:Some("Studio scenery before transparency"),
            color_attachments:&[Self::attachment(lit)],..Default::default()});
        p.set_pipeline(&self.blend.0);
        p.set_bind_group(0,&self.blend.1,&[]);
        p.draw(0..3,0..1);
    }
}
