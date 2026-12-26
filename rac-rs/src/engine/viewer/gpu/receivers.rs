//! One current-frame visibility raster for studio receivers. Only common lighting
//! moves here. Charts, derivatives, exact colour and MSAA remain on the material path.
use super::{Scene, Vertex};
use wgpu::{Device, TextureFormat as F, TextureView as View, RenderPipeline as Pipeline, BindGroupLayout as Layout};

mod targets;
use targets::Targets;
pub(in crate::viewer) struct Screen {
	world: Pipeline,
	layers: Pipeline,
	props: Pipeline,
	light: Pipeline,
	inputs: Layout,
	targets: Option<Targets>,
}

fn target(format: F) -> Option<wgpu::ColorTargetState> {
	Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })
}

impl Screen {
	pub(super) fn new(dev: &Device, module: &wgpu::ShaderModule, uniforms: &Layout,
		level: &wgpu::PipelineLayout, actors: &wgpu::PipelineLayout) -> Option<Self> {
		if !crate::viewer::studio::receiver::on(dev) { return None; }
		let inputs = targets::layout(dev);
		let lighting = crate::viewer::registry::layout(&dev, &wgpu::PipelineLayoutDescriptor {
			label: Some("receiver lighting"), bind_group_layouts: &[Some(uniforms), Some(&inputs)], immediate_size: 0,
		});
		let attrs = wgpu::vertex_attr_array![0=>Float32x3,1=>Float32x2,2=>Float32x3,3=>Float32x4,4=>Float32x4];
		let mat = wgpu::vertex_attr_array![5=>Float32x4,6=>Float32x4,7=>Float32x4];
		let skin = wgpu::vertex_attr_array![5=>Uint32x2];
		let base = wgpu::VertexBufferLayout {
			array_stride: std::mem::size_of::<Vertex>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &attrs,
		};
		let inst = wgpu::VertexBufferLayout { array_stride: 48, step_mode: wgpu::VertexStepMode::Instance, attributes: &mat };
		let correction = wgpu::VertexBufferLayout { array_stride: 16, step_mode: wgpu::VertexStepMode::Instance, attributes: &wgpu::vertex_attr_array![8=>Float32x4] };
		let joint = wgpu::VertexBufferLayout { array_stride: 8, step_mode: wgpu::VertexStepMode::Vertex, attributes: &skin };
		let cache = crate::viewer::pipewarm::cache();
		let make = |layout: &wgpu::PipelineLayout, vs: &str, buffers: &[Option<wgpu::VertexBufferLayout<'_>>], full: bool| {
			let attachments = targets::formats(dev).map(target).collect::<Vec<_>>();
			let dummy = [target(F::R8Unorm)];
			crate::viewer::registry::render(&dev, &wgpu::RenderPipelineDescriptor {
				label: Some("receiver stage"), layout: Some(layout),
				vertex: wgpu::VertexState { module, entry_point: Some(vs), compilation_options: Default::default(), buffers },
				fragment: Some(wgpu::FragmentState {
					module, entry_point: Some(if full { "rx_light" } else { "rx_cover" }),
					compilation_options: Default::default(), targets: if full { &dummy } else { &attachments },
				}),
				primitive: Default::default(),
				depth_stencil: (!full).then_some(wgpu::DepthStencilState {
					format: F::Depth32Float, depth_write_enabled: Some(true), depth_compare: Some(wgpu::CompareFunction::LessEqual),
					stencil: Default::default(), bias: Default::default(),
				}),
				multisample: Default::default(), multiview_mask: None, cache: cache.as_ref().map(|c| &c.cache),
			})
		};
		Some(Self {
			world: make(level, "vs", &[Some(base.clone())], false),
			layers: make(level, "vs_p5", &[Some(base.clone()), Some(inst), Some(correction)], false),
			props: make(actors, "vs_props", &[Some(base), Some(joint)], false),
			light: make(&lighting, "rx_screen", &[], true), inputs, targets: None,
		})
	}

	#[allow(clippy::too_many_arguments)]
	pub(super) fn encode(&mut self, device: &Device, enc: &mut wgpu::CommandEncoder, uniforms: &wgpu::BindGroup,
		scene: &Scene, skin: &wgpu::BindGroup, size: wgpu::Extent3d, matrix: [[f32;4];4], eye: [f32;3], active: bool,
		out: Option<&wgpu::Buffer>) {
		if !active || size.width > 2560 || size.height > 1440 {
			if let Some(b) = out { enc.clear_buffer(b, 0, None); }
			return;
		}
		let fades=crate::viewer::studio::receiver::fades();
        // Empty frames invalidate the small header without clearing 112 MiB.
        // Submitted alpha and MSAA coverage always remain in the regular pass.
        let mut high=None;
        #[cfg(feature="scene-winner")]
        if fades && scene.props_sj.is_some() && scene.props_shown &&
            scene.props_inst.len()==scene.slot_runs.len() {
            let [mut a,_]=scene.ordered_draws(|id|!scene.tail.is_late(id) && !scene.fully_solid(id)).lists;
            a.retain(|d|d.count>=3072);
            if !a.is_empty(){high=Some(a);}
        }
        if fades && high.is_none(){
            if let Some(b)=out{enc.clear_buffer(b,0,Some(16));}
            return;
        }
        if self.targets.as_ref().is_none_or(|t| t.size != size) {
			self.targets = Some(Targets::new(device, &self.inputs, size));
		}
		let t = self.targets.as_ref().unwrap();
		{
			let mut p = t.begin(enc, false);
			p.set_bind_group(0, uniforms, &[]);
			if !fades {
            p.set_pipeline(&self.world);
			p.set_vertex_buffer(0, scene.world.vbuf.slice(..));
			p.set_index_buffer(scene.world.ibuf.slice(..), wgpu::IndexFormat::Uint32);
			for d in &scene.world.draws {
				p.set_bind_group(1, &scene.bind_groups[d.texture], &[]);
				p.draw_indexed(d.start..d.start+d.count, 0, d.inst..d.inst+1);
			}
			if let Some(layers) = &scene.p5 {
				p.set_pipeline(&self.layers);
				layers.receivers(&mut p, matrix, eye);
			}
			}
            if let Some(sj) = scene.props_sj.as_ref().filter(|_| scene.props_shown) {
				p.set_pipeline(&self.props);
				p.set_bind_group(2, skin, &[]);
				p.set_vertex_buffer(0, scene.props.vbuf.slice(..));
				p.set_vertex_buffer(1, sj.slice(..));
				p.set_index_buffer(scene.props.ibuf.slice(..), wgpu::IndexFormat::Uint32);
				for d in high.unwrap_or_else(||scene.props_live_draws(|s| !scene.tail.is_late(s))) {
					p.set_bind_group(1, &scene.bind_groups[d.texture], &[]);
					let word = scene.slot_words.get(d.texture).copied().unwrap_or(0);
					let inst = d.inst | (word & crate::viewer::metalfx::SURFACE_FLAGS);
					p.draw_indexed(d.start..d.start+d.count, 0, inst..inst+1);
				}
			}
		}
		let mut p = t.begin(enc, true);
		p.set_pipeline(&self.light);
		p.set_bind_group(0, uniforms, &[]);
		p.set_bind_group(1, &t.bind, &[]);
		p.draw(0..3, 0..1);
	}
}
