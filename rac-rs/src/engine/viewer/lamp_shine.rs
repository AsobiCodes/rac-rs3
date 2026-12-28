//! [PC] The game's lit surfaces shine in the new picture. R&C3 marks every surface that glows itself (lamps, light strips, eyes) by a
//! texel alpha above 0x80 (retail_glow.rs, rac3/glow.rs, rac3/glow_moby.rs); its own glow chain takes exactly those pixels. The new
//! scenery materials know nothing of that mark, so such a surface was plain paint there. Here the marked faces get their light back:
//! `core` = the surface as bright as the game's own picture colour says, drawn right after the opaque world (effects and smoke still go
//! over it), `halo` = the same light into our own bloom. Both are bounds, no additions: what is as bright already gets nothing more, so
//! this never sums with a material's own light. Off where the original glow runs (option Original glow) and with `RAC_LAMP_SHINE=0`.
//! `RAC_TUNE`: `lamp_core` (0..1), `lamp_halo` (strength of the light the bloom gets), `lamp_reach` (lamp_reach.rs), `lamp_cover` (default 1:
//! `Front`; 0 = the reach counts for whatever stands before the lamp), `treasure_gleam` (strength of the gleam of faces marked `GLEAM`; 0 = they are lamps).
use super::*;

/// The light the bloom gets from a lit surface (linear, times its colour).
const HALO: f32 = 1.1;

/// Byte 3 of a face's corner colour (`GlowVert`): no lamp but something precious that glitters.
pub const GLEAM: u8 = 127;

/// What the new scenery's renderer drew at a pixel: its depth (reversed, 0 = nothing) and its material words. The low 12 bits of the last word =
/// the surface's page; pages from `moving` on belong to moving bodies. A ship, a door or a player before a lamp hides it, however near they
/// stand: only scenery may be the new body of the same lamp.
pub(in crate::viewer) struct Front {
	pub depth: wgpu::TextureView,
	pub words: wgpu::TextureView,
	pub moving: u32,
}

/// Seconds, for the light that runs over a treasure.
fn clock() -> f32 {
	static T: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
	(T.get_or_init(std::time::Instant::now).elapsed().as_secs_f64() % 1000.0) as f32
}

pub(super) fn on() -> bool {
	static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*ON.get_or_init(|| !allowed() && std::env::var("RAC_LAMP_SHINE").map_or(true, |v| v.trim() != "0"))
}

pub(crate) const SHINE_WGSL: &str = r#"
struct GU { vp: mat4x4<f32>, p: vec4<f32>, k: vec4<f32>, svp: mat4x4<f32>, eye: vec4<f32> };
@group(0) @binding(0) var<uniform> g: GU;
@group(0) @binding(1) var zs: texture_depth_multisampled_2d;
@group(1) @binding(0) var t: texture_2d<f32>;
@group(1) @binding(1) var s: sampler;
@group(0) @binding(2) var front: texture_depth_2d;
@group(0) @binding(3) var words: texture_2d<u32>;
@group(2) @binding(0) var scene: texture_2d<f32>;
@group(2) @binding(1) var ls: sampler;

struct VO { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32>, @location(1) far: f32, @location(2) col: vec3<f32>, @location(3) reach: f32, @location(4) at: vec3<f32>, @location(5) told: f32, @location(6) @interpolate(flat) gleam: f32 };

// As the level shader's `world_clip` (viewer.rs SHADER): the same depth as the scene's.
@vertex
fn vs_shine(@location(0) p: vec3<f32>, @location(1) uv: vec2<f32>, @location(2) col: vec4<f32>) -> VO {
	let m = g.vp;
	var c = m * vec4<f32>(p, 1.0);
	let wr = vec4<f32>(m[0][3], m[1][3], m[2][3], m[3][3]);
	let zr = vec4<f32>(m[0][2], m[1][2], m[2][2], m[3][2]);
	let ww = dot(wr.xyz, wr.xyz);
	if (ww > 1.0e-6) {
		let a = dot(zr.xyz, wr.xyz) / ww;
		let d = zr.xyz - a * wr.xyz;
		if (dot(d, d) <= 1.0e-10 * ww) { c.z = a * c.w + (zr.w - a * wr.w); }
	}
	let mark = floor(col.a * 255.0 + 0.5);
	let told = step(128.0, mark);
	let gleam = select(0.0, 1.0, mark == 127.0);
	return VO(c, uv, c.w, col.rgb * (255.0 / 128.0), (mark - 128.0 * told) * g.p.z * (1.0 - gleam), p, told, gleam);
}

fn peak(c: vec3<f32>) -> f32 { return max(c.r, max(c.g, c.b)); }

// The scene's surface at this pixel (depth `z`) is a moving body: its page says so, or another pass drew it before the new scenery.
fn moving(at: vec2<f32>, z: f32) -> bool {
	if (g.p.w <= 0.0) { return false; }
	let size = vec2<f32>(textureDimensions(front));
	let q = clamp(vec2<i32>(at * size), vec2<i32>(0), vec2<i32>(size) - vec2<i32>(1));
	return f32(textureLoad(words, q, 0).w & 4095u) >= g.p.w || 1.0 - z > textureLoad(front, q, 0) * 1.004;
}

// How far this pixel is a lit surface of the game: the mark, and nothing of the scene in front of it but the new body of the same lamp,
// which may stand a few centimetres before it (lamp_reach.rs). It fades out behind that, so no light jumps on or off.
fn lit(i: VO, at: vec2<f32>, c: vec4<f32>, across: vec3<f32>, down: vec3<f32>) -> f32 {
	let size = vec2<f32>(textureDimensions(zs));
	let q = clamp(vec2<i32>(at * size), vec2<i32>(0), vec2<i32>(size) - vec2<i32>(1));
	let z = textureLoad(zs, q, 0);
	if (g.p.z <= 0.0) {
		if (i.pos.z > z + g.p.x * (1.0 - z)) { return 0.0; }
		return smoothstep(g.p.y - 0.02, g.p.y + 0.06, c.a);
	}
	// Metres along the view from the scene's surface to the face; the more aslant the face is seen, the longer that way is.
	let behind = i.far * (1.0 - (1.0 - i.pos.z) / max(1.0 - z, 1.0e-7));
	let n = cross(across, down);
	let ray = i.at - g.eye.xyz;
	let slant = max(abs(dot(n, ray)) / max(length(n) * length(ray), 1.0e-20), 0.3);
	var free = max(g.p.x * i.far, 0.02 / slant);
	// (Only a pixel the longer way decides is looked up.)
	if (i.reach > 0.0 && behind > free && !moving(at, z)) { free = max(free, (i.reach * 1.1 + 0.02) / slant); }
	return (1.0 - smoothstep(free, 2.0 * free, behind)) * smoothstep(g.p.y - 0.02, g.p.y + 0.06, c.a);
}

// The lit surface's colour as the display shows it: the hue of the game's own picture under its vertex colour, a
// little towards its bright end as a real lamp, its light and dark parts kept from both pictures.
fn shine(c: vec3<f32>, here: vec3<f32>) -> vec3<f32> {
	var ink = c;
	if (peak(ink) < 0.02) { ink = here; }
	let top = max(peak(ink), 0.004);
	let hue = pow(ink / top, vec3<f32>(0.78));
	return hue * mix(0.62, 1.0, smoothstep(0.12, 0.72, top)) * smoothstep(0.03, 0.30, top) * mix(0.80, 0.98, smoothstep(0.08, 0.6, peak(here)));
}

// The light of a lamp over what the scene shows there. A lamp the game sets the colour of while it runs (it pulses, or is off) is exactly
// as bright as the game says at this moment, darker than the scene's own paint too; 0x98 of the game = the whole light.
fn lamp(i: VO, c: vec3<f32>, here: vec3<f32>) -> vec3<f32> {
	if (i.told > 0.5) { return shine(c, here) * min(i.col * 0.84, vec3<f32>(1.0)); }
	return shine(min(c * i.col, vec3<f32>(1.0)), here);
}

// A treasure of the game (polished metal, crystal) is marked like a lamp, for its own glow made it glitter; it is no lamp. It keeps the scene's
// own picture of it and gets soft lights that turn with its faces, a line of light that runs over it every few seconds, and a bright edge.
fn gleam(i: VO, c: vec3<f32>, across: vec3<f32>, down: vec3<f32>) -> vec3<f32> {
	let v = normalize(i.at - g.eye.xyz);
	var n = cross(across, down);
	n = n / max(length(n), 1.0e-12);
	n = select(n, -n, dot(n, v) > 0.0);
	let r = reflect(v, n);
	let a = 0.50 * pow(max(dot(r, vec3<f32>(0.500, 0.300, 0.812)), 0.0), 9.0) + 0.22 * pow(max(dot(r, vec3<f32>(-0.602, -0.502, 0.621)), 0.0), 5.0);
	let x = fract(dot(i.at, vec3<f32>(0.18, 0.11, 0.50)) - g.k.z * 0.30) - 0.5;
	let line = exp(-x * x * 420.0) * 0.42;
	let side = pow(1.0 - abs(dot(v, n)), 3.0) * 0.20;
	let ink = mix(c / max(peak(c), 0.02), vec3<f32>(1.0), 0.6);
	return ink * min((a + line + side) * g.k.w, 0.8);
}

@fragment
fn fs_core(i: VO) -> @location(0) vec4<f32> {
	let c = textureSample(t, s, i.uv);
	let size = vec2<f32>(textureDimensions(scene));
	let k = lit(i, i.pos.xy / size, c, dpdx(i.at), dpdy(i.at)) * g.k.x * (1.0 - 0.6 * smoothstep(90.0, 260.0, i.far));
	if (k <= 0.0) { discard; }
	let here = textureLoad(scene, vec2<i32>(i.pos.xy), 0).rgb;
	if (i.gleam > 0.5 && g.k.w > 0.0) {
		return vec4<f32>(here + gleam(i, c.rgb, dpdx(i.at), dpdy(i.at)) * max(vec3<f32>(0.94) - here, vec3<f32>(0.0)) * k, 1.0);
	}
	let light = lamp(i, c.rgb, here);
	return vec4<f32>(mix(here, select(max(here, light), light, i.told > 0.5), k), 1.0);
}

// Into the first bloom level (half size, linear, added): only what the picture's own bright part has not given already.
@fragment
fn fs_halo(i: VO) -> @location(0) vec4<f32> {
	let c = textureSample(t, s, i.uv);
	let at = i.pos.xy * 2.0 / vec2<f32>(textureDimensions(scene));
	let k = lit(i, at, c, dpdx(i.at), dpdy(i.at)) * (1.0 - 0.6 * smoothstep(90.0, 260.0, i.far));
	if (k <= 0.0) { discard; }
	let here = textureSampleLevel(scene, ls, at, 0.0).rgb;
	if (i.gleam > 0.5 && g.k.w > 0.0) {
		let light = gleam(i, c.rgb, dpdx(i.at), dpdy(i.at));
		return vec4<f32>(light * light * 0.55 * k, 0.0);
	}
	let own = pow(max(here, vec3<f32>(0.0)), vec3<f32>(2.2));
	let have = own * max(0.0, 1.0 - 0.52 / max(peak(own), 0.01));
	let want = pow(lamp(i, c.rgb, here), vec3<f32>(2.2)) * g.k.y;
	return vec4<f32>(max(want - have, vec3<f32>(0.0)) * k, 0.0);
}
"#;

pub(super) struct Shine {
	module: wgpu::ShaderModule,
	group: wgpu::BindGroupLayout,
	layout: wgpu::PipelineLayout,
	/// Stand in for `Front` where the new scenery does not draw.
	none: (wgpu::TextureView, wgpu::TextureView),
	core: Option<((wgpu::TextureFormat, u32), wgpu::RenderPipeline)>,
	halo: Option<(wgpu::TextureFormat, wgpu::RenderPipeline)>,
	/// The opaque scene the core reads (its own target cannot be read) and its bind group.
	copy: Option<(wgpu::Texture, wgpu::BindGroup)>,
	/// Group 0 of this frame, made by `core`; `halo` runs only after it.
	bind: Option<wgpu::BindGroup>,
}

impl Shine {
	pub(super) fn new(device: &wgpu::Device, p: &Pipes) -> Self {
		let label = "lamp shine";
		let module = crate::viewer::registry::shader(&device, wgpu::ShaderModuleDescriptor { label: Some(label), source: wgpu::ShaderSource::Wgsl(crate::devtune::wgsl(label, std::borrow::Cow::Borrowed(SHINE_WGSL))) });
		let frag = wgpu::ShaderStages::FRAGMENT;
		let tex = |binding, sample_type, multisampled| wgpu::BindGroupLayoutEntry { binding, visibility: frag, ty: wgpu::BindingType::Texture { sample_type, view_dimension: wgpu::TextureViewDimension::D2, multisampled }, count: None };
		let group = crate::viewer::registry::group(&device, &wgpu::BindGroupLayoutDescriptor { label: Some(label), entries: &[
			wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::VERTEX | frag, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
			tex(1, wgpu::TextureSampleType::Depth, crate::viewer::scene_msaa::msaa() > 1),
			tex(2, wgpu::TextureSampleType::Depth, false),
			tex(3, wgpu::TextureSampleType::Uint, false),
		] });
		let dot = |format| device.create_texture(&wgpu::TextureDescriptor { label: Some(label), size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 }, mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2, format, usage: wgpu::TextureUsages::TEXTURE_BINDING, view_formats: &[] }).create_view(&Default::default());
		let none = (dot(wgpu::TextureFormat::Depth32Float), dot(wgpu::TextureFormat::Rgba32Uint));
		let layout = crate::viewer::registry::layout(&device, &wgpu::PipelineLayoutDescriptor { label: Some(label), bind_group_layouts: &[Some(&group), Some(&p.tex_layout), Some(&p.tex_layout)], immediate_size: 0 });
		Self { module, group, layout, none, core: None, halo: None, copy: None, bind: None }
	}
	fn pipe(&self, device: &wgpu::Device, fs: &str, format: wgpu::TextureFormat, count: u32, blend: Option<wgpu::BlendState>) -> wgpu::RenderPipeline {
		crate::viewer::registry::render(&device, &wgpu::RenderPipelineDescriptor {
			label: Some(if fs == "fs_core" { "lamp shine core" } else { "lamp shine halo" }),
			layout: Some(&self.layout),
			vertex: wgpu::VertexState { module: &self.module, entry_point: Some("vs_shine"), compilation_options: Default::default(),
				buffers: &[Some(wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<GlowVert>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Unorm8x4] })] },
			fragment: Some(wgpu::FragmentState { module: &self.module, entry_point: Some(fs), compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::COLOR })] }),
			primitive: Default::default(),
			depth_stencil: None,
			multisample: wgpu::MultisampleState { count, ..Default::default() },
			multiview_mask: None,
			cache: None,
		})
	}
	pub(super) fn make(&mut self, device: &wgpu::Device, scene: (wgpu::TextureFormat, u32), bloom: wgpu::TextureFormat) {
		if self.core.as_ref().is_none_or(|c| c.0 != scene) {
			self.core = Some((scene, self.pipe(device, "fs_core", scene.0, scene.1, None)));
		}
		if self.halo.as_ref().is_none_or(|c| c.0 != bloom) {
			let one = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add };
			self.halo = Some((bloom, self.pipe(device, "fs_halo", bloom, 1, Some(wgpu::BlendState { color: one, alpha: one }))));
		}
	}
}

fn picture(device: &wgpu::Device, p: &Pipes, view: &wgpu::TextureView) -> wgpu::BindGroup {
	device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("lamp shine"), layout: &p.tex_layout,
		entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(view) }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&p.linear) }] })
}

impl RetailGlow {
	/// The marked faces of the level and of this field's moving objects.
	fn shine_faces(&self, pass: &mut wgpu::RenderPass<'_>) {
		if let Some(src) = self.src.as_ref() {
			pass.set_vertex_buffer(0, src.vb.slice(..));
			for (tex, range) in &src.runs {
				pass.set_bind_group(1, tex, &[]);
				pass.draw(range.clone(), 0..1);
			}
		}
		if let (Some(vb), false) = (self.dyns.vb.as_ref(), self.dyns.draws.is_empty()) {
			pass.set_vertex_buffer(0, vb.slice(..));
			for (key, range) in &self.dyns.draws {
				let Some(tex) = self.dyns.tex.get(key) else { continue };
				pass.set_bind_group(1, tex, &[]);
				pass.draw(range.clone(), 0..1);
			}
		}
	}

	/// After the opaque world, before the effects: `scene` = its single-sample picture, `into` = the attachment the effects go on with.
	/// No pass may be open.
	pub(in crate::viewer) fn shine_core(&mut self, device: &wgpu::Device, queue: &presenter::GatedQueue, enc: &mut wgpu::CommandEncoder, msaa: &wgpu::TextureView, scene: &wgpu::TextureView, depth: &wgpu::TextureView, bloom: wgpu::TextureFormat, u: &Uniforms, front: Option<Front>) {
		let _core = crate::viewer::profile::span("lamp_core_cpu");
		if let Some(s) = self.shine.as_mut() {
			s.bind = None;
		}
		if on() && !crate::viewer::no_world::on() {
			self.mirror_layer(device, queue, enc, (msaa, scene), depth, u);
		} else {
			self.bindings.mirror = None;
		}
		if !on() || crate::viewer::no_world::on() || (self.src.is_none() && self.dyns.draws.is_empty()) {
			self.bindings.core = None;
			self.bindings.halo = None;
			return;
		}
		let Some(p) = self.pipes.as_ref() else { return };
		let tune = crate::devtune::f32;
		let from = scene.texture();
		if !from.usage().contains(wgpu::TextureUsages::COPY_SRC) {
			self.bindings.core = None;
			self.bindings.halo = None;
			return;
		}
		let s = self.shine.get_or_insert_with(|| Shine::new(device, p));
		s.make(device, (from.format(), msaa.texture().sample_count()), bloom);
        // The level (or mirror) already resolved scene. At 4x the core
        // writes into an independent MSAA texture, and the particle pass
        // always resolves that texture next. No intermediate pass samples
        // the core output. FSR's snapshot also reads MSAA directly.
        let direct = front.is_some() && msaa.texture().sample_count()==4
            && from.sample_count()==1 && from.usage().contains(wgpu::TextureUsages::TEXTURE_BINDING)
            // The barrier pass can read a copy before particles resolve.
            && !crate::viewer::energyfield::wants_movers()
            && tune("r5_resolve",0.)<=0.5 && tune("lamp_direct",0.)>0.5;
        if direct {
            s.copy=None;
        } else if s.copy.as_ref().is_none_or(|(t, _)| t.size() != from.size() || t.format() != from.format()) {
			let t = device.create_texture(&wgpu::TextureDescriptor { label: Some("lamp shine scene"), size: from.size(), mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2, format: from.format(), usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST, view_formats: &[] });
			let bind = picture(device, p, &t.create_view(&Default::default()));
			s.copy = Some((t, bind));
		}
		let front = front.filter(|_| tune("lamp_cover", 1.) > 0.5);
		let moving = front.as_ref().map_or(0., |f| f.moving as f32);
		let write = crate::viewer::profile::span("lamp_uniform");
		queue.write_buffer(&p.ubuf, 0, bytemuck::bytes_of(&GlowU { vp: u.view_proj, p: [tune("lamp_ztol", 0.003), tune("glow_aref", A_REF), if crate::viewer::lamp_reach::on() { crate::viewer::lamp_reach::STEP } else { 0. }, moving], k: [tune("lamp_core", 1.).clamp(0., 1.), tune("lamp_halo", HALO).max(0.), clock(), tune("treasure_gleam", 1.).max(0.)], svp: u.sky_view_proj, o: u.eye }));
		drop(write);
		let setup = crate::viewer::profile::span("lamp_bind");
		let views = front.as_ref().map_or([&s.none.0, &s.none.1], |f| [&f.depth, &f.words]);
		s.bind = Some(bindings::group(&mut self.bindings.core, device, "lamp shine", &s.group, &p.ubuf, depth, Some(views)));
		drop(setup);
		let s = self.shine.as_ref().expect("lamp shine");
		let _draw = crate::viewer::profile::span("lamp_draw");
        let picture = if direct {
            let slot = &mut self.bindings.halo;
            if slot.as_ref().is_none_or(|(v, _)| v != scene) {
                *slot = Some((scene.clone(), picture(device, p, scene)));
            }
            slot.as_ref().expect("lamp scene").1.clone()
        } else {
            let (copy, bind) = s.copy.as_ref().expect("lamp shine scene");
            enc.copy_texture_to_texture(from.as_image_copy(), copy.as_image_copy(), from.size());
            bind.clone()
        };
		let keep = wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store };
		{
			let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor { label: Some("lamp shine core"), color_attachments: &[Some(crate::viewer::scene_msaa::level_att(msaa, scene, true, !direct, keep))],
				depth_stencil_attachment: None, timestamp_writes: crate::viewer::passtime::rw("lamp shine core"), occlusion_query_set: None, multiview_mask: None });
			pass.set_pipeline(&s.core.as_ref().expect("lamp shine core").1);
			pass.set_bind_group(0, s.bind.as_ref(), &[]);
			pass.set_bind_group(2, &picture, &[]);
			self.shine_faces(&mut pass);
		}
		crate::viewer::scene_msaa::flush(enc);
	}

	/// After the bright part of `scene` went into the first bloom level: the lit surfaces' own light on top.
	pub(in crate::viewer) fn shine_halo(&mut self, device: &wgpu::Device, enc: &mut wgpu::CommandEncoder, scene: &wgpu::TextureView, bloom: &wgpu::TextureView) {
		let (Some(p), Some(s)) = (self.pipes.as_ref(), self.shine.as_ref()) else { return };
		let (Some(bind), Some((_, pipe))) = (s.bind.as_ref(), s.halo.as_ref()) else { return };
		let _halo = crate::viewer::profile::span("lamp_halo_cpu");
		// The sampler and layout belong to the same immutable Pipes as the core copy.
		let picture = if bindings::reuse() {
			let slot = &mut self.bindings.halo;
			if slot.as_ref().is_none_or(|(v, _)| v != scene) {
				*slot = Some((scene.clone(), picture(device, p, scene)));
			}
			slot.as_ref().expect("lamp halo scene").1.clone()
		} else {
			self.bindings.halo = None;
			picture(device, p, scene)
		};
		let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor { label: Some("lamp shine halo"),
			color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: bloom, resolve_target: None, depth_slice: None, ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store } })],
			depth_stencil_attachment: None, timestamp_writes: crate::viewer::passtime::rw("lamp shine halo"), occlusion_query_set: None, multiview_mask: None });
		pass.set_pipeline(pipe);
		pass.set_bind_group(0, bind, &[]);
		pass.set_bind_group(2, &picture, &[]);
		self.shine_faces(&mut pass);
	}
}
