use super::{Device, F, Layout, View};
use wgpu::{TextureUsages as Use, RenderPassColorAttachment as Colour, LoadOp, StoreOp, Operations};

pub(super) fn formats(d:&Device)->impl Iterator<Item=F> {
    let (n,f)=if crate::viewer::studio::deferred::on(d){(3,F::Rgba16Uint)}else{(2,F::Rgba32Float)};
    std::iter::repeat_n(f,n)
}
pub(super) fn layout(d: &Device) -> Layout {
    let mut entries = formats(d).enumerate().map(|(i,f)| wgpu::BindGroupLayoutEntry {
        binding:i as u32+6, count: None, visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: if f==F::Rgba16Uint {wgpu::TextureSampleType::Uint} else {wgpu::TextureSampleType::Float { filterable:false }},
            view_dimension: wgpu::TextureViewDimension::D2, multisampled: false,
        },
    }).collect::<Vec<_>>();
    if entries.len()==3 {entries.push(wgpu::BindGroupLayoutEntry{
        binding:9,count:None,visibility:wgpu::ShaderStages::FRAGMENT,
        ty:wgpu::BindingType::Texture{sample_type:wgpu::TextureSampleType::Depth,
            view_dimension:wgpu::TextureViewDimension::D2,multisampled:false}
    });}
    crate::viewer::registry::group(&d, &wgpu::BindGroupLayoutDescriptor { label: Some("receiver inputs"), entries: &entries })
}

pub(super) struct Targets {
	pub size: wgpu::Extent3d,
	pub bind: wgpu::BindGroup,
	surfaces: Vec<View>, depth: View, scratch: View,
}

impl Targets {
	pub fn new(d: &Device, layout: &Layout, size: wgpu::Extent3d) -> Self {
		let make = |format| d.create_texture(&wgpu::TextureDescriptor {
			label: Some("receiver target"), size, dimension: wgpu::TextureDimension::D2,
			mip_level_count: 1, sample_count: 1, format, view_formats: &[],
			usage: Use::RENDER_ATTACHMENT | Use::TEXTURE_BINDING,
		}).create_view(&Default::default());
		let surfaces=formats(d).map(make).collect::<Vec<_>>();
		let mut entries=surfaces.iter().enumerate().map(|(i,v)|wgpu::BindGroupEntry{
			binding:i as u32+6,resource:wgpu::BindingResource::TextureView(v)
		}).collect::<Vec<_>>();
		let depth=make(F::Depth32Float);
        if surfaces.len()==3 {entries.push(wgpu::BindGroupEntry{binding:9,resource:wgpu::BindingResource::TextureView(&depth)});}
        let bind=d.create_bind_group(&wgpu::BindGroupDescriptor{label:Some("receiver surfaces"),layout,entries:&entries});
		Self { size, bind, surfaces, depth, scratch: make(F::R8Unorm) }
	}

	pub fn begin<'a>(&self, enc: &'a mut wgpu::CommandEncoder, full: bool) -> wgpu::RenderPass<'a> {
		let name = if full { "receiver light" } else { "receiver visibility" };
		let att = |view| Some(Colour {
			view, depth_slice: None, resolve_target: None,
			ops: Operations { load: LoadOp::Clear(wgpu::Color::TRANSPARENT), store: if full { StoreOp::Discard } else { StoreOp::Store } },
		});
		let surface=self.surfaces.iter().map(&att).collect::<Vec<_>>();
		let scratch = [att(&self.scratch)];
		enc.begin_render_pass(&wgpu::RenderPassDescriptor {
			label: Some(name), color_attachments: if full { &scratch } else { &surface },
			depth_stencil_attachment: (!full).then_some(wgpu::RenderPassDepthStencilAttachment {
				view: &self.depth, depth_ops: Some(Operations { load: LoadOp::Clear(1.), store: StoreOp::Store }), stencil_ops: None,
			}),
			timestamp_writes: crate::viewer::passtime::rw(name), occlusion_query_set: None, multiview_mask: None,
		})
	}
}
