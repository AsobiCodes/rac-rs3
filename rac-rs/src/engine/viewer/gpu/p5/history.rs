//! Previous depth is advisory, limited to static views. The caller bypasses
//! culling after any matrix change. No visibility decision is CPU read back.
pub(super) struct Tiles {
    pub data:wgpu::Buffer,
    reduce:Option<wgpu::ComputePipeline>,
}
impl Tiles {
    pub fn new(device:&wgpu::Device)->Self {
        let data=device.create_buffer(&wgpu::BufferDescriptor{
            label:Some("layer history"),size:160*90*4,usage:wgpu::BufferUsages::STORAGE,mapped_at_creation:false});
        let reduce=(crate::devtune::f32("scene_occlusion",0.)>0.5 && crate::viewer::scene_msaa::msaa()==4).then(||{
            let module=crate::viewer::registry::shader(&device, wgpu::include_wgsl!("history.wgsl"));
            crate::viewer::registry::compute(&device, &wgpu::ComputePipelineDescriptor{
                label:Some("layer history"),layout:None,module:&module,entry_point:Some("history_main"),
                compilation_options:Default::default(),cache:None})
        });
        Self{data,reduce}
    }
    pub fn record(&self,dev:&wgpu::Device,enc:&mut wgpu::CommandEncoder,depth:&wgpu::TextureView)->bool {
        let Some(p)=&self.reduce else{return false};
        let tex=depth.texture();
        if tex.width()!=2560 || tex.height()!=1440 || tex.sample_count()!=4 ||
            !tex.usage().contains(wgpu::TextureUsages::TEXTURE_BINDING){return false;}
        let view=tex.create_view(&wgpu::TextureViewDescriptor{aspect:wgpu::TextureAspect::DepthOnly,..Default::default()});
        let bind=dev.create_bind_group(&wgpu::BindGroupDescriptor{label:Some("layer previous depth"),layout:&p.get_bind_group_layout(0),
            entries:&[wgpu::BindGroupEntry{binding:0,resource:wgpu::BindingResource::TextureView(&view)},
                wgpu::BindGroupEntry{binding:1,resource:self.data.as_entire_binding()}]});
        let mut pass=enc.begin_compute_pass(&wgpu::ComputePassDescriptor{label:Some("layer depth tiles"),
            timestamp_writes:crate::viewer::passtime::cw("layer depth tiles")});
        pass.set_pipeline(p);
        pass.set_bind_group(0,&bind,&[]);
        pass.dispatch_workgroups(160,90,1);
        true
    }
}
