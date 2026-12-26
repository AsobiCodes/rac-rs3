//! The chart's galaxy as a body: gas and dust marched at half size, tens of thousands of single stars, the destinations between them
//! (deep.wgsl). Pictures: `galaxy\arms.png` (seen from above, square roots of: light of the arms, dust, red gas, old warm stars) and
//! `galaxy\puffs.png` (64 slices of a cloud noise) beside the exe or in `data`; smaller built-in copies stand in. The numbers of the
//! disc live here and in deep.wgsl, the places of the destinations with the owner. Off: `RAC_TUNE` galaxy_3d=0 (the flat floor).
use super::Frame;
use crate::fmv::present::QueueWrites;
use std::sync::OnceLock;
use wgpu::*;

const RIM: f32 = 1386.;
const SUNS: usize = 60_000;
const SIDE: u32 = 64;

/// One picture with its smaller steps.
struct Steps {
	side: u32,
	levels: Vec<Vec<u8>>,
}
struct Art {
	arms: Steps,
	puffs: Steps,
	/// Place, size (4 x f32), colour and brightness (4 x u8) of each star.
	suns: Vec<u8>,
}

pub(super) fn wanted() -> bool {
	crate::devtune::f32("galaxy_3d", 1.) != 0.
}

/// The pictures are made ready once, away from the player: at the start of the program.
fn art() -> &'static Art {
	static ART: OnceLock<Art> = OnceLock::new();
	ART.get_or_init(|| {
		let (side, flat) = picture("arms.png", include_bytes!("art/arms.png"), |w, h| w == h && w.is_power_of_two() && w >= 256);
		let suns = suns(side as usize, &flat);
		let (wide, sheet) = picture("puffs.png", include_bytes!("art/puffs.png"), |w, h| w == h && w == 8 * SIDE as usize);
		let (n, wide) = (SIDE as usize, wide as usize);
		let mut cube = Vec::with_capacity(4 * n * n * n);
		for z in 0..n {
			for y in 0..n {
				let at = 4 * (((z / 8) * n + y) * wide + (z % 8) * n);
				cube.extend_from_slice(&sheet[at..at + 4 * n]);
			}
		}
		Art { arms: Steps { side, levels: halves(flat, side as usize, 1) }, puffs: Steps { side: SIDE, levels: halves(cube, n, n) }, suns }
	})
}

fn picture(name: &str, built_in: &[u8], fits: impl Fn(usize, usize) -> bool) -> (u32, Vec<u8>) {
	let exe = std::env::current_exe().ok().and_then(|p| p.parent().map(|p| p.to_path_buf())).unwrap_or_default();
	let good = |b: &[u8]| {
		let mut i = crate::texpack::png::load(b).ok().filter(|i| fits(i.w as usize, i.h as usize))?;
		(!i.levels.is_empty()).then(|| (i.w, i.levels.swap_remove(0)))
	};
	[exe.join("galaxy").join(name), exe.join("data").join("galaxy").join(name)]
		.iter()
		.filter_map(|p| std::fs::read(p).ok())
		.find_map(|b| good(&b))
		.or_else(|| good(built_in))
		.expect("built-in galaxy")
}

/// All smaller steps of a square (`deep` 1) or a cube.
fn halves(first: Vec<u8>, side: usize, deep: usize) -> Vec<Vec<u8>> {
	let (mut n, mut d) = (side, deep);
	let mut out = vec![first];
	while n > 1 {
		let cur = out.last().unwrap();
		let (h, hd, layers) = (n / 2, (d / 2).max(1), if d > 1 { 2 } else { 1 });
		let mut next = Vec::with_capacity(4 * h * h * hd);
		for z in 0..hd {
			for y in 0..h {
				for x in 0..h {
					for c in 0..4 {
						let mut sum = 0u32;
						for l in 0..layers {
							let row = 4 * n * (n * (layers * z + l) + 2 * y);
							let at = row + 8 * x + c;
							sum += cur[at] as u32 + cur[at + 4] as u32 + cur[at + 4 * n] as u32 + cur[at + 4 * n + 4] as u32;
						}
						let many = 4 * layers as u32;
						next.push(((sum + many / 2) / many) as u8);
					}
				}
			}
		}
		out.push(next);
		(n, d) = (h, hd);
	}
	out
}

/// Always the same numbers, so the sky is the same every time.
struct Dice(u64);
impl Dice {
	fn roll(&mut self) -> f32 {
		self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
		let z = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
		let z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
		((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 24) as f32
	}
	/// Mean 0, spread 1.
	fn bell(&mut self) -> f32 {
		(-2. * self.roll().max(1e-7).ln()).sqrt() * (std::f32::consts::TAU * self.roll()).cos()
	}
	/// Mean 0, many near it, some far away.
	fn peak(&mut self) -> f32 {
		let u = self.roll() - 0.5;
		-u.signum() * (1. - 2. * u.abs()).max(1e-6).ln()
	}
}

/// Stars where the picture has light: young blue ones on the arms, warm ones around the middle.
fn suns(side: usize, arms: &[u8]) -> Vec<u8> {
	const GRID: usize = 256;
	const HUES: [[f32; 3]; 5] = [[1., 0.56, 0.30], [1., 0.80, 0.55], [1., 0.95, 0.88], [0.72, 0.84, 1.], [0.48, 0.66, 1.]];
	let step = side / GRID;
	let cell = |i: usize| {
		let at = 4 * ((i / GRID) * step * side + (i % GRID) * step);
		[0, 1, 2, 3].map(|c| (arms[at + c] as f32 / 255.).powi(2))
	};
	let mut total = 0f64;
	let sums: Vec<f64> = (0..GRID * GRID)
		.map(|i| {
			let [light, dust, gas, warm] = cell(i);
			let some = if light + dust + gas + warm > 0. { 0.004 } else { 0. };
			total += (light.powf(1.5) + 0.5 * gas + 0.10 * warm + some) as f64;
			total
		})
		.collect();
	let mut dice = Dice(5);
	let mut out = Vec::with_capacity(20 * SUNS);
	for i in 0..SUNS {
		let bulge = i % 25 < 4;
		let (at, blue) = if bulge {
			let way = [dice.bell(), dice.bell(), dice.bell()];
			let len = way.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-3);
			let far = -42. * (dice.roll().max(1e-6) * dice.roll().max(1e-6)).ln();
			([way[0] / len * far, way[1] / len * far, way[2] / len * far * 0.62], 0.1 * dice.bell())
		} else {
			let aim = dice.roll() as f64 * total;
			let j = sums.partition_point(|&s| s < aim).min(GRID * GRID - 1);
			let [light, _, _, warm] = cell(j);
			let x = (((j % GRID) as f32 + dice.roll()) / GRID as f32 * 2. - 1.) * RIM;
			let y = (((j / GRID) as f32 + dice.roll()) / GRID as f32 * 2. - 1.) * RIM;
			let high = if dice.roll() < 0.15 { 1.8 } else { 1. };
			let h = dice.peak() * (11. + x.hypot(y) * 0.012) * high;
			([x, y, h], 1.15 * light / (light + 0.9 * warm + 0.05) + 0.20 * dice.bell())
		};
		let bright = dice.roll().powi(9);
		let big = !bulge && dice.roll() < 0.0045;
		let size = if big { 1.6 + 1.6 * dice.roll() } else { 0.34 + 1.35 * bright };
		let hue = blue.clamp(0., 1.) * 4.;
		let k = (hue as usize).min(3);
		let shade = if bulge { 0.8 } else { 1. };
		let ink: [f32; 3] = std::array::from_fn(|c| (HUES[k][c] + (HUES[k + 1][c] - HUES[k][c]) * (hue - k as f32)) * shade);
		// Above a half: a big one with a glint.
		let power = if big { 0.65 + 0.35 * dice.roll() } else { 0.499 * bright };
		out.extend_from_slice(bytemuck::bytes_of(&[at[0], at[1], at[2], size]));
		out.extend([ink[0], ink[1], ink[2], power].map(|v| (v * 255.) as u8));
	}
	out
}

pub(super) struct Deep {
	base: BindGroup,
	haze: TextureView,
	seen: BindGroup,
	suns: Buffer,
	many: u32,
	pipes: Pipes,
}
struct Pipes {
	smoke: RenderPipeline,
	space: RenderPipeline,
	far: RenderPipeline,
	bodies: RenderPipeline,
	near: RenderPipeline,
}

/// Start of the program: pipelines, and the pictures on a thread of their own.
pub(super) fn boot(d: &Device, chart: &[BindGroupLayoutEntry], f: TextureFormat) {
	if !wanted() {
		return;
	}
	let _ = std::thread::Builder::new().name("galaxy".into()).spawn(|| {
		art();
	});
	let _ = pipes(d, &layouts(d, chart), f);
}

fn layouts(d: &Device, chart: &[BindGroupLayoutEntry]) -> [BindGroupLayout; 2] {
	let entry = |binding, ty| BindGroupLayoutEntry { binding, visibility: ShaderStages::VERTEX_FRAGMENT, ty, count: None };
	let tex = |view_dimension| BindingType::Texture { sample_type: TextureSampleType::Float { filterable: true }, view_dimension, multisampled: false };
	let mut entries = chart.to_vec();
	entries.extend([
		entry(5, tex(TextureViewDimension::D2)),
		entry(6, tex(TextureViewDimension::D3)),
		entry(7, BindingType::Sampler(SamplerBindingType::Filtering)),
	]);
	[
		crate::viewer::registry::group(d, &BindGroupLayoutDescriptor { label: Some("galaxy"), entries: &entries }),
		crate::viewer::registry::group(d, &BindGroupLayoutDescriptor { label: Some("galaxy haze"), entries: &[entry(0, tex(TextureViewDimension::D2))] }),
	]
}

fn pipes(d: &Device, [base, haze]: &[BindGroupLayout; 2], format: TextureFormat) -> Pipes {
	let plan = |groups: &[Option<&BindGroupLayout>]| {
		crate::viewer::registry::layout(d, &PipelineLayoutDescriptor { label: Some("galaxy"), bind_group_layouts: groups, immediate_size: 0 })
	};
	let (alone, both) = (plan(&[Some(base)]), plan(&[Some(base), Some(haze)]));
	let module = crate::viewer::registry::shader(
		d,
		ShaderModuleDescriptor {
			label: Some("galaxy deep"),
			source: ShaderSource::Wgsl(concat!(include_str!("field.wgsl"), "\n", include_str!("bodies.wgsl"), "\n", include_str!("deep.wgsl")).into()),
		},
	);
	let places = [Some(VertexBufferLayout {
		array_stride: 20,
		step_mode: VertexStepMode::Instance,
		attributes: &[
			VertexAttribute { format: VertexFormat::Float32x4, offset: 0, shader_location: 0 },
			VertexAttribute { format: VertexFormat::Unorm8x4, offset: 16, shader_location: 1 },
		],
	})];
	// Stars add their light, but never past white.
	let glow = BlendState {
		color: BlendComponent { src_factor: BlendFactor::OneMinusDst, dst_factor: BlendFactor::One, operation: BlendOperation::Add },
		alpha: BlendComponent { src_factor: BlendFactor::Zero, dst_factor: BlendFactor::One, operation: BlendOperation::Add },
	};
	let make = |vs: &str, fs: &str, format, blend, stars: bool, layout: &PipelineLayout| {
		crate::viewer::registry::render(
			d,
			&RenderPipelineDescriptor {
				label: Some(&format!("galaxy {vs} {fs}")),
				layout: Some(layout),
				vertex: VertexState { module: &module, entry_point: Some(vs), buffers: if stars { &places } else { &[] }, compilation_options: Default::default() },
				fragment: Some(FragmentState {
					module: &module,
					entry_point: Some(fs),
					compilation_options: Default::default(),
					targets: &[Some(ColorTargetState { format, blend, write_mask: ColorWrites::ALL })],
				}),
				depth_stencil: None,
				primitive: Default::default(),
				multisample: Default::default(),
				multiview_mask: None,
				cache: None,
			},
		)
	};
	let over = Some(BlendState::ALPHA_BLENDING);
	Pipes {
		smoke: make("quad", "smoke", TextureFormat::Rgba16Float, None, false, &alone),
		space: make("quad", "space", format, over, false, &both),
		far: make("far_sun", "shine", format, Some(glow), true, &both),
		bodies: make("object", "shade_deep", format, over, false, &both),
		near: make("near_sun", "shine", format, Some(glow), true, &both),
	}
}

fn upload(d: &Device, q: &dyn QueueWrites, label: &str, s: &Steps, dimension: TextureDimension) -> TextureView {
	let deep = |n: u32| if dimension == TextureDimension::D3 { n } else { 1 };
	let t = d.create_texture(&TextureDescriptor {
		label: Some(label),
		size: Extent3d { width: s.side, height: s.side, depth_or_array_layers: deep(s.side) },
		mip_level_count: s.levels.len() as u32,
		sample_count: 1,
		dimension,
		format: TextureFormat::Rgba8Unorm,
		usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
		view_formats: &[],
	});
	for (i, level) in s.levels.iter().enumerate() {
		let n = s.side >> i;
		q.write_texture(
			TexelCopyTextureInfo { mip_level: i as u32, ..t.as_image_copy() },
			level,
			TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * n), rows_per_image: Some(n) },
			Extent3d { width: n, height: n, depth_or_array_layers: deep(n) },
		);
	}
	t.create_view(&Default::default())
}

impl Deep {
	/// `chart`, `bound` = the flat chart's bindings 0 to 4, shared.
	pub fn new(d: &Device, q: &dyn QueueWrites, target: &Texture, chart: &[BindGroupLayoutEntry], bound: &[BindGroupEntry]) -> Self {
		let art = art();
		let layouts = layouts(d, chart);
		let sampler = d.create_sampler(&SamplerDescriptor {
			label: Some("galaxy clouds"),
			address_mode_u: AddressMode::Repeat,
			address_mode_v: AddressMode::Repeat,
			address_mode_w: AddressMode::Repeat,
			mag_filter: FilterMode::Linear,
			min_filter: FilterMode::Linear,
			mipmap_filter: MipmapFilterMode::Linear,
			..Default::default()
		});
		let arms = upload(d, q, "galaxy arms", &art.arms, TextureDimension::D2);
		let puffs = upload(d, q, "galaxy puffs", &art.puffs, TextureDimension::D3);
		let mut entries = bound.to_vec();
		entries.extend([
			BindGroupEntry { binding: 5, resource: BindingResource::TextureView(&arms) },
			BindGroupEntry { binding: 6, resource: BindingResource::TextureView(&puffs) },
			BindGroupEntry { binding: 7, resource: BindingResource::Sampler(&sampler) },
		]);
		let base = d.create_bind_group(&BindGroupDescriptor { label: Some("galaxy"), layout: &layouts[0], entries: &entries });
		let haze = d
			.create_texture(&TextureDescriptor {
				label: Some("galaxy haze"),
				size: Extent3d { width: target.width().div_ceil(2), height: target.height().div_ceil(2), depth_or_array_layers: 1 },
				mip_level_count: 1,
				sample_count: 1,
				dimension: TextureDimension::D2,
				format: TextureFormat::Rgba16Float,
				usage: TextureUsages::TEXTURE_BINDING | TextureUsages::RENDER_ATTACHMENT,
				view_formats: &[],
			})
			.create_view(&Default::default());
		let seen = d.create_bind_group(&BindGroupDescriptor {
			label: Some("galaxy haze"),
			layout: &layouts[1],
			entries: &[BindGroupEntry { binding: 0, resource: BindingResource::TextureView(&haze) }],
		});
		let suns = d.create_buffer(&BufferDescriptor {
			label: Some("galaxy suns"),
			size: art.suns.len() as u64,
			usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
			mapped_at_creation: false,
		});
		q.write_buffer(&suns, 0, &art.suns);
		Self { base, haze, seen, suns, many: (art.suns.len() / 20) as u32, pipes: pipes(d, &layouts, target.format()) }
	}

	/// The gas, before the picture's own pass.
	pub fn march(&self, e: &mut CommandEncoder) {
		let mut pass = e.begin_render_pass(&RenderPassDescriptor {
			label: Some("Galactic map gas"),
			color_attachments: &[Some(RenderPassColorAttachment {
				view: &self.haze,
				depth_slice: None,
				resolve_target: None,
				ops: Operations { load: LoadOp::Clear(Color::BLACK), store: StoreOp::Store },
			})],
			..Default::default()
		});
		pass.set_bind_group(0, &self.base, &[]);
		pass.set_pipeline(&self.pipes.smoke);
		pass.draw(0..3, 0..1);
	}

	/// Sky, gas and far stars, then the destinations, then the stars before the chosen one.
	pub fn draw(&self, pass: &mut RenderPass<'_>, f: &Frame) {
		pass.set_bind_group(0, &self.base, &[]);
		pass.set_bind_group(1, &self.seen, &[]);
		pass.set_pipeline(&self.pipes.space);
		pass.draw(0..3, 0..1);
		pass.set_vertex_buffer(0, self.suns.slice(..));
		pass.set_pipeline(&self.pipes.far);
		pass.draw(0..6, 0..self.many);
		pass.set_pipeline(&self.pipes.bodies);
		pass.draw(0..6, 0..f.bodies.len() as u32);
		pass.set_pipeline(&self.pipes.near);
		pass.draw(0..6, 0..self.many);
	}
}
