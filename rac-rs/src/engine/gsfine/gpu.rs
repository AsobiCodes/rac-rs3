//! The card's side: pipelines, buffers, one field's steps as a command buffer.
use super::blend::{Key, Mix};
use super::shape::GV;
use std::collections::HashMap;
use wgpu::*;

pub const COLOUR: TextureFormat = TextureFormat::Rgba8Unorm;
pub const DEPTH: TextureFormat = TextureFormat::Depth32Float;
/// Bytes between two parameter blocks.
const STRIDE: u64 = 256;
/// Threads that write a field's commands down, and the least work worth one (in draws).
const PARTS: usize = 4;
const SHARE: usize = 400;

/// `struct P` of fine.wgsl.
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Params {
	pub size: [f32; 2],
	pub n: f32,
	pub flags: u32,
	pub tsize: [f32; 2],
	pub kind: u32,
	pub wrap: u32,
	pub region: [i32; 4],
	pub off: [i32; 2],
	pub tfx: u32,
	pub texa: u32,
	pub fog: [f32; 3],
	pub test: u32,
	pub blend: u32,
	pub mask: u32,
	pub lod: [f32; 2],
	pub mip: u32,
	pub clut: u32,
	pub snap: [i32; 2],
}

pub enum Step {
	/// The next draws go to this colour and depth picture.
	Pass { id: (u64, u64), colour: TextureView, depth: TextureView },
	Draw { key: Key, bind: BindGroup, params: u32, scissor: [u32; 4], first: u32, n: u32 },
	Copy { from: Texture, at: (u32, u32), to: Texture, to_at: (u32, u32), size: (u32, u32) },
	Clear { depth: TextureView },
}

/// The shader and its pipelines: slow to make the first time on a PC (warm.rs), kept as long as the device.
#[derive(Clone)]
pub struct Kit {
	module: ShaderModule,
	pub dual: bool,
	bgl: BindGroupLayout,
	layout: PipelineLayout,
	pub pipes: HashMap<Key, RenderPipeline>,
}

pub struct Card {
	pub dev: Device,
	pub q: Queue,
	pub kit: Kit,
	vb: Buffer,
	pub ub: Buffer,
	/// `ub` was made anew: bind groups naming the old one are void.
	pub ub_new: bool,
	bytes: Vec<u8>,
}

fn buffer(dev: &Device, size: u64, usage: BufferUsages) -> Buffer {
	dev.create_buffer(&BufferDescriptor { label: Some("ps2 fine"), size, usage: usage | BufferUsages::COPY_DST, mapped_at_creation: false })
}

/// `steps` in up to `PARTS` stretches of about the same work: a copy ends a pass and begins one, which costs as much as some 20 draws
/// (measured: 600 copies 6 ms, 1800 draws 1.1 ms; the copies stand close together, a shadow's).
fn split(steps: &[Step]) -> Vec<&[Step]> {
	let cost = |s: &Step| match s {
		Step::Copy { .. } | Step::Clear { .. } => 20,
		Step::Draw { .. } => 1,
		Step::Pass { .. } => 0,
	};
	let all: usize = steps.iter().map(cost).sum();
	let share = all.div_ceil(PARTS).max(SHARE);
	let (mut out, mut from, mut sum) = (Vec::new(), 0, 0);
	for (i, s) in steps.iter().enumerate() {
		sum += cost(s);
		if sum >= share {
			out.push(&steps[from..=i]);
			(from, sum) = (i + 1, 0);
		}
	}
	if from < steps.len() {
		out.push(&steps[from..]);
	}
	out
}

pub fn source(text: &str, dual: bool) -> String {
	if dual {
		return text.replace("//DUAL ", "");
	}
	let (a, b) = (text.find("//BEGIN_DUAL").unwrap_or(text.len()), text.find("//END_DUAL").unwrap_or(text.len()));
	format!("{}{}", &text[..a], &text[b..])
}

impl Kit {
	pub fn new(dev: &Device, text: &str) -> Kit {
		let dual = dev.features().contains(Features::DUAL_SOURCE_BLENDING);
		let module = dev.create_shader_module(ShaderModuleDescriptor { label: Some("ps2 fine"), source: ShaderSource::Wgsl(source(text, dual).into()) });
		let tex = |binding| BindGroupLayoutEntry {
			binding,
			visibility: ShaderStages::FRAGMENT,
			ty: BindingType::Texture { sample_type: TextureSampleType::Float { filterable: false }, view_dimension: TextureViewDimension::D2, multisampled: false },
			count: None,
		};
		let bgl = dev.create_bind_group_layout(&BindGroupLayoutDescriptor {
			label: Some("ps2 fine"),
			entries: &[
				BindGroupLayoutEntry {
					binding: 0,
					visibility: ShaderStages::VERTEX_FRAGMENT,
					ty: BindingType::Buffer { ty: BufferBindingType::Uniform, has_dynamic_offset: true, min_binding_size: BufferSize::new(size_of::<Params>() as u64) },
					count: None,
				},
				tex(1),
				tex(2),
				tex(3),
			],
		});
		let layout = dev.create_pipeline_layout(&PipelineLayoutDescriptor { label: Some("ps2 fine"), bind_group_layouts: &[Some(&bgl)], immediate_size: 0 });
		Kit { module, dual, bgl, layout, pipes: HashMap::new() }
	}

	pub fn pipe(&self, dev: &Device, k: Key) -> RenderPipeline {
		// Without two-colour blending the card blends the usual forms only.
		let (m, f) = (k.mix, BlendFactor::Src1);
		let two = !matches!(m, Mix::Put | Mix::Shader);
		let part = |s, d, o| BlendComponent { src_factor: s, dst_factor: d, operation: o };
		let colour = match m {
			Mix::Put | Mix::Shader => None,
			Mix::Add => Some(part(BlendFactor::One, f, BlendOperation::Add)),
			Mix::Sub => Some(part(BlendFactor::One, f, BlendOperation::Subtract)),
			Mix::RevSub => Some(part(BlendFactor::One, f, BlendOperation::ReverseSubtract)),
			Mix::Scale => Some(part(BlendFactor::Dst, f, BlendOperation::Add)),
		};
		let blend = colour.map(|color| BlendState { color, alpha: part(BlendFactor::One, BlendFactor::Zero, BlendOperation::Add) });
		let consts = [
			("CUT", k.cut as u32 as f64),
			("READ", (m == Mix::Shader) as u32 as f64),
			("MIX", match m { Mix::Add => 1.0, Mix::Sub => 2.0, Mix::RevSub => 3.0, Mix::Scale => 4.0, _ => 0.0 }),
		];
		let attr = [
			VertexAttribute { format: VertexFormat::Float32x3, offset: 0, shader_location: 0 },
			VertexAttribute { format: VertexFormat::Float32x3, offset: 12, shader_location: 1 },
			VertexAttribute { format: VertexFormat::Unorm8x4, offset: 24, shader_location: 2 },
			VertexAttribute { format: VertexFormat::Float32, offset: 28, shader_location: 3 },
		];
		dev.create_render_pipeline(&RenderPipelineDescriptor {
			label: Some("ps2 fine"),
			layout: Some(&self.layout),
			vertex: VertexState {
				module: &self.module,
				entry_point: Some("vs"),
				compilation_options: Default::default(),
				buffers: &[Some(VertexBufferLayout { array_stride: size_of::<GV>() as u64, step_mode: VertexStepMode::Vertex, attributes: &attr })],
			},
			primitive: PrimitiveState::default(),
			depth_stencil: Some(DepthStencilState {
				format: DEPTH,
				depth_write_enabled: Some(k.zwrite),
				depth_compare: Some(match k.ztst { 0 => CompareFunction::Never, 1 => CompareFunction::Always, 2 => CompareFunction::GreaterEqual, _ => CompareFunction::Greater }),
				stencil: Default::default(),
				bias: Default::default(),
			}),
			multisample: Default::default(),
			fragment: Some(FragmentState {
				module: &self.module,
				entry_point: Some(if two { "fs2" } else { "fs" }),
				compilation_options: PipelineCompilationOptions { constants: &consts, ..Default::default() },
				targets: &[Some(ColorTargetState { format: COLOUR, blend, write_mask: ColorWrites::from_bits_truncate(k.mask) })],
			}),
			multiview_mask: None,
			cache: None,
		})
	}
}

impl Card {
	pub fn new(dev: Device, q: Queue, kit: Kit) -> Card {
		let vb = buffer(&dev, 8 << 20, BufferUsages::VERTEX);
		let ub = buffer(&dev, 2048 * STRIDE, BufferUsages::UNIFORM);
		Card { dev, q, kit, vb, ub, ub_new: false, bytes: Vec::new() }
	}

	pub fn picture(&self, label: &str, w: u32, h: u32, format: TextureFormat) -> (Texture, TextureView) {
		let more = if format == DEPTH { TextureUsages::empty() } else { TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_SRC | TextureUsages::COPY_DST };
		let t = self.dev.create_texture(&TextureDescriptor {
			label: Some(label),
			size: Extent3d { width: w, height: h, depth_or_array_layers: 1 },
			mip_level_count: 1,
			sample_count: 1,
			dimension: TextureDimension::D2,
			format,
			usage: TextureUsages::RENDER_ATTACHMENT | more,
			view_formats: &[],
		});
		let v = t.create_view(&Default::default());
		(t, v)
	}

	pub fn bind(&self, views: [&TextureView; 3]) -> BindGroup {
		let e = |binding, resource| BindGroupEntry { binding, resource };
		self.dev.create_bind_group(&BindGroupDescriptor {
			label: Some("ps2 fine"),
			layout: &self.kit.bgl,
			entries: &[
				e(0, BindingResource::Buffer(BufferBinding { buffer: &self.ub, offset: 0, size: BufferSize::new(size_of::<Params>() as u64) })),
				e(1, BindingResource::TextureView(views[0])),
				e(2, BindingResource::TextureView(views[1])),
				e(3, BindingResource::TextureView(views[2])),
			],
		})
	}

	/// Room for a field of `n` parameter blocks before its bind groups are made.
	pub fn room(&mut self, n: usize) {
		if (n as u64) * STRIDE > self.ub.size() {
			self.ub = buffer(&self.dev, (n as u64 * STRIDE).next_power_of_two(), BufferUsages::UNIFORM);
			self.ub_new = true;
		}
	}

	pub fn made(&self) -> usize {
		self.kit.pipes.len()
	}

	/// Everything of a field in order.
	pub fn run(&mut self, steps: &[Step], verts: &[GV], params: &[Params]) -> Vec<CommandBuffer> {
		for s in steps {
			if let Step::Draw { key, .. } = s {
				if !self.kit.pipes.contains_key(key) {
					let t = std::time::Instant::now();
					let p = self.kit.pipe(&self.dev, *key);
					self.kit.pipes.insert(*key, p);
					eprintln!("ps2 fine: pipeline {key:?} made late, {:.0} ms", t.elapsed().as_secs_f64() * 1e3);
				}
			}
		}
		let b: &[u8] = bytemuck::cast_slice(verts);
		if b.len() as u64 > self.vb.size() {
			self.vb = buffer(&self.dev, (b.len() as u64).next_power_of_two(), BufferUsages::VERTEX);
		}
		if !b.is_empty() {
			self.q.write_buffer(&self.vb, 0, b);
		}
		self.bytes.clear();
		self.bytes.resize(params.len() * STRIDE as usize, 0);
		for (d, p) in self.bytes.chunks_exact_mut(STRIDE as usize).zip(params) {
			d[..size_of::<Params>()].copy_from_slice(bytemuck::bytes_of(p));
		}
		if !params.is_empty() {
			self.q.write_buffer(&self.ub, 0, &self.bytes);
		}
		// Writing down 2000 draws in 600 passes takes 7 to 20 ms, up to a whole field: in parts, side by side, submitted in order.
		let parts = split(steps);
		if parts.len() < 2 {
			return vec![self.record(steps, None)];
		}
		let mut begun = Vec::new();
		let mut pass = None;
		for p in &parts {
			begun.push(pass);
			pass = p.iter().rev().find(|s| matches!(s, Step::Pass { .. })).or(pass);
		}
		let me = &*self;
		std::thread::scope(|s| {
			let more: Vec<_> = parts.iter().zip(&begun).skip(1).map(|(p, b)| s.spawn(move || me.record(p, *b))).collect();
			let first = me.record(parts[0], None);
			std::iter::once(first).chain(more.into_iter().map(|t| t.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))).collect()
		})
	}

	/// Steps as one command buffer; `begun`: the `Step::Pass` in force before them.
	fn record(&self, steps: &[Step], begun: Option<&Step>) -> CommandBuffer {
		let mut enc = self.dev.create_command_encoder(&CommandEncoderDescriptor { label: Some("ps2 fine") });
		let mut pass: Option<RenderPass<'static>> = None;
		let (mut want, mut have): (Option<((u64, u64), &TextureView, &TextureView)>, Option<(u64, u64)>) = (None, None);
		if let Some(Step::Pass { id, colour, depth }) = begun {
			want = Some((*id, colour, depth));
		}
		let mut last: Option<Key> = None;
		for s in steps {
			match s {
				Step::Pass { id, colour, depth } => want = Some((*id, colour, depth)),
				Step::Copy { from, at, to, to_at, size } => {
					(pass, have) = (None, None);
					let i = |texture, o: &(u32, u32)| TexelCopyTextureInfo { texture, mip_level: 0, origin: Origin3d { x: o.0, y: o.1, z: 0 }, aspect: TextureAspect::All };
					enc.copy_texture_to_texture(i(from, at), i(to, to_at), Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 });
				}
				Step::Clear { depth } => {
					(pass, have) = (None, None);
					let z = RenderPassDepthStencilAttachment { view: depth, depth_ops: Some(Operations { load: LoadOp::Clear(0.0), store: StoreOp::Store }), stencil_ops: None };
					drop(enc.begin_render_pass(&RenderPassDescriptor { label: Some("ps2 depth"), depth_stencil_attachment: Some(z), ..Default::default() }));
				}
				Step::Draw { key, bind, params, scissor, first, n } => {
					let Some((id, colour, depth)) = want else { continue };
					if have != Some(id) || pass.is_none() {
						drop(pass.take());
						let z = RenderPassDepthStencilAttachment { view: depth, depth_ops: Some(Operations { load: LoadOp::Load, store: StoreOp::Store }), stencil_ops: None };
						let c = RenderPassColorAttachment { view: colour, resolve_target: None, depth_slice: None, ops: Operations { load: LoadOp::Load, store: StoreOp::Store } };
						let mut p = enc.begin_render_pass(&RenderPassDescriptor { label: Some("ps2 fine"), color_attachments: &[Some(c)], depth_stencil_attachment: Some(z), ..Default::default() }).forget_lifetime();
						p.set_vertex_buffer(0, self.vb.slice(..));
						pass = Some(p);
						have = Some(id);
						last = None;
					}
					let p = pass.as_mut().unwrap();
					if last != Some(*key) {
						p.set_pipeline(&self.kit.pipes[key]);
						last = Some(*key);
					}
					p.set_scissor_rect(scissor[0], scissor[1], scissor[2], scissor[3]);
					p.set_bind_group(0, bind, &[params * STRIDE as u32]);
					p.draw(*first..*first + *n, 0..1);
				}
			}
		}
		drop(pass);
		enc.finish()
	}
}
