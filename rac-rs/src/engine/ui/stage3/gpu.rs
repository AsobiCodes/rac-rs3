use super::{Motion, Panel, Style, Subject, View};
use crate::{fmv::present::QueueWrites, level::Texture};
use wgpu::util::DeviceExt;
use wgpu::*;

#[path = "portrait.rs"]
mod portrait;

const DEPTH: TextureFormat = TextureFormat::Depth32Float;
type Params = [[f32; 4]; 15];

/// Premultiplied RGBA foreground from a transparent kit pass or another UI texture.
pub struct PanelContent(BindGroup);

/// One instance per active stage and target format. Drop it on device loss.
/// Resources are private to the page. No change to a scene, HUD or game depth buffer.
struct Layer {
	size: u32,
	color: TextureView,
	depth: TextureView,
	image: BindGroup,
}

pub struct Stage {
	layer: Option<Layer>,
	blur: Option<Layer>,
	resolve: RenderPipeline,
	capture: RenderPipeline,
	format: TextureFormat,
	uniform: Buffer,
	params: BindGroup,
	images: BindGroupLayout,
	repeat: Sampler,
	clamp: Sampler,
	white: BindGroup,
	back: RenderPipeline,
	sheet_pipe: RenderPipeline,
	pub sheet: Option<PanelContent>,
	sparks: RenderPipeline,
	portrait: Option<portrait::Portrait>,
	mesh: RenderPipeline,
	panel: RenderPipeline,
	depth: Option<((u32, u32), TextureView)>,
	planes: Buffer,
}

fn image_group(d: &Device, layout: &BindGroupLayout, sampler: &Sampler, view: &TextureView) -> BindGroup {
	d.create_bind_group(&BindGroupDescriptor {
		label: Some("stage image"),
		layout,
		entries: &[
			BindGroupEntry {
				binding: 0,
				resource: BindingResource::TextureView(view),
			},
			BindGroupEntry {
				binding: 1,
				resource: BindingResource::Sampler(sampler),
			},
		],
	})
}

fn buffer(d: &Device, size: u64, usage: BufferUsages) -> Buffer {
	d.create_buffer(&BufferDescriptor {
		label: Some("stage data"),
		size,
		usage: usage | BufferUsages::COPY_DST,
		mapped_at_creation: false,
	})
}

impl Stage {
	pub fn new(d: &Device, q: &dyn QueueWrites, format: TextureFormat) -> Self {
		let entry = |binding, ty| BindGroupLayoutEntry {
			binding,
			ty,
			visibility: ShaderStages::VERTEX_FRAGMENT,
			count: None,
		};
		let globals = crate::viewer::registry::group(&d, &BindGroupLayoutDescriptor {
			label: Some("stage frame"),
			entries: &[entry(
				0,
				BindingType::Buffer {
					ty: BufferBindingType::Uniform,
					has_dynamic_offset: false,
					min_binding_size: None,
				},
			)],
		});
		let images = crate::viewer::registry::group(&d, &BindGroupLayoutDescriptor {
			label: Some("stage materials"),
			entries: &[
				entry(
					0,
					BindingType::Texture {
						sample_type: TextureSampleType::Float { filterable: true },
						view_dimension: TextureViewDimension::D2,
						multisampled: false,
					},
				),
				entry(1, BindingType::Sampler(SamplerBindingType::Filtering)),
			],
		});
		let sampler = |mode| {
			d.create_sampler(&SamplerDescriptor {
				address_mode_u: mode,
				address_mode_v: mode,
				mag_filter: FilterMode::Linear,
				min_filter: FilterMode::Linear,
				..Default::default()
			})
		};
		let repeat = sampler(AddressMode::Repeat);
		let clamp = sampler(AddressMode::ClampToEdge);
		let fallback = d.create_texture(&desc(
			1,
			1,
			TextureFormat::Rgba8Unorm,
			TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
		));
		q.write_texture(
			fallback.as_image_copy(),
			&[255; 4],
			TexelCopyBufferLayout::default(),
			fallback.size(),
		);
		let white = image_group(d, &images, &clamp, &fallback.create_view(&Default::default()));
		let uniform = d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
			label: Some("stage parameters"),
			contents: &[0; size_of::<Params>()],
			usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
		});
		let params = d.create_bind_group(&BindGroupDescriptor {
			label: Some("stage frame"),
			layout: &globals,
			entries: &[BindGroupEntry {
				binding: 0,
				resource: uniform.as_entire_binding(),
			}],
		});
		let layout = crate::viewer::registry::layout(&d, &PipelineLayoutDescriptor {
			label: Some("stage"),
			bind_group_layouts: &[Some(&globals), Some(&images)],
			immediate_size: 0,
		});
		let groom = crate::portrait::enabled();
		let extra = if groom { include_str!("portrait.wgsl") } else { "" };
		let shader = crate::viewer::registry::shader(&d, ShaderModuleDescriptor {
			label: Some("stage"),
			source: ShaderSource::Wgsl([include_str!("stage.wgsl"), &crate::viewer::liquid::source(), extra].concat().into()),
		});
		let pipe = |vs, fs, buffers: &[Option<VertexBufferLayout>], depth| {
			crate::viewer::registry::render(&d, &RenderPipelineDescriptor {
				label: Some(vs),
				layout: Some(&layout),
				vertex: VertexState {
					module: &shader,
					entry_point: Some(vs),
					buffers,
					compilation_options: Default::default(),
				},
				fragment: Some(FragmentState {
					module: &shader,
					entry_point: Some(fs),
					compilation_options: Default::default(),
					targets: &[Some(ColorTargetState {
						format,
						blend: Some(BlendState::ALPHA_BLENDING),
						write_mask: ColorWrites::ALL,
					})],
				}),
				primitive: PrimitiveState {
					topology: if vs == "portrait_vs" { PrimitiveTopology::TriangleStrip } else { PrimitiveTopology::TriangleList },
					..Default::default()
				},
				depth_stencil: Some(DepthStencilState {
					format: DEPTH,
					depth_write_enabled: Some(depth),
					depth_compare: Some(if depth { CompareFunction::Less } else { CompareFunction::Always }),
					stencil: Default::default(),
					bias: Default::default(),
				}),
				multisample: Default::default(),
				multiview_mask: None,
				cache: None,
			})
		};
		let geom = VertexBufferLayout {
			array_stride: 48,
			step_mode: VertexStepMode::Vertex,
			attributes: &vertex_attr_array![0=>Float32x3,1=>Float32x3,2=>Float32x2,3=>Float32x4],
		};
		let plane = VertexBufferLayout {
			array_stride: 32,
			step_mode: VertexStepMode::Instance,
			attributes: &vertex_attr_array![0=>Float32x4,1=>Float32x4],
		};
		Self {
			format,
			uniform,
			params,
			images,
			repeat,
			clamp,
			white,
			layer: None,
			blur: None,
			resolve: pipe("background", "resolve", &[], false),
			capture: pipe("background", "capture", &[], false),
			back: pipe("background", "floor_light", &[], false),
			sheet_pipe: pipe("background", "sheet", &[], false),
			sheet: None,
			sparks: pipe("particle", "dust", &[], false),
			portrait: groom.then(|| portrait::Portrait::new(pipe("portrait_vs", "portrait_fs", &portrait::LAYOUTS, true))),
			mesh: pipe("model", "lit", &[Some(geom)], true),
			panel: pipe("plane", "hologram", &[Some(plane)], false),
			depth: None,
			planes: buffer(d, 128, BufferUsages::VERTEX),
		}
	}

	fn layer(&self, d: &Device, size: u32) -> Layer {
		let c = d.create_texture(&desc(
			size,
			size,
			self.format,
			TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
		));
		let z = d.create_texture(&desc(size, size, DEPTH, TextureUsages::RENDER_ATTACHMENT));
		let color = c.create_view(&Default::default());
		let image = image_group(d, &self.images, &self.clamp, &color);
		Layer {
			size,
			color,
			depth: z.create_view(&Default::default()),
			image,
		}
	}

	fn prepare(
		&mut self,
		q: &dyn QueueWrites,
		d: &Device,
		enc: &mut CommandEncoder,
		t: &wgpu::Texture,
		radius: f32,
		subject: Option<&Subject>,
		mode: f32,
	) -> bool {
		let photo = mode != 2. && mode != 3. && t.usage().contains(TextureUsages::TEXTURE_BINDING);
		if photo {
			let res = if mode == 4. { 768 } else { 128 };
			if self.blur.as_ref().is_none_or(|b| b.size != res) {
				self.blur = Some(self.layer(d, res));
			}
			let input = image_group(d, &self.images, &self.clamp, &t.create_view(&Default::default()));
			let mut pass = offscreen(enc, self.blur.as_ref().unwrap());
			pass.set_pipeline(&self.capture);
			pass.set_bind_group(0, &self.params, &[]);
			pass.set_bind_group(1, &input, &[]);
			pass.draw(0..3, 0..1);
		}
		if let Some(model) = subject {
			let size = ((radius * 5.2).ceil() as u32)
				.max(64)
				.min(d.limits().max_texture_dimension_2d.min(3328));
			if self.layer.as_ref().is_none_or(|a| a.size != size) {
				self.layer = Some(self.layer(d, size));
			}
			let mut pass = offscreen(enc, self.layer.as_ref().unwrap());
			pass.set_pipeline(&self.mesh);
			pass.set_bind_group(0, &self.params, &[]);
			model.draw(&mut pass, &self.white);
			if let Some(groom) = &self.portrait {
				groom.draw(d, q, &mut pass, model);
			}
		}
		photo
	}

	pub fn content(&self, d: &Device, view: &TextureView) -> PanelContent {
		PanelContent(image_group(d, &self.images, &self.clamp, view))
	}

	pub(super) fn upload_page(&self, d: &Device, q: &dyn QueueWrites, src: &Texture) -> Option<BindGroup> {
		let max = d.limits().max_texture_dimension_2d as usize;
		if !(1..=max).contains(&src.w) || !(1..=max).contains(&src.h) || src.w * src.h != src.rgba.len() {
			return None;
		}
		let (w, h) = (src.w as u32, src.h as u32);
		let tex = d.create_texture(&desc(
			w,
			h,
			TextureFormat::Rgba8Unorm,
			TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
		));
		q.write_texture(
			tex.as_image_copy(),
			bytemuck::cast_slice(&src.rgba),
			TexelCopyBufferLayout {
				offset: 0,
				bytes_per_row: Some(w * 4),
				rows_per_image: None,
			},
			tex.size(),
		);
		Some(image_group(d, &self.images, &self.repeat, &tex.create_view(&Default::default())))
	}

	/// Encode once per submitted frame. The host can composite ordinary kit prims on top.
	/// A zero-sized or offscreen page is a no-op, and resizing only replaces private depth.
	pub fn draw(
		&mut self,
		d: &Device,
		q: &dyn QueueWrites,
		enc: &mut CommandEncoder,
		target: &wgpu::Texture,
		view: View,
		m: &Motion,
		style: &Style,
		subject: Option<&Subject>,
		panels: &[Panel<'_>],
	) -> bool {
		let (w, h) = (target.width(), target.height());
		let c = view.clip;
		let (x, y) = (c.x.max(0.).floor() as u32, c.y.max(0.).floor() as u32);
		let (end_x, end_y) = (w.min(c.right().ceil() as u32), h.min(c.bottom().ceil() as u32));
		if end_x <= x
			|| end_y <= y
			|| view.subject.w.min(view.subject.h) <= 0.
			|| target.format() != self.format
			|| target.sample_count() != 1
		{
			return false;
		}
		if self.depth.as_ref().map(|v| v.0) != Some((w, h)) {
			let z = d.create_texture(&desc(w, h, DEPTH, TextureUsages::RENDER_ATTACHMENT));
			self.depth = Some(((w, h), z.create_view(&Default::default())));
		}
		let mut values = frame(w, h, view, m, style, self.format.is_srgb());
		if style.grounded
			&& let Some(model) = subject
		{
			values[3][1] = 0.;
			values[14][3] = -style.floor / model.half_height.max(0.73);
		}
		q.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&values));
		if !panels.is_empty() {
			let data: Vec<[f32; 8]> = panels
				.iter()
				.map(|p| {
					let (r, k) = p.placement(m, style);
					[
						r.cx(),
						r.cy(),
						r.w.max(1.),
						r.h.max(1.),
						k,
						p.content.is_some() as u8 as f32,
						0.,
						0.,
					]
				})
				.collect();
			let bytes = bytemuck::cast_slice(&data);
			if bytes.len() as u64 > self.planes.size() {
				self.planes = buffer(d, bytes.len().next_power_of_two() as u64, BufferUsages::VERTEX);
			}
			q.write_buffer(&self.planes, 0, bytes);
		}
		let photo = self.prepare(q, d, enc, target, values[2][2], subject, style.mode);
		let view = target.create_view(&Default::default());
		let mut pass = enc.begin_render_pass(&RenderPassDescriptor {
			label: Some("page stage"),
			color_attachments: &[Some(RenderPassColorAttachment {
				view: &view,
				depth_slice: None,
				resolve_target: None,
				ops: Operations {
					load: LoadOp::Load,
					store: StoreOp::Store,
				},
			})],
			depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
				view: &self.depth.as_ref().unwrap().1,
				depth_ops: Some(Operations {
					load: LoadOp::Clear(1.),
					store: StoreOp::Discard,
				}),
				stencil_ops: None,
			}),
			timestamp_writes: None,
			occlusion_query_set: None,
			multiview_mask: None,
		});
		pass.set_scissor_rect(x, y, end_x - x, end_y - y);
		pass.set_bind_group(0, &self.params, &[]);
		pass.set_bind_group(1, if photo { &self.blur.as_ref().unwrap().image } else { &self.white }, &[]);
		pass.set_pipeline(&self.back);
		pass.draw(0..3, 0..1);
		pass.set_pipeline(&self.sparks);
		pass.draw(0..6, 0..style.particle_count.min(4096));
		if subject.is_some() {
			pass.set_pipeline(&self.resolve);
			pass.set_bind_group(1, &self.layer.as_ref().unwrap().image, &[]);
			pass.draw(0..3, 0..1);
		}
		if !panels.is_empty() {
			pass.set_pipeline(&self.panel);
			pass.set_vertex_buffer(0, self.planes.slice(..));
			for (i, p) in panels.iter().enumerate() {
				pass.set_bind_group(1, p.content.map_or(&self.white, |v| &v.0), &[]);
				pass.draw(0..6, i as u32..i as u32 + 1);
			}
		}
		if let Some(sheet) = &self.sheet {
			pass.set_pipeline(&self.sheet_pipe);
			pass.set_bind_group(1, &sheet.0, &[]);
			pass.draw(0..3, 0..1);
		}
		true
	}
}

fn offscreen<'a>(enc: &'a mut CommandEncoder, l: &Layer) -> RenderPass<'a> {
	enc.begin_render_pass(&RenderPassDescriptor {
		label: Some("Orbit filtered layer"),
		color_attachments: &[Some(RenderPassColorAttachment {
			view: &l.color,
			depth_slice: None,
			resolve_target: None,
			ops: Operations {
				load: LoadOp::Clear(Color::TRANSPARENT),
				store: StoreOp::Store,
			},
		})],
		depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
			view: &l.depth,
			depth_ops: Some(Operations {
				load: LoadOp::Clear(1.),
				store: StoreOp::Discard,
			}),
			stencil_ops: None,
		}),
		timestamp_writes: None,
		occlusion_query_set: None,
		multiview_mask: None,
	})
}

fn desc(w: u32, h: u32, format: TextureFormat, usage: TextureUsages) -> TextureDescriptor<'static> {
	TextureDescriptor {
		label: Some("stage"),
		size: Extent3d {
			width: w,
			height: h,
			depth_or_array_layers: 1,
		},
		mip_level_count: 1,
		sample_count: 1,
		dimension: TextureDimension::D2,
		format,
		usage,
		view_formats: &[],
	}
}

fn frame(w: u32, h: u32, view: View, m: &Motion, s: &Style, srgb: bool) -> Params {
	let row = |[r, g, b]: [f32; 3], a| [r, g, b, a];
	let c = view.clip;
	let r = view.subject;
	let radius = r.w.min(r.h) * 0.49;
	let camera = s.camera.max(s.radius + 2.).max(3.);
	[
		[w as f32, h as f32, m.time, m.reveal()],
		[c.x, c.y, c.w, c.h],
		[r.cx(), r.cy(), radius, camera],
		[
			m.yaw + (1. - m.reveal()) * 0.39 * m.direction,
			m.pitch,
			(1. - m.reveal()) * s.slide * m.direction,
			srgb as u8 as f32,
		],
		row(s.background, s.floor),
		row(s.haze, s.radius),
		row(s.rim, s.thickness),
		row(s.spark, s.particle_size),
		row(s.steel, s.reflect),
		row(s.panel, s.panel_alpha),
		row(s.key, s.cut),
		row(s.fill, s.edge),
		row(s.light_dir, s.glow),
		row(s.rings, s.segments),
		[s.mode, s.tilt, s.slot, s.zoom],
	]
}

pub(super) fn boot(d:&Device,q:&dyn QueueWrites,f:TextureFormat) {let _=Stage::new(d,q,f);}
