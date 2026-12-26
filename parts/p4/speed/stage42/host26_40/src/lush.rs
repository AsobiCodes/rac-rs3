//! Captured foliage. Instance order, vertex/index data and model subs are host-owned.
use super::*;
use wgpu::util::DeviceExt;
pub(super) struct Lush {
    vertices: Buffer, instances: Buffer, indices: Buffer,
    pipelines: Vec<RenderPipeline>, draws:Vec<([u32;6],BindGroup)>
}
impl Lush {
    pub(super) fn programs(d:&Device)->Vec<RenderPipeline> {
        let source = crate::programs::shader(d, ShaderModuleDescriptor{label:Some("host vegetation"),source:ShaderSource::Wgsl(include_str!("../lush.wgsl").into())});
        let pipelines:Vec<_>=["vs_veg_blade","vs_veg_mesh","vs_veg_leaf"].iter().enumerate().map(|(i,entry)|{
            crate::programs::render(d, &RenderPipelineDescriptor{
                label:Some("Lush"),layout:None,
                vertex:VertexState{module:&source,entry_point:Some(entry),compilation_options:Default::default(),
                 buffers:&[Some(VertexBufferLayout{array_stride:52,step_mode:VertexStepMode::Vertex,
                    attributes:&vertex_attr_array![0=>Float32x3,1=>Float32x2,2=>Float32x2,3=>Float32x4,4=>Float32x2]}),
                 Some(VertexBufferLayout{array_stride:64,step_mode:VertexStepMode::Instance,
                    attributes:&vertex_attr_array![5=>Float32x4,6=>Float32x4,7=>Float32x4,8=>Float32x4]})]},
                fragment:Some(FragmentState{module:&source,entry_point:Some(if i==0{"fs_blade"}else{"fs_mesh"}),compilation_options:Default::default(),
                    targets:&[Some(ColorTargetState{format:TextureFormat::Rgba16Float,blend:None,write_mask:ColorWrites::ALL})]}),
                depth_stencil:Some(DepthStencilState{format:TextureFormat::Depth32Float,depth_write_enabled:Some(true),depth_compare:Some(CompareFunction::Greater),
                    stencil:Default::default(),bias:Default::default()}),
                primitive:Default::default(),multisample:Default::default(),multiview_mask:None,cache:None
            })
        }).collect();
        pipelines
    }

    pub fn new(d:&Device,q:&Queue,data:&Data,camera:&Buffer,sun:&TextureView,sampler:&Sampler,lights:&Buffer)->Option<Self>{
        let records = data.get("veg.draw")?;
        let buffer=|k:&str,usage|d.create_buffer_init(&util::BufferInitDescriptor{label:Some(k),contents:&data[k],usage});
        let vertices=buffer("veg.v",BufferUsages::VERTEX);
        let instances=buffer("veg.i",BufferUsages::VERTEX);
        let indices=buffer("veg.f",BufferUsages::INDEX);
        let uniform=buffer("veg.u",BufferUsages::UNIFORM);
        let pipelines = Self::programs(d);
        let image=|bytes:&[u8],w,h|d.create_texture_with_data(q,&TextureDescriptor{label:Some("host image"),
            size:Extent3d{width:w,height:h,depth_or_array_layers:1},mip_level_count:1,sample_count:1,dimension:TextureDimension::D2,
            format:TextureFormat::Rgba8Unorm,usage:TextureUsages::TEXTURE_BINDING,view_formats:&[]},util::TextureDataOrder::LayerMajor,bytes).create_view(&Default::default());
        let cold=image(&[0;4],1,1);
        let mut draws=vec![];
        let mut views=BTreeMap::new();
        for row in bytemuck::cast_slice::<u8,[u32;6]>(records){
            let [kind,first,n,start,count,id]=*row;
            assert!(4*(start+count)as u64<=indices.size()&&64*(first+n)as u64<=instances.size());
            let mut list=vec![(0,camera.as_entire_binding()),(1,uniform.as_entire_binding()),(3,BindingResource::TextureView(sun)),(6,lights.as_entire_binding())];
            if kind!=2 {list.push((2,BindingResource::TextureView(&cold)));}
            if kind!=0{
                let view=views.entry(id).or_insert_with(||{
                    let bytes=&data[&format!("veg.image{id}")];
                    let dims:&[u32]=bytemuck::cast_slice(&bytes[..8]);
                    image(&bytes[8..],dims[0],dims[1])
                });
                list.extend([(4,BindingResource::TextureView(view)),(5,BindingResource::Sampler(sampler))]);
            }
            draws.push((*row,group(d,&pipelines[kind as usize].get_bind_group_layout(0),list)));
        }
        Some(Self{vertices,instances,indices,pipelines,draws})
    }
    pub fn record(&self,e:&mut CommandEncoder,out:&TextureView,depth:&TextureView){
        let keep=Some(Operations{load:LoadOp::Load,store:StoreOp::Store});
        let mut p=e.begin_render_pass(&RenderPassDescriptor{label:Some("captured Lush"),
            color_attachments:&[Some(RenderPassColorAttachment{view:out,depth_slice:None,resolve_target:None,ops:Operations{load:LoadOp::Load,store:StoreOp::Store}})],
            depth_stencil_attachment:Some(RenderPassDepthStencilAttachment{view:depth,depth_ops:keep,stencil_ops:None}),..Default::default()});
        p.set_vertex_buffer(0,self.vertices.slice(..));p.set_vertex_buffer(1,self.instances.slice(..));p.set_index_buffer(self.indices.slice(..),IndexFormat::Uint32);
        for (&[kind,first,n,start,count,_],b) in self.draws.iter().map(|(a,b)|(a,b)){
            p.set_pipeline(&self.pipelines[kind as usize]);p.set_bind_group(0,b,&[]);p.draw_indexed(start..start+count,0,first..first+n);
        }
    }
}