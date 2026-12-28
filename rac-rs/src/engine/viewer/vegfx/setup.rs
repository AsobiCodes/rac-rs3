//! Vegetation pipelines and live frame bindings.
use super::*;
mod air;
mod lighting;

impl VegFx {
	pub(in crate::viewer) fn new(device: &wgpu::Device, ulayout: &wgpu::BindGroupLayout, tex_layout: &wgpu::BindGroupLayout, format: wgpu::TextureFormat, depth_format: wgpu::TextureFormat) -> VegFx {
		let mut src = crate::viewer::studio::veg_source(device, crate::viewer::texfilter::frag_w_fix(pipes::source_with(crate::viewer::volfog::soft::early(device))));
		let capture = capture::Capture::new();
		if capture.is_none() {
			air::adapt(&mut src);
			lighting::adapt(&mut src, crate::viewer::volfog::soft::early(device));
		}
        let motion = if capture.is_some() { None } else { motion::Motion::new(device, &mut src) };
        let occlusion = if motion.is_some() || capture.is_some() {None} else {occlusion::Occlusion::new(device)};
        let uniform_bytes = touch_grid::uniform_size(&src);
        let shader = crate::viewer::flitquad::Modules::new(device, "veg", src); // [PC] plain + fire module (flitquad.rs)
		let mut entries = vec![wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::VERTEX_FRAGMENT, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None }, burnmap::BurnTex::layout_entry()];
        if motion.as_ref().is_some_and(|m| !m.instances) {entries.push(motion::Motion::layout());}
        let vlayout = crate::viewer::registry::group(&device, &wgpu::BindGroupLayoutDescriptor {
			label: Some("veg"),
			entries: &entries,
		});
		let empty = crate::viewer::registry::group(&device, &wgpu::BindGroupLayoutDescriptor { label: Some("veg empty"), entries: &[] });
		let layout = crate::viewer::registry::layout(&device, &wgpu::PipelineLayoutDescriptor { label: Some("veg"), bind_group_layouts: &[Some(ulayout), Some(tex_layout), Some(&empty), Some(&vlayout)], immediate_size: 0 });
		let pipes = pipes::pipes(device, layout, shader, format, depth_format, motion.as_ref().is_some_and(|m|m.blades), motion.as_ref().is_some_and(|m|m.instances));
		let ubuf = device.create_buffer(&wgpu::BufferDescriptor { label: Some("veg uniforms"), size: uniform_bytes, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
		let burntex = burnmap::BurnTex::new(device);
		let mut entries = vec![wgpu::BindGroupEntry { binding: 0, resource: ubuf.as_entire_binding() }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&burntex.view) }];
        if let Some(m) = motion.as_ref().filter(|m| !m.instances) {
            entries.push(wgpu::BindGroupEntry {binding: 2, resource: m.data.as_entire_binding()});
        }
        let ubind = device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("veg"), layout: &vlayout, entries: &entries });
		VegFx { occlusion, motion, capture, pipes, ubuf, ubind, burntex, start: std::time::Instant::now(), plan: None, src: None, job: None, draws: Vec::new(), trail: Vec::new(), hero: None, objs: Vec::new() }
	}
}
