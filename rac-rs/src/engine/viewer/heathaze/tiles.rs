//! Optional colour-only heat draw. Each fire is a rectangle, so the set
//! of fires in a tile is exactly the intersection of its X and Y lists.
//! A 32-pixel grid up to 4096 square needs only one KiB for both axes.
use super::{Plan, View, column_box, dot, screen_rect};
use crate::viewer::{GatedQueue, registry};

type Rect = [u32; 4];
type Axes = [[u32; 4]; 64];

pub(super) struct Tiles {
	pipe: wgpu::RenderPipeline,
	group: wgpu::BindGroup,
	buffer: wgpu::Buffer,
}

pub(super) struct Draw {
	pub pipe: wgpu::RenderPipeline,
	pub group: wgpu::BindGroup,
	pub rects: Vec<Rect>,
}

fn enabled() -> bool {
	crate::devtune::f32("heat_tiles", 0.) > 0.5
}

impl Tiles {
	pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat, scene: &wgpu::BindGroupLayout) -> Option<Self> {
		if !enabled() || std::env::var_os("RAC_WGSL_DIR").is_some() { return None; }
		let label = Some("heat tiles");
		// Share the colour, depth and heat arithmetic. Keep just one
		// fragment entry point in each compiled module.
		let (shared, _) = super::SHADER.split_once("@fragment fn fs_haze(")?;
		let src = format!("{shared}\n{}", include_str!("tiles.wgsl"));
		let shader = registry::shader(device, wgpu::ShaderModuleDescriptor {
			label, source: wgpu::ShaderSource::Wgsl(crate::devtune::wgsl("heat tiles", src.into())),
		});
		let layout = registry::group(device, &wgpu::BindGroupLayoutDescriptor {
			label, entries: &[wgpu::BindGroupLayoutEntry {
				binding: 0, visibility: wgpu::ShaderStages::FRAGMENT,
				ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
				count: None,
			}],
		});
		let pl = registry::layout(device, &wgpu::PipelineLayoutDescriptor {
			label, bind_group_layouts: &[Some(scene), Some(&layout)], immediate_size: 0,
		});
		let targets = [Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::COLOR })];
		let pipe = registry::render(device, &wgpu::RenderPipelineDescriptor {
			label, layout: Some(&pl),
			vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs_full"), compilation_options: Default::default(), buffers: &[] },
			fragment: Some(wgpu::FragmentState { module: &shader, entry_point: Some("fs_tiles"), compilation_options: Default::default(), targets: &targets }),
			primitive: Default::default(), depth_stencil: None, multisample: Default::default(), multiview_mask: None, cache: None,
		});
		let buffer = device.create_buffer(&wgpu::BufferDescriptor {
			label, size: std::mem::size_of::<Axes>() as u64, mapped_at_creation: false,
			usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
		});
		let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
			label, layout: &layout, entries: &[wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() }],
		});
		Some(Self { pipe, group, buffer })
	}

	pub fn prepare(&self, queue: &GatedQueue, v: &View, p: &Plan, amp: f32) -> Option<Draw> {
		if !enabled() || v.w > 4096 || v.h > 4096 || !(0.0..=4096.0).contains(&amp) || !regular(v) { return None; }
		let m = super::margin(amp);
		let mut axes = [[0u32; 4]; 64];
		let mut rects = Vec::with_capacity(p.cols.len().max(1));
		// Lava uses separate slab arithmetic. Never cull it by the fire bounds.
		if !p.lava.is_empty() { rects.push(p.rect); }
		for i in 0..p.cols.len() {
			let r = footprint(v, p, i, m).unwrap_or(p.rect);
			for a in 0..2 {
				for k in r[a] / 32..r[a + 2].div_ceil(32) {
					axes[32 * a + k as usize / 4][k as usize % 4] |= 1u32 << i;
				}
			}
			if p.lava.is_empty() { merge(&mut rects, r, m); }
		}
		queue.write_buffer(&self.buffer, 0, bytemuck::cast_slice(&axes));
		Some(Draw { pipe: self.pipe.clone(), group: self.group.clone(), rects })
	}
}

// Reject degenerate bases and large coordinate ranges. The shader adds a
// ray of length <= FADE_FAR to the eye. Bound the total axis drift well
// below the world padding used below, including rounding at the eye.
fn regular(v: &View) -> bool {
	let axes = [v.f, v.r, v.u];
	v.eye.iter().all(|x| x.abs() <= 8192.) && [v.tx, v.ty].iter().all(|x| (0.01..=4.).contains(x))
		&& axes.iter().all(|&a| (dot(a, a) - 1.).abs() <= 1e-5)
		&& [(v.f, v.r), (v.f, v.u), (v.r, v.u)].iter().all(|&(a, b)| dot(a, b).abs() <= 1e-5)
}

fn footprint(v: &View, p: &Plan, i: usize, margin: u32) -> Option<Rect> {
	let (lo, hi) = column_box(&p.cols[i]);
	if !lo.iter().chain(&hi).all(|x| x.is_finite()) { return None; }
	// In this range one world ULP is <= 1/1024, and axis drift over
	// 45 metres is < 0.002. Expand in world space before dividing by Z.
	let (lo, hi) = (lo.map(|x| x - 0.03125), hi.map(|x| x + 0.03125));
	let near = std::array::from_fn(|k| (if v.f[k] < 0. { hi[k] } else { lo[k] }) - v.eye[k]);
	if dot(near, v.f) <= 0.25 { return None; }
	let expanded = screen_rect(v, lo, hi)?;
	let base = p.projected[i];
	let mut r = p.rect;
	for a in 0..2 {
		let low = expanded[a].min(base[a]).floor() as u32;
		let high = expanded[a + 2].max(base[a + 2]).ceil() as u32;
		r[a] = r[a].max(low.saturating_sub(margin));
		r[a + 2] = r[a + 2].min(high.saturating_add(margin));
		if r[a] >= r[a + 2] { return None; }
	}
	Some(r)
}

// Merge through transitive overlap, including each copy's displacement
// margin. No scissor shares a pixel, even after bridging two earlier groups.
fn merge(rects: &mut Vec<Rect>, mut r: Rect, margin: u32) {
	while let Some(i) = rects.iter().position(|q| (0..2).all(|a|
		q[a] <= r[a + 2] + 2 * margin && r[a] <= q[a + 2] + 2 * margin))
	{
		let q = rects.swap_remove(i);
		r = [r[0].min(q[0]), r[1].min(q[1]), r[2].max(q[2]), r[3].max(q[3])];
	}
	rects.push(r);
}
