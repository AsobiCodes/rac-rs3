use super::Frame;
use crate::fmv::present::QueueWrites;
use wgpu::*;
pub struct Sky {
	gallery: super::markers::Gallery,
	field: RenderPipeline,
	bodies: RenderPipeline,
	hud: RenderPipeline,
	globals: Buffer,
	bindings: BindGroup,
	/// The galaxy as a body (deep.rs); none = the flat floor.
	deep: Option<super::deep::Deep>,
}
impl Sky {
	pub fn new(d: &Device, q: &dyn QueueWrites, target: &Texture, sheet: &Texture) -> Self {
		let globals = d.create_buffer(&BufferDescriptor {
			label: Some("Chart positions"),
			size: 16 * (3 + 30 * 5),
			usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
			mapped_at_creation: false,
		});
		let image = crate::texpack::png::load(include_bytes!("dust.png")).expect("built-in galaxy");
		let size = Extent3d {
			width: image.w,
			height: image.h,
			depth_or_array_layers: 1,
		};
		let texture = d.create_texture(&TextureDescriptor {
			label: Some("Spiral arms"),
			size,
			mip_level_count: 1,
			sample_count: 1,
			dimension: TextureDimension::D2,
			format: TextureFormat::Rgba8Unorm,
			usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
			view_formats: &[],
		});
		q.write_texture(
			texture.as_image_copy(),
			&image.levels[0],
			TexelCopyBufferLayout {
				offset: 0,
				bytes_per_row: Some(4 * size.width),
				rows_per_image: None,
			},
			size,
		);
		let sampler = d.create_sampler(&SamplerDescriptor {
			mag_filter: FilterMode::Linear,
			min_filter: FilterMode::Linear,
			..Default::default()
		});
        let gallery=super::markers::Gallery::new(d,320);
        let layout=chart_layout(d);
		let floor = texture.create_view(&Default::default());
		let turntables = gallery.result.create_view(&Default::default());
		let ink = sheet.create_view(&Default::default());
		let bound = [
				BindGroupEntry {
					binding: 0,
					resource: globals.as_entire_binding(),
				},
				BindGroupEntry {
					binding: 1,
					resource: BindingResource::TextureView(&floor),
				},
				BindGroupEntry {
					binding: 2,
					resource: BindingResource::Sampler(&sampler),
				},
				BindGroupEntry {
					binding: 4,
					resource: BindingResource::TextureView(&turntables),
				},
				BindGroupEntry {
					binding: 3,
					resource: BindingResource::TextureView(&ink),
				},
		];
		let bindings = d.create_bind_group(&BindGroupDescriptor { label: None, layout: &layout, entries: &bound });
		let deep = super::deep::wanted().then(|| super::deep::Deep::new(d, q, target, &chart_entries(), &bound));
        let [field,bodies,hud]=programs(d,&layout,target.format());
		Self {
			gallery,
			globals,
			bindings,
            field,bodies,hud,
			deep,
		}
	}
	pub fn draw(&mut self, d: &Device, q: &dyn QueueWrites, e: &mut CommandEncoder, t: &Texture, f: &Frame) {
		let unit = (t.width() as f32 / 1280.).min(t.height() as f32 / 720.);
		let radius = f
			.bodies
			.iter()
			.filter(|b| b[4][3] > 0.)
			.map(|b| b[0][2] * unit)
			.fold(1_f32, f32::max);
		self.gallery.draw(d, q, e, &f.models, f.time[0], true, radius);
		// The chosen destination is the last one: its distance parts the stars behind it from those before it.
		let chosen = f.bodies.last().map_or(0., |b| b[0][3]);
		let wh = [t.width() as f32, t.height() as f32, chosen, t.format().is_srgb() as u8 as f32];
		q.write_buffer(&self.globals, 0, bytemuck::cast_slice(&[wh, f.eye, f.time]));
		q.write_buffer(&self.globals, 48, bytemuck::cast_slice(&f.bodies));
		if let Some(deep) = &self.deep {
			deep.march(e);
		}
		let view = t.create_view(&Default::default());
		let mut pass = e.begin_render_pass(&RenderPassDescriptor {
			label: Some("Galactic map"),
			color_attachments: &[Some(RenderPassColorAttachment {
				view: &view,
				depth_slice: None,
				resolve_target: None,
				ops: Operations {
					load: LoadOp::Load,
					store: StoreOp::Store,
				},
			})],
			..Default::default()
		});
		if let Some(deep) = &self.deep {
			deep.draw(&mut pass, f);
			pass.set_bind_group(0, &self.bindings, &[]);
		} else {
			pass.set_bind_group(0, &self.bindings, &[]);
			pass.set_pipeline(&self.field);
			pass.draw(0..3, 0..1);
			pass.set_pipeline(&self.bodies);
			pass.draw(0..6, 0..f.bodies.len() as u32);
		}
		pass.set_pipeline(&self.hud);
		pass.draw(0..3, 0..1);
	}
}

fn programs(d:&Device,layout:&BindGroupLayout,format:TextureFormat)->[RenderPipeline;3] {
		let pipeline_layout = crate::viewer::registry::layout(&d, &PipelineLayoutDescriptor {
			label: None,
			bind_group_layouts: &[Some(layout)],
			immediate_size: 0,
		});
		let module = crate::viewer::registry::shader(&d, ShaderModuleDescriptor {
			label: Some("Orbit star chart"),
			source: ShaderSource::Wgsl(concat!(include_str!("field.wgsl"), "\n", include_str!("bodies.wgsl")).into()),
		});
		let pipeline = |vs, fs| {
			crate::viewer::registry::render(&d, &RenderPipelineDescriptor {
				label: Some(fs),
				layout: Some(&pipeline_layout),
				vertex: VertexState {
					module: &module,
					entry_point: Some(vs),
					buffers: &[],
					compilation_options: Default::default(),
				},
				fragment: Some(FragmentState {
					module: &module,
					entry_point: Some(fs),
					compilation_options: Default::default(),
					targets: &[Some(ColorTargetState {
						format: format,
						blend: Some(BlendState::ALPHA_BLENDING),
						write_mask: ColorWrites::ALL,
					})],
				}),
				depth_stencil: None,
				primitive: Default::default(),
				multisample: Default::default(),
				multiview_mask: None,
				cache: None,
			})
		};
    [pipeline("quad","field"),pipeline("object","shade"),pipeline("quad","hud")]
}

fn chart_layout(d:&Device)->BindGroupLayout {
		crate::viewer::registry::group(&d, &BindGroupLayoutDescriptor { label: None, entries: &chart_entries() })
}

fn chart_entries()->[BindGroupLayoutEntry;5] {
		let tex = BindingType::Texture {
			sample_type: TextureSampleType::Float { filterable: true },
			view_dimension: TextureViewDimension::D2,
			multisampled: false,
		};
		let entry = |binding, ty| BindGroupLayoutEntry {
			binding,
			visibility: ShaderStages::VERTEX_FRAGMENT,
			ty,
			count: None,
		};

		[
				entry(
					0,
					BindingType::Buffer {
						ty: BufferBindingType::Uniform,
						has_dynamic_offset: false,
						min_binding_size: None,
					},
				),
				entry(1, tex),
				entry(2, BindingType::Sampler(SamplerBindingType::Filtering)),
				entry(3, tex),
				entry(4, tex),
		]
}
pub(super) fn boot(d:&Device,f:TextureFormat) {
    let _=programs(d,&chart_layout(d),f);
    let _=super::markers::Gallery::new(d,320);
    super::deep::boot(d,&chart_entries(),f);
}
