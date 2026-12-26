//! [PC] The sea of clouds of a level whose towers stand in the sky (`Looks::cloud_sea`). The console paints it on the lowest sky shell,
//! turning slowly; here it is a layer with a place in the world: cloudsea.wgsl marches it into a small picture each frame (half the
//! scene's size on High, a third on Medium, a quarter on Low), and the pass of the faded feet (feetmist.rs, which owns this) lays it over the open sky
//! and lets the towers sink into it, so both always have the same colour. Its height follows the ends of the feet. The lumps are a
//! picture file, `cloudsea/sea_lumps.png` (64 slices, seamless); a file of the same name in the folder `sky` beside the installed look
//! data goes before it. Off: `RAC_TUNE=cloud_sea=0`. Trials: cloud_sea_rise (metres), cloud_sea_steps.
use super::heathaze::View;
use super::Gpu;
use crate::looks::CloudSea;
use bytemuck::{Pod, Zeroable};

const SIDE: usize = 64;
const ROW: usize = 8;

/// The look of the level's sea, None = this level has none.
pub(super) fn look(level: usize) -> Option<CloudSea> {
	(crate::looks::get().cloud_sea)(level).filter(|_| crate::devtune::f32("cloud_sea", 1.) > 0.5)
}

/// The sheet of heights it follows (feetmist.rs `Sheet`) as the shader reads it.
pub(super) struct Ground<'a> {
	pub view: &'a wgpu::TextureView,
	pub origin: [f32; 2],
	pub step: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniform {
	rows: [[f32; 4]; 10],
}

struct Pipes {
	pipe: wgpu::RenderPipeline,
	layout: wgpu::BindGroupLayout,
	ubuf: wgpu::Buffer,
	turn: wgpu::Sampler,
	lumps: wgpu::TextureView,
}

#[derive(Default)]
pub(super) struct Sea {
	pipes: Option<Pipes>,
	/// The layer, and how far off it is (cloudsea.wgsl `Out`).
	target: Option<((u32, u32), [wgpu::TextureView; 2])>,
	/// Marched for the frame at hand.
	pub shown: bool,
}

const FORMATS: [wgpu::TextureFormat; 2] = [wgpu::TextureFormat::Rgba16Float, wgpu::TextureFormat::Rg16Float];

/// No layer: far away.
const FAR: wgpu::Color = wgpu::Color { r: 60000., g: 60., b: 0., a: 0. };

/// The lumps as slices one behind the other, with all smaller sizes.
fn lumps() -> Vec<Vec<u8>> {
	let own = std::env::var_os("RAC_STUDIO_DIR").and_then(|d| std::fs::read(std::path::Path::new(&d).parent()?.join("sky").join("sea_lumps.png")).ok());
	let built_in: &[u8] = include_bytes!("cloudsea/sea_lumps.png");
	let wide = SIDE * ROW;
	let flat = own.as_deref().into_iter().chain([built_in]).find_map(|f| crate::texpack::png::load(f).ok().filter(|i| (i.w as usize, i.h as usize) == (wide, wide))?.levels.into_iter().next());
	let Some(flat) = flat else { return vec![vec![128; SIDE * SIDE * SIDE * 4]] };
	let mut first = Vec::with_capacity(SIDE * SIDE * SIDE * 4);
	for z in 0..SIDE {
		for y in 0..SIDE {
			let at = ((z / ROW * SIDE + y) * wide + z % ROW * SIDE) * 4;
			first.extend_from_slice(&flat[at..at + SIDE * 4]);
		}
	}
	let mut all = vec![first];
	let mut n = SIDE;
	while n > 1 {
		let (h, last) = (n / 2, &all[all.len() - 1]);
		let mut next = Vec::with_capacity(h * h * h * 4);
		for i in 0..h * h * h {
			let (x, y, z) = (i % h * 2, i / h % h * 2, i / (h * h) * 2);
			for c in 0..4 {
				let sum: u32 = (0..8).map(|k| last[(((z + (k >> 2)) * n + y + (k >> 1 & 1)) * n + x + (k & 1)) * 4 + c] as u32).sum();
				next.push(((sum + 4) / 8) as u8);
			}
		}
		all.push(next);
		n = h;
	}
	all
}

fn upload(device: &wgpu::Device, queue: &wgpu::Queue) -> wgpu::TextureView {
	let all = lumps();
	let size = |n: usize| wgpu::Extent3d { width: n as u32, height: n as u32, depth_or_array_layers: n as u32 };
	let t = device.create_texture(&wgpu::TextureDescriptor { label: Some("cloud sea lumps"), size: size(SIDE), mip_level_count: all.len() as u32, sample_count: 1, dimension: wgpu::TextureDimension::D3, format: wgpu::TextureFormat::Rgba8Unorm, usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST, view_formats: &[] });
	for (k, data) in all.iter().enumerate() {
		let n = SIDE >> k;
		queue.write_texture(wgpu::TexelCopyTextureInfo { mip_level: k as u32, ..t.as_image_copy() }, data, wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * n as u32), rows_per_image: Some(n as u32) }, size(n));
	}
	t.create_view(&Default::default())
}

impl Pipes {
	fn build(device: &wgpu::Device, queue: &wgpu::Queue) -> Pipes {
		let source = crate::devtune::wgsl("cloud sea", include_str!("cloudsea.wgsl").into());
		let shader = crate::viewer::registry::shader(device, wgpu::ShaderModuleDescriptor { label: Some("cloud sea"), source: wgpu::ShaderSource::Wgsl(source) });
		let entry = |binding, ty| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT, ty, count: None };
		let tex = |filterable, view_dimension| wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable }, view_dimension, multisampled: false };
		let layout = crate::viewer::registry::group(device, &wgpu::BindGroupLayoutDescriptor {
			label: Some("cloud sea"),
			entries: &[
				entry(0, wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }),
				entry(1, tex(false, wgpu::TextureViewDimension::D2)),
				entry(2, tex(true, wgpu::TextureViewDimension::D3)),
				entry(3, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
			],
		});
		let pl = crate::viewer::registry::layout(device, &wgpu::PipelineLayoutDescriptor { label: Some("cloud sea"), bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
		let pipe = crate::viewer::registry::render(device, &wgpu::RenderPipelineDescriptor {
			label: Some("cloud sea"),
			layout: Some(&pl),
			vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs_full"), compilation_options: Default::default(), buffers: &[] },
			fragment: Some(wgpu::FragmentState { module: &shader, entry_point: Some("fs_sea"), compilation_options: Default::default(), targets: &FORMATS.map(|f| Some(f.into())) }),
			primitive: Default::default(),
			depth_stencil: None,
			multisample: Default::default(),
			multiview_mask: None,
			cache: None,
		});
		let ubuf = device.create_buffer(&wgpu::BufferDescriptor { label: Some("cloud sea"), size: std::mem::size_of::<Uniform>() as u64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
		let (wrap, linear) = (wgpu::AddressMode::Repeat, wgpu::FilterMode::Linear);
		let turn = device.create_sampler(&wgpu::SamplerDescriptor { label: Some("cloud sea"), address_mode_u: wrap, address_mode_v: wrap, address_mode_w: wrap, mag_filter: linear, min_filter: linear, mipmap_filter: wgpu::MipmapFilterMode::Linear, ..Default::default() });
		Pipes { pipe, layout, ubuf, turn, lumps: upload(device, queue) }
	}
}

impl Sea {
	/// The pictures of this frame, if there are any.
	pub(super) fn pictures(&self) -> Option<&[wgpu::TextureView; 2]> {
		self.target.as_ref().filter(|_| self.shown).map(|t| &t.1)
	}

	/// Marches the sea for this camera. `size`: that of the scene; `t`: seconds of the game's effect clock.
	#[allow(clippy::too_many_arguments)]
	pub(super) fn draw(&mut self, g: &Gpu, enc: &mut wgpu::CommandEncoder, look: &CloudSea, ground: &Ground, v: &View, t: f32, (w, h): (u32, u32)) {
		let quality = crate::gfx::graphics().fog_q;
		let (part, search, steps) = match quality { 3.. => (2, 18., 24.), 2 => (3, 13., 16.), _ => (4, 9., 11.) };
		let size = (w.div_ceil(part).max(1), h.div_ceil(part).max(1));
		if self.target.as_ref().is_none_or(|t| t.0 != size) {
			let extent = wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 };
			self.target = Some((size, FORMATS.map(|format| {
				g.device.create_texture(&wgpu::TextureDescriptor { label: Some("cloud sea"), size: extent, mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2, format, usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING, view_formats: &[] }).create_view(&Default::default())
			})));
		}
		let p = self.pipes.get_or_insert_with(|| Pipes::build(&g.device, g.queue.sync()));
		let Some((_, target)) = &self.target else { return };
		let tune = crate::devtune::f32;
		let x = |a: [f32; 3], k: f32, w: f32| [a[0] * k, a[1] * k, a[2] * k, w];
		let u = Uniform { rows: [
			x(v.eye, 1., t), x(v.f, 1., 0.), x(v.r, v.tx, search), x(v.u, v.ty, 0.),
			[ground.origin[0], ground.origin[1], 1. / ground.step, 0.],
			x(look.sun, 1., 2. * v.ty / size.1 as f32),
			x(look.lit, 1., look.wind), x(look.dark, 1., f32::from(quality >= 2)), x(look.far, 1., tune("cloud_sea_steps", steps)),
			[look.over, tune("cloud_sea_rise", 0.), look.swell, look.soft],
		] };
		g.queue.write_buffer(&p.ubuf, 0, bytemuck::bytes_of(&u));
		let group = g.device.create_bind_group(&wgpu::BindGroupDescriptor {
			label: Some("cloud sea"),
			layout: &p.layout,
			entries: &[
				wgpu::BindGroupEntry { binding: 0, resource: p.ubuf.as_entire_binding() },
				wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(ground.view) },
				wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&p.lumps) },
				wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&p.turn) },
			],
		});
		let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
			label: Some("cloud sea"),
			color_attachments: &[wgpu::Color::TRANSPARENT, FAR].iter().zip(target).map(|(c, view)| Some(wgpu::RenderPassColorAttachment { view, resolve_target: None, depth_slice: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(*c), store: wgpu::StoreOp::Store } })).collect::<Vec<_>>(),
			depth_stencil_attachment: None,
			timestamp_writes: super::passtime::rw("cloud sea"),
			occlusion_query_set: None,
			multiview_mask: None,
		});
		pass.set_pipeline(&p.pipe);
		pass.set_bind_group(0, &group, &[]);
		pass.draw(0..3, 0..1);
		drop(pass);
		self.shown = true;
	}
}
