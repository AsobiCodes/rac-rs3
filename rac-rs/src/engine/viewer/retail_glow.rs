//! [PC] The retail glow of a game whose world marks its lamps in the frame alpha (R&C3: our notes "The retail glow
//! (bloom) chain"). On the PS2 the opaque world draws whose texel alpha is above 0x80 leave that alpha in the frame; at the end
//! of the frame the game shrinks the scene into a 256 x 256 buffer (only the pixels whose frame alpha passes), blurs it through
//! 128 and 64 pixel wide buffers and adds the result back over the whole picture: lamps turn brighter and get a soft halo.
//! The native world never passes the software GS, so that chain sees no world lamps. Here the pack hands over the world faces
//! whose texture holds such texels (`GlowRun`, the texture with its RAW alpha). Each frame the level picture is copied, the
//! faces mark their pixels in a small copy of it (tested against the scene's depth) and the PS2's own chain runs on that copy,
//! step for step (`STEPS`); the result is added over the level picture before the HUD.
//! Off for every game whose pack feeds no runs (`Gpu::set_retail_glow`); `RAC_GLOW=0` = off. `RAC_TUNE`: `glow_tap` (the
//! weight of each of the four taps of the two widening steps, retail 50 / 128), `glow_gain` (the final add, retail 1.0),
//! `glow_ztol`, `glow_aref`.

use super::*;

/// [b14 G] R&C3's tie gloss / glow layers (`GlowRun::layer`): added over the level picture before the glow reads it.
#[path = "retail_glow_layer.rs"]
mod layer;
pub use layer::{GlossLayer, GlossVert};
#[cfg(test)]
pub(crate) use layer::GLOSS_WGSL;
/// The same marks as light of the new scenery (`RAC_LAMP_SHINE`).
#[path = "lamp_shine.rs"]
mod shine;
pub(in crate::viewer) use shine::Front;
pub use shine::GLEAM;
/// The lit faces of scenery the game moves.
#[path = "mirror_layer.rs"]
mod mirror;
#[cfg(test)]
pub(crate) use mirror::MIRROR_WGSL;
#[path = "lamp_ties.rs"]
mod ties;

/// The marked scene copy's size, whatever the picture's size and shape: the PS2 shrinks its whole scene (512 x 448, 4:3 or
/// 16:9) into 256 x 256, so the glow is wider on a wide picture. The chain's buffers have 1/2, 1/4 and 1/8 of it.
const SRC: (u32, u32) = (512, 512);
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
/// (the weight of one tap of the widening steps: GS ALPHA FIX 0x32 / 0x80, the final add: FIX 0x80 / 0x80).
const K: [f32; 2] = [50.0 / 128.0, 1.0];
/// A glow fragment is hidden when it lies more than this share of its distance behind the scene's depth.
const Z_TOL: f32 = 0.02;
/// The raw texel alpha (x / 255) a glow texel must pass: above 0x80 with a margin for the filter.
const A_REF: f32 = 130.0 / 255.0;

/// The chain's buffers: the marked scene copy, then the PS2's 256 / 128 / 64 wide buffers (two or three of each size).
const S: usize = 0;
const L0: usize = 1;
const L0B: usize = 2;
const L1A: usize = 3;
const L1B: usize = 4;
const L2A: usize = 5;
const L2B: usize = 6;
const L2C: usize = 7;
/// Each buffer's size as a right shift of the marked scene copy's.
const SHIFT: [u32; 8] = [0, 1, 1, 2, 2, 3, 3, 3];

/// The fragment entries of the full-screen steps (index into `Pipes::full`).
const FS: [&str; 6] = ["fs_scene", "fs_shrink", "fs_box", "fs_a", "fs_b", "fs_tap4"];
const SHRINK: usize = 1;
const BOX: usize = 2;
const A: usize = 3;
const B: usize = 4;
const TAP4: usize = 5;

/// The PS2's chain after the marked scene copy [C: our notes, runs gl40pa / gl40pd]: (step, from, into).
/// Shrink (marked pixels only), halve, one half-texel pass, halve, three half-texel pass pairs, two widening steps of four
/// taps (x 50 / 128 each: the gain), double twice, one half-texel pass pair.
const STEPS: [(usize, usize, usize); 16] = [
	(SHRINK, S, L0),
	(BOX, L0, L1A),
	(A, L1A, L1B),
	(BOX, L1B, L2A),
	(A, L2A, L2B),
	(B, L2B, L2A),
	(A, L2A, L2B),
	(B, L2B, L2A),
	(A, L2A, L2B),
	(B, L2B, L2A),
	(TAP4, L2A, L2B),
	(TAP4, L2B, L2C),
	(BOX, L2C, L1A),
	(BOX, L1A, L0),
	(A, L0, L0B),
	(B, L0B, L0),
];

/// Alpha of a corner whose colour is the lamp's final one (`lamp_shine.rs`: `told`), as if the game set it now.
pub const TOLD: u8 = 255;
/// One vertex of a glow face: world position, texture coordinate.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Debug, PartialEq)]
pub struct GlowVert {
	pub pos: [f32; 3],
	pub uv: [f32; 2],
	/// The game's vertex colour (128 = the picture's own): a dark one is a dark lamp. Byte 3 = how far the new scenery may stand in front
	/// (lamp_reach.rs, low 7 bits, steps of 3 mm; 0 = not measured); its top bit = the game sets the colour while the level runs (`Gpu::tint_ties`).
	pub col: [u8; 4],
}

/// The glow faces of one texture: the picture (`rgba`: colour + the RAW texel alpha, 0x80 = opaque), its GS clamp per axis
/// and the faces as a triangle list.
pub struct GlowRun {
	pub w: u32,
	pub h: u32,
	pub rgba: Vec<[u8; 4]>,
	pub clamp: [bool; 2],
	pub verts: Vec<GlowVert>,
	/// [b14 G, b18 G4] A tie gloss / glow layer (retail_glow_layer.rs): `rgba` / `clamp` are the WEIGHT texture (alpha byte, sampled
	/// at the faces' base uv), the layer holds its texture and the faces; `verts` is unused. Such a run marks no glow.
	pub layer: Option<GlossLayer>,
	/// The faces of `verts` that belong to a tie: (tie of the scene, vertices). They follow a tie the game moves (lamp_ties.rs).
	pub ties: Vec<(u32, std::ops::Range<u32>)>,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct GlowU {
	vp: [[f32; 4]; 4],
	/// (depth tolerance, alpha reference, the marked scene copy's width, height).
	p: [f32; 4],
	/// (tap weight, final gain, the level picture's width, height: the layer pass's depth lookup).
	k: [f32; 4],
	/// [b75 FX2] The sky's camera (the level camera without translation, as the sky draw): `vs_sky_src`.
	svp: [[f32; 4]; 4],
	/// [b75 GL] The GS overlay's rectangle in the window (x0, y0, x1, y1 as shares of the window, y down; `fs_ovl`).
	o: [f32; 4],
}

struct Src {
	/// The faces as they lie in `vb`, at their place in the level file, and which measurement their reach is from (`take_reach`).
	faces: Vec<GlowVert>,
	reach: u32,
	ties: Vec<ties::Lit>,
	vb: wgpu::Buffer,
	runs: Vec<(wgpu::BindGroup, std::ops::Range<u32>)>,
}

/// This field's mark faces without a texture (`Gpu::set_glow_marks`): the buffer, the vertices in use, the alpha ramp texture.
/// [b75 GL] This frame's glow sources of the GS overlay (`Gpu::set_retail_overlay_glow`): RGBA8 of the overlay's size, alpha 0 = no
/// source, else 1 + see-through share x 254 (gsfull gs_bloom.rs `glow_sources`).
struct OvlSrc {
	tex: wgpu::Texture,
	bind: wgpu::BindGroup,
	on: bool,
}

struct Marks {
	vb: wgpu::Buffer,
	n: u32,
	ramp: wgpu::BindGroup,
}

/// The texture coordinate of a mark vertex (`Gpu::set_glow_marks`) whose pixel gets the frame alpha `alpha` (in bytes) on
/// the PS2: the ramp texture (alpha 0 at u 0.25, 1 at u 0.75) reads just under the mark test's reference at 0x80 and above
/// it from 0x81 on, so the faces glow where the interpolated frame alpha is above 0x80. The quarter step keeps both sides
/// firm under a sampler that filters with 8-bit weights.
pub fn mark_uv(alpha: f32) -> [f32; 2] {
	[0.25 + 0.5 * ((alpha - 128.25) / 255.0 + A_REF).clamp(0.0, 1.0), 0.5]
}

struct Pipes {
	src_layout: wgpu::BindGroupLayout,
	tex_layout: wgpu::BindGroupLayout,
	blur_layout: wgpu::BindGroupLayout,
	blur_module: wgpu::ShaderModule,
	/// The faces' mark (alpha only) into the marked scene copy.
	src: wgpu::RenderPipeline,
	/// [b75 FX2] The same for the sky shells (`vs_sky_src`).
	sky_src: wgpu::RenderPipeline,
	/// [b75 GL] The GS overlay's glow sources into the marked scene copy (`fs_ovl`).
	ovl_src: wgpu::RenderPipeline,
	full: [wgpu::RenderPipeline; 6],
	ubuf: wgpu::Buffer,
	linear: wgpu::Sampler,
}

struct Targets {
	/// The picture's width, height and format the targets were made for.
	key: (u32, u32, wgpu::TextureFormat),
	/// The single-sample copy of the level picture and its bind group.
	scene: wgpu::TextureView,
	scene_bind: wgpu::BindGroup,
	views: [wgpu::TextureView; 8],
	binds: [wgpu::BindGroup; 8],
}

struct Comp {
	key: (wgpu::TextureFormat, u32, wgpu::TextureFormat),
	pipe: wgpu::RenderPipeline,
}

/// [b14 G] This field's textured glow faces of moving objects (`Gpu::set_glow_dyn`; R&C3: Clank's eyes, moby lamps): the pack's
/// textures by its own key (uploaded once, `Gpu::set_glow_texture`), the vertices and each texture's vertex range.
#[derive(Default)]
struct Dyn {
	tex: std::collections::HashMap<u64, wgpu::BindGroup>,
	vb: Option<wgpu::Buffer>,
	draws: Vec<(u64, std::ops::Range<u32>)>,
}

/// [b14 G] The vertex range of each draw of `draws` (texture key, vertex count; consecutive in a list of `total` vertices) whose
/// texture `have` holds; a draw past the list's end and its followers are dropped.
fn dyn_ranges(draws: &[(u64, u32)], total: usize, have: impl Fn(u64) -> bool) -> Vec<(u64, std::ops::Range<u32>)> {
	let mut out = Vec::new();
	let mut first = 0u32;
	for &(key, n) in draws {
		let end = first.saturating_add(n);
		if end as usize > total {
			break;
		}
		if n > 0 && have(key) {
			out.push((key, first..end));
		}
		first = end;
	}
	out
}

#[derive(Default)]
pub struct RetailGlow {
	pipes: Option<Pipes>,
	src: Option<Src>,
	marks: Option<Marks>,
	/// [b14 G] The moving objects' glow faces.
	dyns: Dyn,
	/// [b75 FX2] The sky shells' glow faces (`Gpu::set_glow_sky`).
	sky: Option<Src>,
	/// [b75 GL] The GS overlay's glow sources and where the overlay lies this frame (`Gpu::set_glow_overlay_rect`, taken by `encode`).
	ovl: Option<OvlSrc>,
	ovl_rect: Option<[f32; 4]>,
	/// [b14 G] The tie gloss / glow layers.
	layers: layer::Layers,
	/// The same layers in the new picture (mirror_layer.rs).
	mirror: Option<mirror::Mirror>,
	targets: Option<Targets>,
	comp: Option<Comp>,
	/// [b20 F2, review 19 A m3] The composite into the upscaler's window-size targets (`composite_into`).
	comp_win: Option<Comp>,
	/// [b159 V4-1] The window composite of this frame is drawn inside the HUD pass (`composite_hud`), after the upscaled picture.
	hud_late: bool,
	/// This frame's chain is encoded (`composite` draws only then).
	encoded: bool,
	shine: Option<shine::Shine>,
	/// Ties whose lamps the game gives a colour while the level runs (`Gpu::tint_ties`).
	tint: std::collections::BTreeMap<usize, [u8; 3]>,
}

fn keep_f32() -> wgpu::Operations<f32> {
	wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store }
}

/// `RAC_GLOW=0`: the glow off.
fn allowed() -> bool {
	static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*ON.get_or_init(|| std::env::var("RAC_GLOW").map_or(true, |v| v.trim() != "0"))
}

/// The marks are read for lamp_shine.rs, not for the original glow.
pub fn shines() -> bool {
	shine::on()
}

/// Whether the pack's marks are read at all: for the original glow or for lamp_shine.rs.
pub fn marks_read() -> bool {
	allowed() || shine::on()
}

pub(crate) const SRC_WGSL: &str = r#"
struct GU { vp: mat4x4<f32>, p: vec4<f32>, k: vec4<f32>, svp: mat4x4<f32> };
@group(0) @binding(0) var<uniform> g: GU;
@group(0) @binding(1) var zs: texture_depth_multisampled_2d;
@group(1) @binding(0) var t: texture_2d<f32>;
@group(1) @binding(1) var s: sampler;

struct VO { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32> };

// As the level shader's `world_clip` (viewer.rs SHADER): the same depth as the scene's.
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

@vertex
fn vs_src(@location(0) p: vec3<f32>, @location(1) uv: vec2<f32>) -> VO {
	var o: VO;
	o.pos = world_clip(g.vp, p);
	o.uv = uv;
	return o;
}

// [b75 FX2] A sky shell face (eye-centred, as the sky draw), just in front of the far plane: it marks only where the scene's depth is
// the clear value (no world in front), as the PS2's sky writes its frame alpha first and the world overwrites it.
@vertex
fn vs_sky_src(@location(0) p: vec3<f32>, @location(1) uv: vec2<f32>) -> VO {
	var o: VO;
	let c = g.svp * vec4<f32>(p, 1.0);
	o.pos = vec4<f32>(c.xy, c.w * 0.999999, c.w);
	o.uv = uv;
	return o;
}

// The mark of a glow pixel (the target's alpha; its colour is the scene's, kept by the write mask).
@fragment
fn fs_src(i: VO) -> @location(0) vec4<f32> {
	let c = textureSample(t, s, i.uv);
	if (c.a <= g.p.y) { discard; }
	// The scene's depth at this pixel (the scene target has another size): hidden lamps do not glow.
	let size = vec2<f32>(textureDimensions(zs));
	let q = clamp(vec2<i32>(i.pos.xy / g.p.zw * size), vec2<i32>(0), vec2<i32>(size) - vec2<i32>(1));
	let z = textureLoad(zs, q, 0);
	if (i.pos.z > z + g.p.x * (1.0 - z)) { discard; }
	return vec4<f32>(0.0, 0.0, 0.0, 1.0);
}

"#;

const BLUR_WGSL: &str = r#"
struct GU { vp: mat4x4<f32>, p: vec4<f32>, k: vec4<f32>, svp: mat4x4<f32>, o: vec4<f32> };
@group(0) @binding(0) var a: texture_2d<f32>;
@group(0) @binding(1) var s: sampler;
@group(0) @binding(2) var<uniform> g: GU;
@group(1) @binding(0) var ot: texture_2d<f32>;

struct FO { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32> };

@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> FO {
	let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
	var o: FO;
	o.pos = vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
	o.uv = vec2<f32>(p.x, 1.0 - p.y);
	return o;
}

// The source `off` of its texels beside the pixel's centre.
fn at(uv: vec2<f32>, off: vec2<f32>) -> vec4<f32> {
	return textureSampleLevel(a, s, uv + off / vec2<f32>(textureDimensions(a)), 0.0);
}

// The GS keeps whole bytes and cuts the fraction off after every pass: without it the weak ends of the glow come out too strong.
fn cut(v: vec4<f32>) -> vec4<f32> {
	return floor(v * 255.0 + 0.02) / 255.0;
}

// The level picture into the marked scene copy: four taps over the pixel, alpha 0 (the glow faces then write 1).
@fragment
fn fs_scene(i: FO) -> @location(0) vec4<f32> {
	let d = 0.25 / g.p.zw;
	var x = textureSampleLevel(a, s, i.uv + vec2<f32>(d.x, d.y), 0.0).rgb;
	x += textureSampleLevel(a, s, i.uv + vec2<f32>(-d.x, d.y), 0.0).rgb;
	x += textureSampleLevel(a, s, i.uv + vec2<f32>(d.x, -d.y), 0.0).rgb;
	x += textureSampleLevel(a, s, i.uv + vec2<f32>(-d.x, -d.y), 0.0).rgb;
	return vec4<f32>(x * 0.25, 0.0);
}

// Half size, as the PS2's alpha-tested shrink: the mean of the four pixels where one of them is marked, else black.
@fragment
fn fs_shrink(i: FO) -> @location(0) vec4<f32> {
	let c = at(i.uv, vec2<f32>(0.0));
	if (c.a <= 0.002) { return vec4<f32>(0.0); }
	return vec4<f32>(cut(c).rgb, 1.0);
}

// A plain filtered copy: half size = the mean of four texels, double size = the bilinear picture.
@fragment
fn fs_box(i: FO) -> @location(0) vec4<f32> {
	return cut(at(i.uv, vec2<f32>(0.0)));
}

// The two half-texel passes (the PS2 copies a buffer onto its twin with the coordinates half a texel off).
@fragment
fn fs_a(i: FO) -> @location(0) vec4<f32> {
	return cut(at(i.uv, vec2<f32>(-0.5)));
}

@fragment
fn fs_b(i: FO) -> @location(0) vec4<f32> {
	return cut(at(i.uv, vec2<f32>(0.5)));
}

// A widening step: four half-texel taps, each added with the GS's fixed factor (the target clamps as the GS does).
@fragment
fn fs_tap4(i: FO) -> @location(0) vec4<f32> {
	let k = g.k.x;
	return cut(cut(at(i.uv, vec2<f32>(-0.5, -0.5))) * k) + cut(cut(at(i.uv, vec2<f32>(0.5, -0.5))) * k) + cut(cut(at(i.uv, vec2<f32>(-0.5, 0.5))) * k) + cut(cut(at(i.uv, vec2<f32>(0.5, 0.5))) * k);
}

// [b75 GL] An overlay pixel whose frame alpha passed 0x80 at the PS2's shrink marks the scene copy with the colour the window shows
// there: the overlay's (premultiplied) colour + the native picture x its see-through share (alpha 1 + share x 254; 0 = no source).
// The full-screen triangle; g.o = the overlay's rectangle (x0, y0, x1, y1 as shares of the window, y down).
@fragment
fn fs_ovl(i: FO) -> @location(0) vec4<f32> {
	let ouv = (i.uv - g.o.xy) / max(g.o.zw - g.o.xy, vec2<f32>(1e-6));
	if (any(ouv < vec2<f32>(0.0)) || any(ouv >= vec2<f32>(1.0))) { discard; }
	let d = vec2<i32>(textureDimensions(ot));
	let q = clamp(vec2<i32>(ouv * vec2<f32>(d)), vec2<i32>(0), d - vec2<i32>(1));
	let o = textureLoad(ot, q, 0);
	if (o.a < 0.5 / 255.0) { discard; }
	let tr = max(o.a * 255.0 - 1.0, 0.0) / 254.0;
	let x = textureSampleLevel(a, s, i.uv, 0.0).rgb;
	return vec4<f32>(min(o.rgb + x * tr, vec3<f32>(1.0)), 1.0);
}

// Added over the picture (blend One / One, the picture's alpha kept); the PS2 reads half a texel off here too.
@fragment
fn fs_comp(i: FO) -> @location(0) vec4<f32> {
	return vec4<f32>(at(i.uv, vec2<f32>(0.5)).rgb * g.k.y, 0.0);
}
"#;

impl Pipes {
	fn new(device: &wgpu::Device) -> Pipes {
		let frag = wgpu::ShaderStages::FRAGMENT;
		let tex = |binding| wgpu::BindGroupLayoutEntry { binding, visibility: frag, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false }, count: None };
		let smp = |binding| wgpu::BindGroupLayoutEntry { binding, visibility: frag, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None };
		let uni = |binding, visibility| wgpu::BindGroupLayoutEntry { binding, visibility, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None };
		let src_layout = crate::viewer::registry::group(&device, &wgpu::BindGroupLayoutDescriptor {
			label: Some("retail glow"),
			entries: &[
				uni(0, wgpu::ShaderStages::VERTEX | frag),
				wgpu::BindGroupLayoutEntry { binding: 1, visibility: frag, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Depth, view_dimension: wgpu::TextureViewDimension::D2, multisampled: crate::viewer::scene_msaa::msaa() > 1 }, count: None },
			],
		});
		let tex_layout = crate::viewer::registry::group(&device, &wgpu::BindGroupLayoutDescriptor { label: Some("retail glow texture"), entries: &[tex(0), smp(1)] });
		let blur_layout = crate::viewer::registry::group(&device, &wgpu::BindGroupLayoutDescriptor { label: Some("retail glow blur"), entries: &[tex(0), smp(1), uni(2, frag)] });
		let module = |label: &str, src: &'static str| crate::viewer::registry::shader(&device, wgpu::ShaderModuleDescriptor { label: Some(label), source: wgpu::ShaderSource::Wgsl(crate::devtune::wgsl(label, std::borrow::Cow::Borrowed(src))) });
		let (src_module, blur_module) = (module("retail glow", SRC_WGSL), module("retail glow blur", BLUR_WGSL));
		let src_pl = crate::viewer::registry::layout(&device, &wgpu::PipelineLayoutDescriptor { label: Some("retail glow"), bind_group_layouts: &[Some(&src_layout), Some(&tex_layout)], immediate_size: 0 });
		let mark = |vs: &str| crate::viewer::registry::render(&device, &wgpu::RenderPipelineDescriptor {
			label: Some("retail glow"),
			layout: Some(&src_pl),
			vertex: wgpu::VertexState {
				module: &src_module,
				entry_point: Some(vs),
				compilation_options: Default::default(),
				buffers: &[Some(wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<GlowVert>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2] })],
			},
			fragment: Some(wgpu::FragmentState { module: &src_module, entry_point: Some("fs_src"), compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format: FORMAT, blend: None, write_mask: wgpu::ColorWrites::ALPHA })] }),
			primitive: Default::default(),
			depth_stencil: None,
			multisample: Default::default(),
			multiview_mask: None,
			cache: None,
		});
		let (src, sky_src) = (mark("vs_src"), mark("vs_sky_src"));
		let full = FS.map(|fs| full_pipeline(device, &blur_layout, &blur_module, fs, (FORMAT, 1, None), None));
		// [b75 GL] the overlay's glow sources: the blur group (the scene picture) + the source texture.
		let ovl_pl = crate::viewer::registry::layout(&device, &wgpu::PipelineLayoutDescriptor { label: Some("retail glow overlay"), bind_group_layouts: &[Some(&blur_layout), Some(&tex_layout)], immediate_size: 0 });
		let ovl_src = crate::viewer::registry::render(&device, &wgpu::RenderPipelineDescriptor {
			label: Some("retail glow overlay"),
			layout: Some(&ovl_pl),
			vertex: wgpu::VertexState { module: &blur_module, entry_point: Some("vs_full"), compilation_options: Default::default(), buffers: &[] },
			fragment: Some(wgpu::FragmentState { module: &blur_module, entry_point: Some("fs_ovl"), compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format: FORMAT, blend: None, write_mask: wgpu::ColorWrites::ALL })] }),
			primitive: Default::default(),
			depth_stencil: None,
			multisample: Default::default(),
			multiview_mask: None,
			cache: None,
		});
		Pipes {
			src,
			sky_src,
			ovl_src,
			full,
			ubuf: device.create_buffer(&wgpu::BufferDescriptor { label: Some("retail glow"), size: std::mem::size_of::<GlowU>() as u64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false }),
			linear: device.create_sampler(&wgpu::SamplerDescriptor { label: Some("retail glow blur"), mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() }),
			src_layout,
			tex_layout,
			blur_layout,
			blur_module,
		}
	}
}

/// A full-screen-triangle pipeline of the blur module: fragment entry `fs` into (format, samples, depth format) with `blend`.
fn full_pipeline(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, module: &wgpu::ShaderModule, fs: &str, (format, count, depth): (wgpu::TextureFormat, u32, Option<wgpu::TextureFormat>), blend: Option<wgpu::BlendState>) -> wgpu::RenderPipeline {
	let pl = crate::viewer::registry::layout(&device, &wgpu::PipelineLayoutDescriptor { label: Some("retail glow blur"), bind_group_layouts: &[Some(layout)], immediate_size: 0 });
	crate::viewer::registry::render(&device, &wgpu::RenderPipelineDescriptor {
		label: Some(fs),
		layout: Some(&pl),
		vertex: wgpu::VertexState { module, entry_point: Some("vs_full"), compilation_options: Default::default(), buffers: &[] },
		fragment: Some(wgpu::FragmentState { module, entry_point: Some(fs), compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })] }),
		primitive: Default::default(),
		depth_stencil: depth.map(|format| wgpu::DepthStencilState { format, depth_write_enabled: Some(false), depth_compare: Some(wgpu::CompareFunction::Always), stencil: Default::default(), bias: Default::default() }),
		multisample: wgpu::MultisampleState { count, ..Default::default() },
		multiview_mask: None,
		cache: None,
	})
}

impl Targets {
	fn new(device: &wgpu::Device, p: &Pipes, key: (u32, u32, wgpu::TextureFormat)) -> Targets {
		let make = |label: &str, w: u32, h: u32, format: wgpu::TextureFormat| {
			device
				.create_texture(&wgpu::TextureDescriptor { label: Some(label), size: wgpu::Extent3d { width: w.max(1), height: h.max(1), depth_or_array_layers: 1 }, mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2, format, usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST, view_formats: &[] })
				.create_view(&Default::default())
		};
		let bind = |v: &wgpu::TextureView| {
			device.create_bind_group(&wgpu::BindGroupDescriptor {
				label: Some("retail glow blur"),
				layout: &p.blur_layout,
				entries: &[
					wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(v) },
					wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&p.linear) },
					wgpu::BindGroupEntry { binding: 2, resource: p.ubuf.as_entire_binding() },
				],
			})
		};
		let size = SRC;
		let scene = make("retail glow scene", key.0, key.1, key.2);
		let views: [wgpu::TextureView; 8] = std::array::from_fn(|k| make("retail glow level", size.0 >> SHIFT[k], size.1 >> SHIFT[k], FORMAT));
		eprintln!("retail glow: chain {} x {} for a picture of {} x {} ({:?})", size.0, size.1, key.0, key.1, key.2);
		Targets { key, scene_bind: bind(&scene), scene, binds: std::array::from_fn(|k| bind(&views[k])), views }
	}
}

/// A colour-only pass into `view`, cleared to nothing.
fn pass<'a>(enc: &'a mut wgpu::CommandEncoder, label: &str, view: &wgpu::TextureView) -> wgpu::RenderPass<'a> {
	enc.begin_render_pass(&wgpu::RenderPassDescriptor {
		label: Some(label),
		color_attachments: &[Some(wgpu::RenderPassColorAttachment { view, resolve_target: None, depth_slice: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store } })],
		depth_stencil_attachment: None,
		timestamp_writes: None,
		occlusion_query_set: None,
		multiview_mask: None,
	})
}

/// The faces of `runs` in one vertex buffer, each run with its texture (none: None).
fn upload(device: &wgpu::Device, queue: &presenter::GatedQueue, p: &Pipes, runs: &[&GlowRun]) -> Option<Src> {
	if runs.is_empty() {
		return None;
	}
	let all: Vec<GlowVert> = runs.iter().flat_map(|r| r.verts.iter()).map(|v| GlowVert { col: [v.col[0], v.col[1], v.col[2], if v.col[3] == TOLD { 0x80 } else { 0 }], ..*v }).collect();
	let vb = device.create_buffer(&wgpu::BufferDescriptor { label: Some("retail glow"), size: std::mem::size_of_val(&all[..]) as u64, usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
	queue.write_buffer(&vb, 0, bytemuck::cast_slice(&all));
	let mut first = 0;
	let mut out = Vec::new();
	for r in runs {
		out.push((texture_bind(device, queue, p, (r.w, r.h), &r.rgba, r.clamp), first..first + r.verts.len() as u32));
		first += r.verts.len() as u32;
	}
	Some(Src { vb, runs: out, ties: ties::lit(runs), faces: all, reach: 0 })
}

/// A mark texture (`rgba` of `w` x `h`, GS clamp per axis) as the mark pipeline's bind group 1.
fn texture_bind(device: &wgpu::Device, queue: &presenter::GatedQueue, p: &Pipes, (w, h): (u32, u32), rgba: &[[u8; 4]], clamp: [bool; 2]) -> wgpu::BindGroup {
	let size = wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 };
	let tex = device.create_texture(&wgpu::TextureDescriptor { label: Some("retail glow texture"), size, mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2, format: FORMAT, usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST, view_formats: &[] });
	queue.write_texture(wgpu::TexelCopyTextureInfo { texture: &tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All }, bytemuck::cast_slice(rgba), wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * w), rows_per_image: Some(h) }, size);
	let mode = |clamp| if clamp { wgpu::AddressMode::ClampToEdge } else { wgpu::AddressMode::Repeat };
	let sampler = device.create_sampler(&wgpu::SamplerDescriptor { label: Some("retail glow texture"), address_mode_u: mode(clamp[0]), address_mode_v: mode(clamp[1]), mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() });
	device.create_bind_group(&wgpu::BindGroupDescriptor {
		label: Some("retail glow texture"),
		layout: &p.tex_layout,
		entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&tex.create_view(&Default::default())) }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) }],
	})
}

impl RetailGlow {
	/// Whether a pack fed glow faces (and `RAC_GLOW` is not 0): the level pass keeps its colour and the glow is drawn.
	pub(super) fn active(&self) -> bool {
		(self.glows() || self.layers.on()) && allowed()
	}

	/// Whether any glow source is fed (the layers alone run no chain).
	fn glows(&self) -> bool {
		self.src.is_some() || self.sky.is_some() || self.ovl.as_ref().is_some_and(|o| o.on) || self.marks.as_ref().is_some_and(|m| m.n > 0) || !self.dyns.draws.is_empty()
	}

	/// [b75 FX2] The sky shells' glow faces (`Gpu::set_glow_sky`).
	fn set_sky(&mut self, device: &wgpu::Device, queue: &presenter::GatedQueue, runs: &[GlowRun]) {
		self.sky = None;
		let runs: Vec<&GlowRun> = runs.iter().filter(|r| r.layer.is_none() && !r.verts.is_empty() && r.w > 0 && r.h > 0 && r.rgba.len() == (r.w * r.h) as usize).collect();
		if runs.is_empty() || !allowed() {
			return;
		}
		let p = self.pipes.get_or_insert_with(|| Pipes::new(device));
		self.sky = upload(device, queue, p, &runs);
	}

	/// [b14 G] This field's textured glow faces of moving objects (`Gpu::set_glow_dyn`).
	fn set_dyn(&mut self, device: &wgpu::Device, queue: &presenter::GatedQueue, verts: &[GlowVert], draws: &[(u64, u32)]) {
		let d = &mut self.dyns;
		d.draws = if verts.is_empty() || !marks_read() { Vec::new() } else { dyn_ranges(draws, verts.len(), |k| d.tex.contains_key(&k)) };
		if d.draws.is_empty() {
			return;
		}
		let bytes: &[u8] = bytemuck::cast_slice(verts);
		if d.vb.as_ref().is_none_or(|b| b.size() < bytes.len() as u64) {
			d.vb = Some(device.create_buffer(&wgpu::BufferDescriptor { label: Some("retail glow objects"), size: (bytes.len() as u64).next_power_of_two(), usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false }));
		}
		queue.write_buffer(d.vb.as_ref().expect("glow objects"), 0, bytes);
	}

	/// This field's mark faces (`Gpu::set_glow_marks`).
	fn set_marks(&mut self, device: &wgpu::Device, queue: &presenter::GatedQueue, verts: &[GlowVert]) {
		if verts.is_empty() || !allowed() {
			if let Some(m) = self.marks.as_mut() {
				m.n = 0;
			}
			return;
		}
		let p = self.pipes.get_or_insert_with(|| Pipes::new(device));
		let bytes: &[u8] = bytemuck::cast_slice(verts);
		if self.marks.as_ref().is_none_or(|m| m.vb.size() < bytes.len() as u64) {
			let vb = device.create_buffer(&wgpu::BufferDescriptor { label: Some("retail glow marks"), size: (bytes.len() as u64).next_power_of_two(), usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
			self.marks = Some(Marks { vb, n: 0, ramp: texture_bind(device, queue, p, (2, 1), &[[255, 255, 255, 0], [255; 4]], [true; 2]) });
		}
		let m = self.marks.as_mut().expect("glow marks");
		queue.write_buffer(&m.vb, 0, bytes);
		m.n = verts.len() as u32;
	}

	/// The level's glow faces (none: the glow off).
	fn set_src(&mut self, device: &wgpu::Device, queue: &presenter::GatedQueue, runs: &[GlowRun]) {
		self.src = None;
		self.layers.clear();
		let (layers, glows): (Vec<&GlowRun>, Vec<&GlowRun>) = runs.iter().partition(|r| r.layer.is_some());
		// The original glow knows only the disc's marks.
		let glows: Vec<&GlowRun> = glows.into_iter().filter(|r| !allowed() || r.verts.first().is_none_or(|v| v.col[3] != TOLD)).collect();
		let glows: Vec<&GlowRun> = glows.into_iter().filter(|r| !r.verts.is_empty() && r.w > 0 && r.h > 0 && r.rgba.len() == (r.w * r.h) as usize).collect();
		let layers: Vec<&GlowRun> = layers.into_iter().filter(|r| layer::usable(r)).collect();
		if (glows.is_empty() && layers.is_empty()) || !marks_read() {
			return;
		}
		let p = self.pipes.get_or_insert_with(|| Pipes::new(device));
		self.src = upload(device, queue, p, &glows);
		self.layers.set(device, queue, p, &layers);
	}

	/// The frame's glow: the level picture (in `hud.0`, the colour target the HUD pass goes on with) copied, the faces marked
	/// in the small copy (tested against `depth`, the scene's depth of the level pass that just ended) and the chain.
	/// `hud` = the HUD pass's colour and depth targets (`composite` draws into them). No pass may be open.
	pub(super) fn encode(&mut self, device: &wgpu::Device, queue: &presenter::GatedQueue, enc: &mut wgpu::CommandEncoder, depth: &wgpu::TextureView, hud: (&wgpu::TextureView, &wgpu::TextureView), u: &Uniforms) {
		self.encoded = false;
		let (Some(p), true) = (self.pipes.as_ref(), self.active()) else { return };
		let ht = hud.0.texture();
		let tune = crate::devtune::f32;
		let orect = self.ovl_rect.take().filter(|_| self.ovl.as_ref().is_some_and(|o| o.on)); // [b75 GL] set again by the pack each frame
		queue.write_buffer(&p.ubuf, 0, bytemuck::bytes_of(&GlowU { vp: u.view_proj, p: [tune("glow_ztol", Z_TOL), tune("glow_aref", A_REF), SRC.0 as f32, SRC.1 as f32], k: [tune("glow_tap", K[0]), tune("glow_gain", K[1]), ht.width() as f32, ht.height() as f32], svp: u.sky_view_proj, o: orect.unwrap_or_default() }));
		let depth_only = depth.texture().create_view(&wgpu::TextureViewDescriptor { aspect: wgpu::TextureAspect::DepthOnly, ..Default::default() });
		let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
			label: Some("retail glow"),
			layout: &p.src_layout,
			entries: &[wgpu::BindGroupEntry { binding: 0, resource: p.ubuf.as_entire_binding() }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&depth_only) }],
		});
		// [b14 G] The tie layers go into the level picture first: the PS2 draws them with the world, before its glow chain.
		self.layers.draw(device, queue, enc, hud.0, &bind, u);
		if !self.glows() {
			return;
		}
		let tkey = (ht.width(), ht.height(), ht.format());
		if self.targets.as_ref().is_none_or(|t| t.key != tkey) {
			self.targets = Some(Targets::new(device, p, tkey));
		}
		let key = (ht.format(), ht.sample_count(), hud.1.texture().format());
		if self.comp.as_ref().is_none_or(|c| c.key != key) {
			let add = wgpu::BlendState { color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add }, alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Zero, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add } };
			self.comp = Some(Comp { key, pipe: full_pipeline(device, &p.blur_layout, &p.blur_module, "fs_comp", (key.0, key.1, Some(key.2)), Some(add)) });
		}
		let t = self.targets.as_ref().expect("glow targets");
		// The level picture as one sample (as grade_pass.rs: a resolve at 4 samples, a queued copy at 1).
		let keep = wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store };
		drop(enc.begin_render_pass(&wgpu::RenderPassDescriptor { label: Some("retail glow resolve"), color_attachments: &[Some(crate::viewer::scene_msaa::att(hud.0, Some(&t.scene), keep))], depth_stencil_attachment: None, timestamp_writes: None, occlusion_query_set: None, multiview_mask: None }));
		crate::viewer::scene_msaa::flush(enc);
		{
			let mut pass = pass(enc, "retail glow", &t.views[S]);
			pass.set_pipeline(&p.full[0]);
			pass.set_bind_group(0, &t.scene_bind, &[]);
			pass.draw(0..3, 0..1);
			if let (Some(o), Some(_)) = (self.ovl.as_ref(), orect) {
				pass.set_pipeline(&p.ovl_src);
				pass.set_bind_group(1, &o.bind, &[]);
				pass.draw(0..3, 0..1);
			}
			pass.set_pipeline(&p.src);
			pass.set_bind_group(0, &bind, &[]);
			if let Some(src) = self.src.as_ref() {
				pass.set_vertex_buffer(0, src.vb.slice(..));
				for (tex, range) in &src.runs {
					pass.set_bind_group(1, tex, &[]);
					pass.draw(range.clone(), 0..1);
				}
			}
			if let Some(m) = self.marks.as_ref().filter(|m| m.n > 0) {
				pass.set_vertex_buffer(0, m.vb.slice(..));
				pass.set_bind_group(1, &m.ramp, &[]);
				pass.draw(0..m.n, 0..1);
			}
			if let (Some(vb), false) = (self.dyns.vb.as_ref(), self.dyns.draws.is_empty()) {
				pass.set_vertex_buffer(0, vb.slice(..));
				for (key, range) in &self.dyns.draws {
					let Some(tex) = self.dyns.tex.get(key) else { continue };
					pass.set_bind_group(1, tex, &[]);
					pass.draw(range.clone(), 0..1);
				}
			}
			if let Some(sky) = self.sky.as_ref() {
				pass.set_pipeline(&p.sky_src);
				pass.set_vertex_buffer(0, sky.vb.slice(..));
				for (tex, range) in &sky.runs {
					pass.set_bind_group(1, tex, &[]);
					pass.draw(range.clone(), 0..1);
				}
			}
		}
		for (fs, from, into) in STEPS {
			let mut pass = pass(enc, "retail glow blur", &t.views[into]);
			pass.set_pipeline(&p.full[fs]);
			pass.set_bind_group(0, &t.binds[from], &[]);
			pass.draw(0..3, 0..1);
		}
		self.encoded = true;
	}

	/// Adds the frame's glow over the picture of the open HUD pass (before the HUD's own draws). The caller sets its bind
	/// group 0 again afterwards.
	pub(super) fn composite(&self, pass: &mut wgpu::RenderPass<'_>) {
		let (true, Some(t), Some(c)) = (self.encoded, self.targets.as_ref(), self.comp.as_ref()) else { return };
		pass.set_pipeline(&c.pipe);
		pass.set_bind_group(0, &t.binds[L0], &[]);
		pass.draw(0..3, 0..1);
	}

	/// The pipeline of the window composite for these targets, made on first use (its key; None: no chain this frame).
	fn window_pipe(&mut self, device: &wgpu::Device, (color, depth): (&wgpu::TextureView, &wgpu::TextureView)) -> Option<(wgpu::TextureFormat, u32, wgpu::TextureFormat)> {
		let (true, Some(p)) = (self.encoded, self.pipes.as_ref()) else { return None };
		let key = (color.texture().format(), color.texture().sample_count(), depth.texture().format());
		if self.comp_win.as_ref().is_none_or(|c| c.key != key) {
			let add = wgpu::BlendState { color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add }, alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Zero, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add } };
			self.comp_win = Some(Comp { key, pipe: full_pipeline(device, &p.blur_layout, &p.blur_module, "fs_comp", (key.0, key.1, Some(key.2)), Some(add)) });
		}
		Some(key)
	}

	/// [b159 V4-1] `late`: this frame's HUD pass draws the upscaled picture itself (`Upscale::direct_hud`) into `targets`, so the glow
	/// goes in there right after it; a pass of its own before it was cleared away. No pass may be open.
	pub(super) fn hud_glow(&mut self, device: &wgpu::Device, targets: (&wgpu::TextureView, &wgpu::TextureView), late: bool) {
		self.hud_late = late && self.window_pipe(device, targets).is_some();
	}

	/// [b159 V4-1] In the HUD pass, after the upscaled picture (`hud_glow` was asked this frame).
	pub(super) fn composite_hud(&self, pass: &mut wgpu::RenderPass<'_>) {
		let (true, Some(t), Some(c)) = (self.hud_late, self.targets.as_ref(), self.comp_win.as_ref()) else { return };
		pass.set_pipeline(&c.pipe);
		pass.set_bind_group(0, &t.binds[L0], &[]);
		pass.draw(0..3, 0..1);
	}

	/// [b20 F2, review 19 A m3] The frame's glow added over the upscaler's window-size picture (`color` / `depth` = the slot's HUD
	/// targets, right after its copy): the blurred chain is a smooth picture of its own, sampled at the window size; it reaches the
	/// frame generation inputs and the HUD pass, but not the upscaler's temporal accumulation or the slot copy's grade (the glow is
	/// ungraded on every path, as before build 19). No pass may be open.
	pub(super) fn composite_into(&mut self, device: &wgpu::Device, enc: &mut wgpu::CommandEncoder, (color, depth): (&wgpu::TextureView, &wgpu::TextureView)) {
		let Some(key) = self.window_pipe(device, (color, depth)) else { return };
		let (Some(t), Some(c)) = (self.targets.as_ref(), self.comp_win.as_ref()) else { return };
		let keep = wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store };
		let stencil = key.2.has_stencil_aspect().then_some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store });
		let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
			label: Some("retail glow composite (window)"),
			color_attachments: &[Some(crate::viewer::scene_msaa::att(color, None, keep))],
			depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: depth, depth_ops: Some(keep_f32()), stencil_ops: stencil }),
			timestamp_writes: None,
			occlusion_query_set: None,
			multiview_mask: None,
		});
		pass.set_pipeline(&c.pipe);
		pass.set_bind_group(0, &t.binds[L0], &[]);
		pass.draw(0..3, 0..1);
	}
}

impl Gpu {
	/// [PC] The level's retail glow faces (module doc); an empty list turns the glow off. Call after the level's scene load.
	pub fn set_retail_glow(&mut self, runs: &[GlowRun]) {
		self.retail_glow.set_src(&self.device, &self.queue, runs);
		eprintln!("retail glow: {} textures, {} faces{}", runs.len(), runs.iter().map(|r| r.verts.len() / 3).sum::<usize>(), if self.retail_glow.active() { "" } else if shine::on() { " (light of the new scenery)" } else { " (off)" });
	}
}

impl Gpu {
	/// [PC] This field's mark faces without a texture (world space, a triangle list; `uv` from `mark_uv` of the frame alpha the
	/// vertex gives): the pixels of them the scene does not hide and whose frame alpha is above 0x80 are glow sources, as the
	/// PS2's light-cone volumes are (they change no colour and only raise the frame alpha). Call every field; an empty list: none.
	pub fn set_glow_marks(&mut self, verts: &[GlowVert]) {
		self.retail_glow.set_marks(&self.device, &self.queue, verts);
	}

	/// [b14 G] Uploads (or replaces) the glow texture of the pack's key `key`: `run.rgba` (the RAW texel alpha matters, 0x80 =
	/// opaque; colour unused), `run.w` x `run.h`, `run.clamp`; `run.verts` is ignored. For `set_glow_dyn`.
	pub fn set_glow_texture(&mut self, key: u64, run: &GlowRun) {
		if run.w == 0 || run.h == 0 || run.rgba.len() != (run.w * run.h) as usize {
			return;
		}
		let p = self.retail_glow.pipes.get_or_insert_with(|| Pipes::new(&self.device));
		let bind = texture_bind(&self.device, &self.queue, p, (run.w, run.h), &run.rgba, run.clamp);
		self.retail_glow.dyns.tex.insert(key, bind);
	}

	/// [b14 G] Whether the glow texture of `key` is uploaded.
	pub fn has_glow_texture(&self, key: u64) -> bool {
		self.retail_glow.dyns.tex.contains_key(&key)
	}

	/// [b14 G] Forgets every glow texture of `set_glow_texture` and this field's faces (a new level).
	pub fn clear_glow_textures(&mut self) {
		self.retail_glow.dyns = Dyn::default();
	}

	/// [b14 G] This field's textured glow faces of moving objects (world space, a triangle list): `draws` = (texture key of
	/// `set_glow_texture`, vertex count), consecutive in `verts`. Their pixels the scene does not hide whose texel alpha (linear
	/// filter) is above 0x80 are glow sources, as the faces of `set_retail_glow`. Call every field; empty lists: none.
	pub fn set_glow_dyn(&mut self, verts: &[GlowVert], draws: &[(u64, u32)]) {
		self.retail_glow.set_dyn(&self.device, &self.queue, verts, draws);
	}

	/// [b75 FX2] The sky shells' glow faces, once per level (the pack's sky positions, eye-centred as the sky draw places them, a
	/// triangle list per texture; `rgba` alpha = the frame alpha the shell leaves = raw texel alpha x vertex alpha / 0x80): their pixels
	/// where no world is in front and whose alpha passes 0x80 are glow sources, as the PS2's sky shells mark its glow chain (R&C3 level 22,
	/// q0252 RAC_GSPIX 160,48: frame alpha 0x8b, the add-back makes the sky glare white). Empty: none. Off for every pack that never calls it.
	pub fn set_glow_sky(&mut self, runs: &[GlowRun]) {
		self.retail_glow.set_sky(&self.device, &self.queue, runs);
	}

	/// [b75 GL] The GS overlay's glow sources of the field just taken (gsfull gs_bloom.rs `glow_sources` / `take_glow`: `w` x `h`
	/// RGBA8, alpha 0 = none, else 1 + see-through share x 254; None = none this field): the native glow marks them with the colour the
	/// window shows (the overlay over the native picture), as the PS2's chain takes every frame pixel whose alpha passes 0x80. Kept until
	/// the next call (frames without a new field show the same overlay). Off for every pack that never calls it.
	pub fn set_retail_overlay_glow(&mut self, w: u32, h: u32, px: Option<&[u8]>) {
		let rg = &mut self.retail_glow;
		let Some(px) = px.filter(|p| w > 0 && h > 0 && p.len() == (w * h * 4) as usize && allowed()) else {
			if let Some(o) = rg.ovl.as_mut() {
				o.on = false;
			}
			return;
		};
		let p = rg.pipes.get_or_insert_with(|| Pipes::new(&self.device));
		let size = wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 };
		if rg.ovl.as_ref().is_none_or(|o| o.tex.width() != w || o.tex.height() != h) {
			let tex = self.device.create_texture(&wgpu::TextureDescriptor { label: Some("retail glow overlay"), size, mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2, format: FORMAT, usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST, view_formats: &[] });
			let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
				label: Some("retail glow overlay"),
				layout: &p.tex_layout,
				entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&tex.create_view(&Default::default())) }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&p.linear) }],
			});
			rg.ovl = Some(OvlSrc { tex, bind, on: false });
		}
		let o = rg.ovl.as_mut().expect("overlay glow");
		self.queue.write_texture(wgpu::TexelCopyTextureInfo { texture: &o.tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All }, px, wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * w), rows_per_image: Some(h) }, size);
		o.on = true;
	}

	/// [b75 GL] Where the GS overlay lies in the window this frame (x0, y0, x1, y1 as shares of the window, y down): the pack calls it
	/// every frame it lays the overlay (`set_retail_overlay_glow`'s sources are marked only then).
	pub fn set_glow_overlay_rect(&mut self, r: [f32; 4]) {
		self.retail_glow.ovl_rect = Some(r);
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	/// The ramp texture is linear between its two texel centres (u 0.25 and 0.75): its alpha at `mark_uv` passes the mark
	/// test (alpha above `A_REF`) from frame alpha 0x81 up and not at 0x80.
	#[test]
	fn mark_uv_puts_the_mark_test_at_0x80() {
		let alpha = |a: f32| (mark_uv(a)[0] - 0.25) / 0.5;
		let step = |a: f32| (alpha(a) * 256.0).floor() / 256.0;
		assert!(step(128.0) < A_REF && step(129.0) > A_REF && alpha(139.0) > alpha(129.0));
		assert!(mark_uv(0.0)[0] >= 0.25 && mark_uv(0.0)[0] < mark_uv(128.0)[0]);
		assert_eq!(mark_uv(1000.0), [0.75, 0.5]);
	}

	/// [b14 G] Each draw keeps its own slice of the vertex list; a draw without its texture is skipped (its vertices too), one
	/// past the list's end stops the list.
	#[test]
	fn dyn_ranges_follow_the_counts() {
		let r = dyn_ranges(&[(1, 3), (2, 6), (3, 0), (4, 3), (5, 6)], 12, |k| k != 2);
		assert_eq!(r, vec![(1, 0..3), (4, 9..12)]);
		assert!(dyn_ranges(&[(1, 3)], 0, |_| true).is_empty());
	}

	/// The vertex layout the mark pipeline declares (attributes at 0 and 12) is the struct's.
	#[test]
	fn vertex_layout() {
		assert_eq!(std::mem::size_of::<GlowVert>(), 24);
		let v = GlowVert { pos: [1.0, 2.0, 3.0], uv: [4.0, 5.0], col: [0; 4] };
		let f: &[f32] = bytemuck::cast_slice(std::slice::from_ref(&v));
		assert_eq!(f, [1.0, 2.0, 3.0, 4.0, 5.0, 0.0]);
	}

	/// The chain as measured on the PS2: no step reads the buffer it writes, a halving / doubling step joins buffers one size
	/// apart, the half-texel and widening steps keep the size, and the chain ends in the buffer `composite` reads.
	#[test]
	fn chain_steps_fit_their_buffers() {
		for (fs, from, into) in STEPS {
			assert_ne!(from, into);
			let d = SHIFT[from].abs_diff(SHIFT[into]);
			assert_eq!(d, if fs == SHRINK || fs == BOX { 1 } else { 0 }, "step {fs} {from} -> {into}");
		}
		assert_eq!(STEPS[0], (SHRINK, S, L0));
		assert_eq!(STEPS[STEPS.len() - 1].2, L0);
		assert_eq!(STEPS.iter().filter(|s| s.0 == TAP4).count(), 2);
		// Every buffer a step reads was written by the marked copy or an earlier step.
		let mut written = vec![S];
		for (_, from, into) in STEPS {
			assert!(written.contains(&from));
			written.push(into);
		}
	}

	#[test]
	fn shaders_validate() {
		for src in [SRC_WGSL, BLUR_WGSL] {
			let m = naga::front::wgsl::parse_str(src).expect("wgsl parse");
			naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all()).validate(&m).expect("wgsl validate");
		}
		for fs in FS.iter().chain(["fs_comp", "vs_full"].iter()) {
			assert!(BLUR_WGSL.contains(&format!("fn {fs}(")), "{fs}");
		}
	}
}

pub(in crate::viewer) fn boot(g:&mut crate::viewer::Gpu) {
    let device=&g.device;
    let p=g.retail_glow.pipes.get_or_insert_with(||Pipes::new(device));
    let add = wgpu::BlendState { color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add }, alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Zero, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add } };
    for n in [1,crate::viewer::targets::msaa()] {
        let _=full_pipeline(device,&p.blur_layout,&p.blur_module,"fs_comp",
            (g.config.format,n,Some(g.depth_format)),Some(add));
        layer::boot(device,p,g.config.format,n);
    }
    if shine::on() {
        g.retail_glow.shine.get_or_insert_with(||shine::Shine::new(device,p)).make(device,(g.config.format,crate::viewer::targets::msaa()),super::post::BLOOM_FORMAT);
    }
}
