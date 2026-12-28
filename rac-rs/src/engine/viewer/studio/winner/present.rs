//! Bind the winner colour and depth to the regular opaque pass. No copy
//! of the HUD, swap chain, window or input loop.
use wgpu::{Device,TextureFormat as F,ShaderStages as St,TextureSampleType as Sample};
pub(super) struct Present {
    pipe:wgpu::RenderPipeline,pre:wgpu::RenderPipeline,pub(super) plane:wgpu::Buffer,group:wgpu::BindGroup,pub(super) key:(F,F,u32,u32,u32)
}
impl Present {
    pub fn new(d:&Device,r:&scene_winner::Renderer,key:(F,F,u32,u32,u32),display:bool,response:&super::response::Response)->Self {
        let (layout,pipe,pre)=programs(d,key);
        use wgpu::util::DeviceExt;
        let mut data=[[0f32;4];8];
        data[0]=[if display {0.}else{1.},r.size().0 as f32/key.3 as f32,if key.0.is_srgb(){1.}else{0.},r.size().1 as f32/key.4 as f32];
        data[1..5].copy_from_slice(&response.0);
        let plane=d.create_buffer_init(&wgpu::util::BufferInitDescriptor{label:Some("winner transfer"),
            contents:bytemuck::cast_slice(&data),
            usage:wgpu::BufferUsages::UNIFORM|wgpu::BufferUsages::COPY_DST});
        let colour=if display {r.colour.create_view(&Default::default())}else{r.linear.clone()};
        let group=d.create_bind_group(&wgpu::BindGroupDescriptor{label:Some("winner merge"),layout:&layout,entries:&[
            wgpu::BindGroupEntry{binding:0,resource:wgpu::BindingResource::TextureView(&colour)},
            wgpu::BindGroupEntry{binding:1,resource:wgpu::BindingResource::TextureView(&r.depth)},
            wgpu::BindGroupEntry{binding:2,resource:plane.as_entire_binding()}]});
        Self{pipe,pre,plane,group,key}
    }
    /// The z and w rows of the regular passes' matrix of this picture and the exact values of the same planes (present.wgsl `vertex`).
    pub fn planes(&self,q:&wgpu::Queue,m:&[[f32;4];4],near:f32,far:f32){
        let (n,f)=(f64::from(near),f64::from(far));
        let row=|r:usize|[m[0][r],m[1][r],m[2][r],m[3][r]];
        // Reserve clear depth for the sky when it follows the opaque resolve.
        // One float step below 1 also survives conversion to 24-bit UNORM.
        let limit=if crate::viewer::volclouds::join_requested(){f32::from_bits(1f32.to_bits()-1)}else{1.};
        let exact=[(f/(f-n)) as f32,(-n*f/(f-n)) as f32,(n/(f-n)) as f32,limit];
        q.write_buffer(&self.plane,80,bytemuck::cast_slice(&[row(2),row(3),exact]));
    }
    /// The map's response also lays a grey over the scene by distance, without an end: made for the distances of play, where it is thin.
    /// Over the long views of a film it covers a dark ship like a pale film, so there it is left out (`share` 0).
    pub fn air(&self,q:&wgpu::Queue,response:&super::response::Response,share:f32){
        q.write_buffer(&self.plane,64+12,bytemuck::bytes_of(&(response.0[3][3]*share)));
    }
    pub fn prime(&self,pass:&mut wgpu::RenderPass<'_>){
        pass.set_pipeline(&self.pre);
        pass.set_bind_group(0,&self.group,&[]);
        pass.draw(0..3,0..1);
    }
    pub fn draw(&self,pass:&mut wgpu::RenderPass<'_>){
        pass.set_pipeline(&self.pipe);
        pass.set_bind_group(0,&self.group,&[]);
        pass.draw(0..3,0..1);
    }
}

pub(super) fn programs(d:&Device,key:(F,F,u32,u32,u32))->(wgpu::BindGroupLayout,wgpu::RenderPipeline,wgpu::RenderPipeline) {
        let module=crate::viewer::registry::shader(&d, wgpu::include_wgsl!("present.wgsl"));
        let image=|binding,sample_type|wgpu::BindGroupLayoutEntry{
            binding,count:None,visibility:St::FRAGMENT,
            ty:wgpu::BindingType::Texture{sample_type,view_dimension:wgpu::TextureViewDimension::D2,multisampled:false}};
        let layout=crate::viewer::registry::group(&d, &wgpu::BindGroupLayoutDescriptor{
            label:Some("winner output"),entries:&[image(0,Sample::Float{filterable:false}),image(1,Sample::Depth),
                wgpu::BindGroupLayoutEntry{binding:2,count:None,visibility:St::VERTEX_FRAGMENT,ty:wgpu::BindingType::Buffer{
                    ty:wgpu::BufferBindingType::Uniform,has_dynamic_offset:false,min_binding_size:None}}]});
        let interface=crate::viewer::registry::layout(&d, &wgpu::PipelineLayoutDescriptor{
            label:Some("winner merge"),bind_group_layouts:&[Some(&layout)],immediate_size:0});
        let pipeline=|entry:&str,mask:wgpu::ColorWrites| crate::viewer::registry::render(&d, &wgpu::RenderPipelineDescriptor{
            label:Some("winner merge"),layout:Some(&interface),
            vertex:wgpu::VertexState{module:&module,entry_point:Some("vertex"),compilation_options:Default::default(),buffers:&[]},
            fragment:Some(wgpu::FragmentState{module:&module,entry_point:Some(entry),compilation_options:Default::default(),
                targets:&[Some(wgpu::ColorTargetState{format:key.0,blend:None,write_mask:mask})]}),
            primitive:Default::default(),depth_stencil:Some(wgpu::DepthStencilState{
                format:key.1,depth_write_enabled:Some(true),depth_compare:Some(wgpu::CompareFunction::LessEqual),
                stencil:Default::default(),bias:Default::default()}),
            multisample:wgpu::MultisampleState{count:key.2,..Default::default()},multiview_mask:None,cache:None});
        let pipe=pipeline("resolve",wgpu::ColorWrites::ALL);
        let pre=pipeline("prime",wgpu::ColorWrites::empty());
    (layout,pipe,pre)
}
