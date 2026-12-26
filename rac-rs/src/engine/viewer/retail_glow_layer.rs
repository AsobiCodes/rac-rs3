//! [b14 G, b18 G4] R&C3's tie gloss / glow layers (the pack's `GlowRun`s with `layer` set, rac3/tie_gloss.rs). On the PS2 a tie
//! class whose last material sets GS ALPHA 0x58 (Cs * Ad + Cd) or 0x68 (Cs * FIX + Cd) has some packets drawn a second time with
//! that material: the layer texel x the weight (0x58: the frame alpha the base draw left = the base texel's raw alpha, 0x68:
//! FIX), added at every pixel (no DATE). The layer's texture coordinates are a per-frame REFLECTION MAP the EE computes per
//! vertex: n = the vertex normal, V = the unit eye vector (A: to the instance origin, B: to the
//! vertex), R = V - 2 (V . n) n in the camera's frame (right, down, forward), ST = 0.5 + 0.3 R.xy (B: 0.5 + (0.48, -0.48) R.xy).
//! Here each face carries its base uv, its world normal and the instance origin (`GlossVert`); `vs_gloss` computes the ST with
//! the frame's eye and camera basis, `fs_gloss` weighs the layer texel at the ST by the run's weight texture at the base uv and
//! adds it over the level picture where the face is the scene's front surface, before the glow chain copies the picture.
//! [b19 G] Both reads are at the GS mip level the PS2 picks (TEX1 LCM 0, LINEAR_MIPMAP_NEAREST: LOD = log2(32 vz) + K, nearest
//! level, capped at the chain's top level; the engine's `gs_level`): the PS2 draws the base at that level, so the frame alpha
//! the layer weighs by is the authored MIP's raw alpha, far lower than level 0's on level 22's distant cables / spikes (GSPIX
//! b19 runs g19_px3 / g19_px4: base level 2, frame alpha 0 on the spike texels whose level 0 alpha is 0xff). The front-surface
//! test is the PS2's ZTST GEQUAL against the base's own depth (TEST 0x5340b): a tolerance of the face's depth slope, so the
//! back faces of thin cables add nothing.
//! Off for every game whose pack feeds no layer runs (R&C1 / R&C2).

use super::*;

/// [b18 G4] One vertex of a layer face: world position, the BASE texture coordinate (the weight texture's), the world normal and
/// the eye-vector source: `o.xyz` = the instance origin, `o.w` = the generator (0 = A: eye to `o.xyz`, ST 0.5 + 0.3 R.xy; 1 = B:
/// eye to the vertex, ST 0.5 + (0.48, -0.48) R.xy). [b19 G] `km` = the material's TEX1 K (mip units), the weight chain's and the
/// layer chain's top level (0 = level 0 only), unused.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Debug, PartialEq)]
pub struct GlossVert {
	pub pos: [f32; 3],
	pub uv: [f32; 2],
	pub n: [f32; 3],
	pub o: [f32; 4],
	pub km: [f32; 4],
}

/// [b18 G4] A run's layer: the layer texture (`rgba`, `w` x `h`, GS clamp per axis) and the faces (a triangle list). The run's own
/// picture (`GlowRun::rgba`) is the WEIGHT texture: its alpha byte = the GS weight (0x80 = 1.0; 0x58: the base texel's raw
/// alpha, sampled at the base uv with the run's clamp; 0x68: FIX in a 1 x 1 picture). [b19 G] `weight_mips` / `mips` = the
/// authored levels 1.. of the weight and the layer picture (each half the size of the one before; empty = level 0 only).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GlossLayer {
	pub w: u32,
	pub h: u32,
	pub rgba: Vec<[u8; 4]>,
	pub clamp: [bool; 2],
	pub verts: Vec<GlossVert>,
	pub weight_mips: Vec<Vec<[u8; 4]>>,
	pub mips: Vec<Vec<[u8; 4]>>,
}

/// The frame's eye and camera basis for `vs_gloss`.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Debug, PartialEq)]
struct LayerU {
	eye: [f32; 4],
	right: [f32; 4],
	down: [f32; 4],
}

pub(crate) const GLOSS_WGSL: &str = r#"
struct GU { vp: mat4x4<f32>, p: vec4<f32>, k: vec4<f32> };
struct LU { eye: vec4<f32>, right: vec4<f32>, down: vec4<f32> };
@group(0) @binding(0) var<uniform> g: GU;
@group(0) @binding(1) var zs: texture_depth_multisampled_2d;
@group(1) @binding(0) var tw: texture_2d<f32>;
@group(1) @binding(1) var sw: sampler;
@group(1) @binding(2) var tl: texture_2d<f32>;
@group(1) @binding(3) var sl: sampler;
@group(2) @binding(0) var<uniform> lu: LU;

struct LO { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32>, @location(1) st: vec2<f32>, @location(2) vz: f32, @location(3) @interpolate(flat) km: vec4<f32> };

// As the level shader's `world_clip` (viewer.rs SHADER, retail_glow.rs SRC_WGSL): the same depth as the scene's.
fn world_clip(m: mat4x4<f32>, p: vec3<f32>) -> vec4<f32> {
	var c = m * vec4<f32>(p, 1.0);
	let wr = vec4<f32>(m[0][3], m[1][3], m[2][3], m[3][3]);
	let zr = vec4<f32>(m[0][2], m[1][2], m[2][2], m[3][2]);
	let ww = dot(wr.xyz, wr.xyz);
	if (ww > 1.0e-6) {
		let a = dot(zr.xyz, wr.xyz) / ww;
		let d = zr.xyz - a * wr.xyz;
		if (dot(d, d) <= 1.0e-10 * ww) {
			c.z = a * c.w + (zr.w - a * wr.w);
		}
	}
	return c;
}

// The layer ST of the PS2's VU0 reflection map (module doc): V and n in world space, R projected on the camera's right / down.
fn gloss_st(p: vec3<f32>, n: vec3<f32>, o: vec4<f32>) -> vec2<f32> {
	let b = o.w > 0.5;
	let v = normalize(select(o.xyz, p, b) - lu.eye.xyz);
	let nn = n * inverseSqrt(max(dot(n, n), 1.0e-12));
	let r = v - 2.0 * dot(v, nn) * nn;
	let k = select(vec2<f32>(0.3, 0.3), vec2<f32>(0.48, -0.48), b);
	return vec2<f32>(0.5) + k * vec2<f32>(dot(r, lu.right.xyz), dot(r, lu.down.xyz));
}

@vertex
fn vs_gloss(@location(0) p: vec3<f32>, @location(1) uv: vec2<f32>, @location(2) n: vec3<f32>, @location(3) o: vec4<f32>, @location(4) km: vec4<f32>) -> LO {
	var out: LO;
	out.pos = world_clip(g.vp, p);
	out.uv = uv;
	out.st = gloss_st(p, n, o);
	out.vz = out.pos.w;
	out.km = km;
	return out;
}

// The GS level of TEX1 LCM 0 / LINEAR_MIPMAP_NEAREST (the level shader's `gs_level`, Classic): LOD = log2(32 vz) + K, level 0 at
// LOD <= 0, else the nearest level capped at the chain's top `mxl`. `vz` rides as a varying (not `pos.w`, whose meaning differs
// between Vulkan and DirectX 12, texfilter.rs).
fn gs_level(vz: f32, k: f32, mxl: f32) -> f32 {
	let lod = log2(32.0 * max(vz, 1.0e-6)) + k;
	return select(0.0, min(floor(lod + 0.5), mxl), lod > 0.0);
}

// Cs = the layer texel x the vertex colour 0xff (>> 7, capped), x the weight (alpha byte / 0x80), capped as the GS does; added
// where the face is the scene's front surface (`g.k.zw` = the level picture's size): the PS2's ZTST GEQUAL against the base's
// own depth, here within the face's depth slope over a pixel (the scene's depth is read at sample 0, off the pixel centre),
// so a thin cable's back face adds nothing (review 18 A m2: the glow's 2 % tolerance added it twice).
@fragment
fn fs_gloss(i: LO) -> @location(0) vec4<f32> {
	let size = vec2<f32>(textureDimensions(zs));
	let tol = 1.5 * fwidth(i.pos.z) + 2.0e-6;
	let q = clamp(vec2<i32>(i.pos.xy / g.k.zw * size), vec2<i32>(0), vec2<i32>(size) - vec2<i32>(1));
	let z = textureLoad(zs, q, 0);
	// The static layer buffer includes hidden and out-of-LOD instances.
	// A highlight also needs its base to have actually written scene depth.
	if (abs(i.pos.z - z) > tol) { discard; }
	let w = textureSampleLevel(tw, sw, i.uv, gs_level(i.vz, i.km.x, i.km.y)).a * (255.0 / 128.0);
	let l = min(textureSampleLevel(tl, sl, i.st, gs_level(i.vz, i.km.x, i.km.z)).rgb * (255.0 / 128.0), vec3<f32>(1.0));
	return vec4<f32>(min(l * w, vec3<f32>(1.0)), 0.0);
}
"#;

/// The layer faces of the level: one vertex buffer, per run its (weight, layer) textures and vertex range.
struct Src {
	vb: wgpu::Buffer,
	runs: Vec<(wgpu::BindGroup, std::ops::Range<u32>)>,
}

/// The layer module, its layouts and the uniform of the eye and camera basis.
struct GPipes {
	module: wgpu::ShaderModule,
	tex_layout: wgpu::BindGroupLayout,
	pl: wgpu::PipelineLayout,
	ubuf: wgpu::Buffer,
	ubind: wgpu::BindGroup,
}

/// The layer faces of the level and the add pipeline (made for the level picture's format and sample count).
#[derive(Default)]
pub(super) struct Layers {
	src: Option<Src>,
	gp: Option<GPipes>,
	pipe: Option<((wgpu::TextureFormat, u32), wgpu::RenderPipeline)>,
}

/// Colour added (One / One), the target's alpha kept (the frame alpha the HUD / overlay passes read).
const ADD: wgpu::BlendState = wgpu::BlendState {
	color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add },
	alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Zero, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add },
};

/// The vertex attributes of `GlossVert` (offsets in list order: 0, 12, 20, 32, 48).
const ATTRS: [wgpu::VertexAttribute; 5] = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Float32x3, 3 => Float32x4, 4 => Float32x4];

impl GPipes {
	fn new(device: &wgpu::Device, p: &Pipes) -> GPipes {
		let frag = wgpu::ShaderStages::FRAGMENT;
		let tex = |binding| wgpu::BindGroupLayoutEntry { binding, visibility: frag, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None };
		let smp = |binding| wgpu::BindGroupLayoutEntry { binding, visibility: frag, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None };
		let tex_layout = crate::viewer::registry::group(&device, &wgpu::BindGroupLayoutDescriptor { label: Some("retail gloss layer textures"), entries: &[tex(0), smp(1), tex(2), smp(3)] });
		let u_layout = crate::viewer::registry::group(&device, &wgpu::BindGroupLayoutDescriptor {
			label: Some("retail gloss layer camera"),
			entries: &[wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::VERTEX, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None }],
		});
		let pl = crate::viewer::registry::layout(&device, &wgpu::PipelineLayoutDescriptor { label: Some("retail gloss layer"), bind_group_layouts: &[Some(&p.src_layout), Some(&tex_layout), Some(&u_layout)], immediate_size: 0 });
		let module = crate::viewer::registry::shader(&device, wgpu::ShaderModuleDescriptor { label: Some("retail gloss layer"), source: wgpu::ShaderSource::Wgsl(crate::devtune::wgsl("retail gloss layer", std::borrow::Cow::Borrowed(GLOSS_WGSL))) });
		let ubuf = device.create_buffer(&wgpu::BufferDescriptor { label: Some("retail gloss layer camera"), size: std::mem::size_of::<LayerU>() as u64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
		let ubind = device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("retail gloss layer camera"), layout: &u_layout, entries: &[wgpu::BindGroupEntry { binding: 0, resource: ubuf.as_entire_binding() }] });
		GPipes { module, tex_layout, pl, ubuf, ubind }
	}
}

/// The add pipeline of the layer faces into a target of `format` with `count` samples (no depth attachment: `fs_gloss` tests
/// the scene's depth itself).
fn pipeline(device: &wgpu::Device, gp: &GPipes, (format, count): (wgpu::TextureFormat, u32)) -> wgpu::RenderPipeline {
	crate::viewer::registry::render(&device, &wgpu::RenderPipelineDescriptor {
		label: Some("retail gloss layer"),
		layout: Some(&gp.pl),
		vertex: wgpu::VertexState {
			module: &gp.module,
			entry_point: Some("vs_gloss"),
			compilation_options: Default::default(),
			buffers: &[Some(wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<GlossVert>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &ATTRS })],
		},
		fragment: Some(wgpu::FragmentState { module: &gp.module, entry_point: Some("fs_gloss"), compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format, blend: Some(ADD), write_mask: wgpu::ColorWrites::COLOR })] }),
		primitive: Default::default(),
		depth_stencil: None,
		multisample: wgpu::MultisampleState { count, ..Default::default() },
		multiview_mask: None,
		cache: None,
	})
}

/// The levels of a picture `rgba` of `w` x `h` and its authored `mips` that can be uploaded: level k is (w >> k) x (h >> k) (at
/// least 1) and must hold that many texels; the chain stops at the first that does not, and at the texture's own limit
/// `floor(log2(max(w, h))) + 1` levels [b20 F2, review 19 A n2: a 4 x 4 picture with 4 authored levels asked for 5].
fn levels<'a>((w, h): (u32, u32), rgba: &'a [[u8; 4]], mips: &'a [Vec<[u8; 4]>]) -> Vec<(u32, u32, &'a [[u8; 4]])> {
	let mut out = vec![(w, h, rgba)];
	let max_mips = (32 - w.max(h).max(1).leading_zeros()) as usize;
	for (k, m) in mips.iter().take(max_mips - 1).enumerate() {
		let (mw, mh) = ((w >> (k + 1)).max(1), (h >> (k + 1)).max(1));
		if m.len() != (mw * mh) as usize {
			break;
		}
		out.push((mw, mh, m.as_slice()));
	}
	out
}

/// A picture (`rgba` of `w` x `h` and its authored `mips`, GS clamp per axis) as a texture view and its sampler (linear within
/// a level, the nearest level: GS LINEAR_MIPMAP_NEAREST).
fn texture(device: &wgpu::Device, queue: &presenter::GatedQueue, (w, h): (u32, u32), rgba: &[[u8; 4]], mips: &[Vec<[u8; 4]>], clamp: [bool; 2]) -> (wgpu::TextureView, wgpu::Sampler) {
	let lv = levels((w, h), rgba, mips);
	let size = wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 };
	let tex = device.create_texture(&wgpu::TextureDescriptor { label: Some("retail gloss layer texture"), size, mip_level_count: lv.len() as u32, sample_count: 1, dimension: wgpu::TextureDimension::D2, format: FORMAT, usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST, view_formats: &[] });
	for (k, &(mw, mh, px)) in lv.iter().enumerate() {
		let at = wgpu::TexelCopyTextureInfo { texture: &tex, mip_level: k as u32, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All };
		queue.write_texture(at, bytemuck::cast_slice(px), wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * mw), rows_per_image: Some(mh) }, wgpu::Extent3d { width: mw, height: mh, depth_or_array_layers: 1 });
	}
	let mode = |clamp| if clamp { wgpu::AddressMode::ClampToEdge } else { wgpu::AddressMode::Repeat };
	let sampler = device.create_sampler(&wgpu::SamplerDescriptor { label: Some("retail gloss layer texture"), address_mode_u: mode(clamp[0]), address_mode_v: mode(clamp[1]), mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, mipmap_filter: wgpu::MipmapFilterMode::Nearest, ..Default::default() });
	(tex.create_view(&Default::default()), sampler)
}

/// Whether a run is a drawable layer: both pictures whole and faces present.
pub(super) fn usable(r: &GlowRun) -> bool {
	let Some(l) = r.layer.as_ref() else { return false };
	r.w > 0 && r.h > 0 && r.rgba.len() == (r.w * r.h) as usize && l.w > 0 && l.h > 0 && l.rgba.len() == (l.w * l.h) as usize && !l.verts.is_empty()
}

/// The camera's right and down directions in world space from the view-projection `vp` (column-major, wgpu clip y up): right
/// is the direction that moves neither clip y nor w (cross of their rows), signed to raise clip x; down likewise, signed to
/// lower clip y. Exact for any perspective, off-centre or jittered (rows 0 / 1 only mix in row 2 / 3 there).
pub(super) fn basis(vp: &[[f32; 4]; 4]) -> ([f32; 3], [f32; 3]) {
	let row = |r: usize| [vp[0][r], vp[1][r], vp[2][r]];
	let cross = |a: [f32; 3], b: [f32; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
	let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
	let unit = |a: [f32; 3], s: f32| {
		let l = dot(a, a).sqrt();
		if l > 0.0 { a.map(|c| c * s / l) } else { a }
	};
	let (r0, r1, r3) = (row(0), row(1), row(3));
	let right = cross(r1, r3);
	let down = cross(r0, r3);
	(unit(right, if dot(right, r0) < 0.0 { -1.0 } else { 1.0 }), unit(down, if dot(down, r1) > 0.0 { -1.0 } else { 1.0 }))
}

impl Layers {
	/// Whether the level has layer faces.
	pub(super) fn on(&self) -> bool {
		self.src.is_some()
	}

	/// The layout of the runs' pictures, the faces and the runs (mirror_layer.rs).
	pub(super) fn faces(&self) -> Option<(&wgpu::BindGroupLayout, &wgpu::Buffer, &[(wgpu::BindGroup, std::ops::Range<u32>)])> {
		Some((&self.gp.as_ref()?.tex_layout, &self.src.as_ref()?.vb, &self.src.as_ref()?.runs))
	}

	/// No layer faces (a new level).
	pub(super) fn clear(&mut self) {
		self.src = None;
	}

	/// The level's layer runs (none: off).
	pub(super) fn set(&mut self, device: &wgpu::Device, queue: &presenter::GatedQueue, p: &Pipes, runs: &[&GlowRun]) {
		self.src = None;
		let runs: Vec<(&GlowRun, &GlossLayer)> = runs.iter().filter(|r| usable(r)).filter_map(|r| Some((*r, r.layer.as_ref()?))).collect();
		if runs.is_empty() {
			return;
		}
		let gp = self.gp.get_or_insert_with(|| GPipes::new(device, p));
		let all: Vec<GlossVert> = runs.iter().flat_map(|(_, l)| l.verts.iter().copied()).collect();
		let vb = device.create_buffer(&wgpu::BufferDescriptor { label: Some("retail gloss layer"), size: std::mem::size_of_val(&all[..]) as u64, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
		queue.write_buffer(&vb, 0, bytemuck::cast_slice(&all));
		let mut first = 0u32;
		let mut out = Vec::new();
		for (r, l) in runs {
			let (wv, ws) = texture(device, queue, (r.w, r.h), &r.rgba, &l.weight_mips, r.clamp);
			let (lv, ls) = texture(device, queue, (l.w, l.h), &l.rgba, &l.mips, l.clamp);
			let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
				label: Some("retail gloss layer textures"),
				layout: &gp.tex_layout,
				entries: &[
					wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&wv) },
					wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&ws) },
					wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&lv) },
					wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&ls) },
				],
			});
			out.push((bind, first..first + l.verts.len() as u32));
			first += l.verts.len() as u32;
		}
		self.src = Some(Src { vb, runs: out });
	}

	/// Adds the layers over `view` (the level picture, as the level pass left it; no pass may be open). `bind` = the mark
	/// pipeline's group 0 (uniforms with `k.zw` = the picture's size, the scene's depth); `u` = the frame's camera.
	pub(super) fn draw(&mut self, device: &wgpu::Device, queue: &presenter::GatedQueue, enc: &mut wgpu::CommandEncoder, view: &wgpu::TextureView, bind: &wgpu::BindGroup, u: &Uniforms) {
		let (Some(src), Some(gp)) = (self.src.as_ref(), self.gp.as_ref()) else { return };
		let t = view.texture();
		let key = (t.format(), t.sample_count());
		if self.pipe.as_ref().is_none_or(|(k, _)| *k != key) {
			self.pipe = Some((key, pipeline(device, gp, key)));
		}
		let Some((_, pipe)) = self.pipe.as_ref() else { return };
		let (right, down) = basis(&u.view_proj);
		let lu = LayerU { eye: [u.eye[0], u.eye[1], u.eye[2], 0.0], right: [right[0], right[1], right[2], 0.0], down: [down[0], down[1], down[2], 0.0] };
		queue.write_buffer(&gp.ubuf, 0, bytemuck::bytes_of(&lu));
		let keep = wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store };
		let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
			label: Some("retail gloss layer"),
			color_attachments: &[Some(wgpu::RenderPassColorAttachment { view, resolve_target: None, depth_slice: None, ops: keep })],
			depth_stencil_attachment: None,
			timestamp_writes: None,
			occlusion_query_set: None,
			multiview_mask: None,
		});
		pass.set_pipeline(pipe);
		pass.set_bind_group(0, bind, &[]);
		pass.set_bind_group(2, &gp.ubind, &[]);
		pass.set_vertex_buffer(0, src.vb.slice(..));
		for (tex, range) in &src.runs {
			pass.set_bind_group(1, tex, &[]);
			pass.draw(range.clone(), 0..1);
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_layer_shader_validates_and_layers_start_off() {
		let m = naga::front::wgsl::parse_str(GLOSS_WGSL).expect("wgsl parse");
		naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all()).validate(&m).expect("wgsl validate");
		assert!(GLOSS_WGSL.contains("fn vs_gloss(") && GLOSS_WGSL.contains("fn fs_gloss("));
		assert!(Layers::default().src.is_none() && !Layers::default().on());
	}

	/// The blend adds the colour and keeps the target's alpha.
	#[test]
	fn the_blend_adds_colour_only() {
		assert_eq!((ADD.color.src_factor, ADD.color.dst_factor), (wgpu::BlendFactor::One, wgpu::BlendFactor::One));
		assert_eq!((ADD.alpha.src_factor, ADD.alpha.dst_factor), (wgpu::BlendFactor::Zero, wgpu::BlendFactor::One));
	}

	/// The pipeline's attributes sit where the struct keeps its fields.
	#[test]
	fn the_vertex_layout_is_the_struct() {
		assert_eq!(std::mem::size_of::<GlossVert>(), 64);
		assert_eq!(ATTRS.map(|a| (a.shader_location, a.offset)), [(0, 0), (1, 12), (2, 20), (3, 32), (4, 48)]);
		let v = GlossVert { pos: [1.0, 2.0, 3.0], uv: [4.0, 5.0], n: [6.0, 7.0, 8.0], o: [9.0, 10.0, 11.0, 12.0], km: [13.0, 14.0, 15.0, 16.0] };
		let f: &[f32] = bytemuck::cast_slice(std::slice::from_ref(&v));
		assert_eq!(f, (1..=16).map(|x| x as f32).collect::<Vec<_>>());
	}

	/// The basis of a camera looking down world +y with world +x to the right and world -z down on the screen, with a
	/// perspective (and an off-centre shift in rows 0 / 1, as a jitter): right = +x, down = -z whatever the shift.
	#[test]
	fn basis_finds_right_and_down() {
		// view rows: x_v = world x, y_v (up) = world z, z_v (depth) = world y; clip x = 2 x_v + 0.1 w, y = 3 y_v - 0.2 w, w = z_v.
		let rows: [[f32; 4]; 4] = [[2.0, 0.1, 0.0, 0.0], [0.0, -0.2, 3.0, 0.0], [0.0, 1.0, 0.0, -0.5], [0.0, 1.0, 0.0, 0.0]];
		let vp: [[f32; 4]; 4] = std::array::from_fn(|c| std::array::from_fn(|r| rows[r][c]));
		let (right, down) = basis(&vp);
		assert!((right[0] - 1.0).abs() < 1e-6 && right[1].abs() < 1e-6 && right[2].abs() < 1e-6, "{right:?}");
		assert!(down[0].abs() < 1e-6 && down[1].abs() < 1e-6 && (down[2] + 1.0).abs() < 1e-6, "{down:?}");
	}

	#[test]
	fn a_run_without_a_whole_layer_is_not_drawn() {
		let l = GlossLayer { w: 1, h: 1, rgba: vec![[1; 4]], clamp: [false; 2], verts: vec![GlossVert::zeroed(); 3], ..Default::default() };
		let run = |layer| GlowRun { w: 1, h: 1, rgba: vec![[0; 4]], clamp: [false; 2], verts: Vec::new(), layer, ties: Vec::new() };
		assert!(usable(&run(Some(l.clone()))));
		assert!(!usable(&run(None)));
		assert!(!usable(&run(Some(GlossLayer { verts: Vec::new(), ..l.clone() }))));
		assert!(!usable(&run(Some(GlossLayer { rgba: Vec::new(), ..l }))));
	}

	/// [b19 G] The mip chain keeps each authored level of the right size and stops at the first that is not (a 4 x 2 picture:
	/// 2 x 1, 1 x 1, then a wrong 1 x 1 of 2 texels).
	#[test]
	fn levels_keep_whole_authored_mips() {
		let (l0, l1, l2, bad) = (vec![[0u8; 4]; 8], vec![[1u8; 4]; 2], vec![[2u8; 4]; 1], vec![[3u8; 4]; 2]);
		let mips = vec![l1.clone(), l2.clone(), bad, l2.clone()];
		let lv = levels((4, 2), &l0, &mips);
		assert_eq!(lv.iter().map(|l| (l.0, l.1, l.2.len())).collect::<Vec<_>>(), [(4, 2, 8), (2, 1, 2), (1, 1, 1)]);
		assert_eq!(levels((4, 2), &l0, &[]).len(), 1);
		assert_eq!(levels((4, 2), &l0, &[vec![[0u8; 4]; 3]]).len(), 1);
		// [b20 F2, review 19 A n2] a 4 x 4 picture holds 3 levels (4, 2, 1), whatever more is authored; 1 x 1 holds 1.
		let (q0, q1) = (vec![[0u8; 4]; 16], vec![[1u8; 4]; 4]);
		assert_eq!(levels((4, 4), &q0, &[q1, l2.clone(), l2.clone(), l2.clone()]).len(), 3);
		assert_eq!(levels((1, 1), &l2, &[l2.clone(), l2.clone()]).len(), 1);
	}

	/// [b19 G] The shader picks the GS level as the level shader's `gs_level` (Classic) and tests the front surface by the
	/// face's depth slope, not the glow's 2 % tolerance (review 18 A m2).
	#[test]
	fn the_shader_reads_gs_levels_and_a_tight_depth() {
		assert!(GLOSS_WGSL.contains("log2(32.0 * max(vz, 1.0e-6)) + k") && GLOSS_WGSL.contains("min(floor(lod + 0.5), mxl), lod > 0.0"));
		assert!(GLOSS_WGSL.contains("1.5 * fwidth(i.pos.z)") && !GLOSS_WGSL.contains("g.p.x"));
	}
}

pub(super) fn boot(device:&wgpu::Device,p:&Pipes,f:wgpu::TextureFormat,n:u32) {
    let gp=GPipes::new(device,p);
    let _=pipeline(device,&gp,(f,n));
}
