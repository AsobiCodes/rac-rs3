//! One C3 dispatch, with a workgroup-local raw grid and its one-tile halo.
//! Keep the original two-dispatch path on unsupported devices or shaders.
use crate::viewer::registry;
use wgpu::{BindGroupEntry, BindingResource, BindingType, Device, TextureView};

const LABEL: &str = "sun tiles joined";
const SIDE: u32 = 32;
const WGSL: &str = include_str!("join.wgsl");

pub(super) struct Joined {
	pipe: wgpu::ComputePipeline,
	bind: wgpu::BindGroup,
}

impl Joined {
	pub(super) fn new(device: &Device, map: &TextureView, out: &TextureView) -> Option<Self> {
		if !(crate::devtune::f32("sun_tile_join", 0.) > 0.5) || std::env::var_os("RAC_WGSL_DIR").is_some() {
			return None;
		}
		let l = device.limits();
		// Avoid partial gather footprints and partial output workgroups.
		// Only the drawn corner can vary, never the physical map dimensions.
		if super::TILE != 4 || super::super::RES != 2048
			|| map.texture().width() != 2048 || map.texture().height() != 2048
			|| out.texture().width() != 512 || out.texture().height() != 512
			|| l.max_compute_workgroup_size_x < 16 || l.max_compute_workgroup_size_y < 16
			|| l.max_compute_invocations_per_workgroup < 256 || l.max_compute_workgroup_storage_size < 34*34*8
		{
			return None;
		}
		let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
		let joined = Self::build(device, map, out);
		if let Some(error) = pollster::block_on(scope.pop()) {
			eprintln!("sun tiles joined: falling back to separate passes ({error})");
			return None;
		}
		Some(joined)
	}

	fn build(device: &Device, map: &TextureView, out: &TextureView) -> Self {
		let label = Some(LABEL);
		let module = registry::shader(device, wgpu::ShaderModuleDescriptor {
			label, source: wgpu::ShaderSource::Wgsl(crate::devtune::wgsl(LABEL, WGSL.into())),
		});
		let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
			binding, ty, visibility: wgpu::ShaderStages::COMPUTE, count: None,
		};
		let view_dimension = wgpu::TextureViewDimension::D2Array;
		let layout = registry::group(device, &wgpu::BindGroupLayoutDescriptor {
			label, entries: &[
				entry(0, BindingType::Texture { sample_type: wgpu::TextureSampleType::Depth, view_dimension, multisampled: false }),
				entry(1, BindingType::Sampler(wgpu::SamplerBindingType::NonFiltering)),
				entry(2, BindingType::StorageTexture { access: wgpu::StorageTextureAccess::WriteOnly,
					format: wgpu::TextureFormat::Rg32Float, view_dimension }),
			],
		});
		let pipeline_layout = registry::layout(device, &wgpu::PipelineLayoutDescriptor {
			label, bind_group_layouts: &[Some(&layout)], immediate_size: 0,
		});
		let pipe = registry::compute(device, &wgpu::ComputePipelineDescriptor {
			label, layout: Some(&pipeline_layout), module: &module, entry_point: Some("cs_tile_join"),
			compilation_options: Default::default(), cache: None,
		});
		let nearest = device.create_sampler(&wgpu::SamplerDescriptor { label, ..Default::default() });
		let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
			label, layout: &layout, entries: &[
				BindGroupEntry { binding: 0, resource: BindingResource::TextureView(map) },
				BindGroupEntry { binding: 1, resource: BindingResource::Sampler(&nearest) },
				BindGroupEntry { binding: 2, resource: BindingResource::TextureView(out) },
			],
		});
		Self { pipe, bind }
	}

	pub(super) fn encode(&self, pass: &mut wgpu::ComputePass<'_>, grow_n: u32, cascades: u32) {
		let groups = grow_n.div_ceil(SIDE);
		pass.set_pipeline(&self.pipe);
		pass.set_bind_group(0, &self.bind, &[]);
		pass.dispatch_workgroups(groups, groups, cascades);
	}
}
