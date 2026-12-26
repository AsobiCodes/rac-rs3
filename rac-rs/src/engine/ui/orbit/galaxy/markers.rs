//! Short-range, depth-resolved chart markers. All transforms and textures belong to the supplied asset.
use crate::fmv::present::QueueWrites;
use wgpu::util::DeviceExt;
use wgpu::*;

const SLOTS: usize = 3;
#[derive(Clone, Copy, Debug)]
pub struct Model {
	pub data: &'static [u8],
	pub slot: usize,
	pub yaw: f32,
	pub pitch: f32,
	pub scale: f32,
	pub sweep: f32,
}
struct Geometry {
	id: usize,
	vertices: Buffer,
	indices: Buffer,
	count: u32,
	camera: Buffer,
	material: BindGroup,
}
impl Geometry {
	fn new(d: &Device, q: &dyn QueueWrites, p: &RenderPipeline, data: &'static [u8]) -> Self {
		let count = |i| u32::from_le_bytes(data[i..i + 4].try_into().unwrap());
		let first = 12 + 28 * count(0) as usize;
		let last = first + 4 * count(4) as usize;
		let create = |bytes: &[u8], usage| {
			d.create_buffer_init(&util::BufferInitDescriptor {
				label: None,
				usage,
				contents: bytes,
			})
		};
		let vertices = create(&data[12..first], BufferUsages::VERTEX);
		let indices = create(&data[first..last], BufferUsages::INDEX);
		let camera = create(&[0; 32], BufferUsages::UNIFORM | BufferUsages::COPY_DST);
		let size = Extent3d {
			width: 128,
			height: 128,
			depth_or_array_layers: count(8),
		};
		let maps = d.create_texture(&TextureDescriptor {
			label: Some("Chart surface layers"),
			size,
			mip_level_count: 1,
			sample_count: 1,
			dimension: TextureDimension::D2,
			format: TextureFormat::Rgba8Unorm,
			usage: TextureUsages::COPY_DST | TextureUsages::TEXTURE_BINDING,
			view_formats: &[],
		});
		q.write_texture(
			maps.as_image_copy(),
			&data[last..],
			TexelCopyBufferLayout {
				offset: 0,
				bytes_per_row: Some(512),
				rows_per_image: Some(128),
			},
			size,
		);
		let sampler = d.create_sampler(&SamplerDescriptor {
			address_mode_u: AddressMode::Repeat,
			address_mode_v: AddressMode::Repeat,
			mag_filter: FilterMode::Linear,
			min_filter: FilterMode::Linear,
			..Default::default()
		});
		let material = d.create_bind_group(&BindGroupDescriptor {
			label: Some("Chart surface"),
			layout: &p.get_bind_group_layout(0),
			entries: &[
				BindGroupEntry {
					binding: 0,
					resource: camera.as_entire_binding(),
				},
				BindGroupEntry {
					binding: 1,
					resource: BindingResource::TextureView(&maps.create_view(&Default::default())),
				},
				BindGroupEntry {
					binding: 2,
					resource: BindingResource::Sampler(&sampler),
				},
			],
		});
		Self {
			id: data.as_ptr() as usize,
			vertices,
			indices,
			count: count(4),
			camera,
			material,
		}
	}
}
pub struct Gallery {
	pub result: Texture,
	color: TextureView,
	depth: TextureView,
	pipeline: RenderPipeline,
	models: [Option<Geometry>; SLOTS],
	edge: u32,
	last: Option<(f32, u32)>,
}
impl Gallery {
	pub fn new(d: &Device, edge: u32) -> Self {
		let color_format = TextureFormat::Rgba8Unorm;
		let depth_format = TextureFormat::Depth24Plus;
		let image = |format, sample_count, usage| {
			d.create_texture(&TextureDescriptor {
				label: Some("Chart turntables"),
				size: Extent3d {
					width: edge * SLOTS as u32,
					height: edge,
					depth_or_array_layers: 1,
				},
				dimension: TextureDimension::D2,
				format,
				sample_count,
				mip_level_count: 1,
				usage,
				view_formats: &[],
			})
		};
		let result = image(
			color_format,
			1,
			TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_SRC,
		);
		let color = image(color_format, 4, TextureUsages::RENDER_ATTACHMENT).create_view(&Default::default());
		let depth = image(depth_format, 4, TextureUsages::RENDER_ATTACHMENT).create_view(&Default::default());
		let module = crate::viewer::registry::shader(&d, ShaderModuleDescriptor {
			label: Some("Chart detail"),
			source: ShaderSource::Wgsl(include_str!("marker.wgsl").into()),
		});
		let pipeline = crate::viewer::registry::render(&d, &RenderPipelineDescriptor {
			label: Some("Chart marker"),
			layout: None,
			vertex: VertexState {
				module: &module,
				entry_point: Some("vertex"),
				compilation_options: Default::default(),
				buffers: &[Some(VertexBufferLayout {
					array_stride: 28,
					step_mode: VertexStepMode::Vertex,
					attributes: &vertex_attr_array![0=>Float32x3,1=>Snorm8x4,2=>Uint8x4,3=>Float32x2],
				})],
			},
			fragment: Some(FragmentState {
				module: &module,
				entry_point: Some("shade"),
				compilation_options: Default::default(),
				targets: &[Some(ColorTargetState {
					format: color_format,
					blend: None,
					write_mask: ColorWrites::ALL,
				})],
			}),
			depth_stencil: Some(DepthStencilState {
				format: depth_format,
				depth_write_enabled: Some(true),
				depth_compare: Some(CompareFunction::LessEqual),
				stencil: Default::default(),
				bias: Default::default(),
			}),
			primitive: Default::default(),
			multisample: MultisampleState {
				count: 4,
				..Default::default()
			},
			multiview_mask: None,
			cache: None,
		});
		Self {
			result,
			color,
			depth,
			pipeline,
			models: Default::default(),
			edge,
			last: None,
		}
	}
	pub fn draw(&mut self, d: &Device, q: &dyn QueueWrites, enc: &mut CommandEncoder, items: &[Model], t: f32, finish: bool, radius: f32) {
		if items.is_empty() {
			return;
		}
		// Motion is continuous, but tiny satellites need no geometry pass until a
		// vertex can move a fraction of a display pixel. The rings still update every frame.
		let phase = (t * 0.39).sin();
		let mask = items.iter().fold(0u32, |mask, m| mask | (1 << m.slot));
		let sweep = items.iter().map(|m| m.sweep.abs()).fold(0_f32, f32::max);
		if finish
			&& self
				.last
				.is_some_and(|(prev, slots)| slots == mask && (phase - prev).abs() * sweep * radius < 0.20)
		{
			return;
		}
		self.last = finish.then_some((phase, mask));
		let mut draw = [false; SLOTS];
		for m in items {
			if draw[m.slot] {
				continue;
			}
			draw[m.slot] = true;
			let hit = &mut self.models[m.slot];
			if hit.as_ref().is_none_or(|v| v.id != m.data.as_ptr() as usize) {
				*hit = Some(Geometry::new(d, q, &self.pipeline, m.data));
			}
			let angle = m.yaw + m.sweep * phase;
			let data = [angle, m.pitch, m.scale, finish as u8 as f32, -0.47, 0.84, -0.59, 0.];
			q.write_buffer(&hit.as_ref().unwrap().camera, 0, bytemuck::cast_slice(&data));
		}
		let resolve = self.result.create_view(&Default::default());
		let mut pass = enc.begin_render_pass(&RenderPassDescriptor {
			label: Some("Chart marker layer"),
			color_attachments: &[Some(RenderPassColorAttachment {
				view: &self.color,
				depth_slice: None,
				resolve_target: Some(&resolve),
				ops: Operations {
					load: LoadOp::Clear(Color::TRANSPARENT),
					store: StoreOp::Discard,
				},
			})],
			depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
				view: &self.depth,
				depth_ops: Some(Operations {
					load: LoadOp::Clear(1.),
					store: StoreOp::Discard,
				}),
				stencil_ops: None,
			}),
			..Default::default()
		});
		let side = self.edge as f32;
		pass.set_pipeline(&self.pipeline);
		for (i, present) in draw.into_iter().enumerate() {
			if !present {
				continue;
			}
			let m = self.models[i].as_ref().unwrap();
			pass.set_viewport(side * i as f32, 0., side, side, 0., 1.);
			pass.set_scissor_rect(self.edge * i as u32, 0, self.edge, self.edge);
			pass.set_bind_group(0, &m.material, &[]);
			pass.set_vertex_buffer(0, m.vertices.slice(..));
			pass.set_index_buffer(m.indices.slice(..), IndexFormat::Uint32);
			pass.draw_indexed(0..m.count, 0, 0..1);
		}
	}
}
