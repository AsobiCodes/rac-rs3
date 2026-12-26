//! [PC] The scenery's second layer (a reflection picture over the base picture, retail_glow_layer.rs: mirror tiles, polished metal) in the
//! new picture. It went with the original glow and was missing whenever the new scenery runs, so a mirror ball was a plain dark ball.
//! Same faces, pictures and weights as the original's layer, with two differences: a new body of the same piece may lie a few centimetres
//! beside the game's faces (the light fades out behind that, no hard limit), and the layer lies over the lit picture by "screen"
//! (`a + b - a b`), so what is bright already gets little and nothing burns out. The pictures are read at their sharpest level for the
//! screen, not at the level the console took. Drawn after the opaque world and before the lamps and effects.
//! Off where the original glow runs and with `RAC_LAMP_SHINE=0`. `RAC_TUNE`: `mirror_layer` (strength, 0 = off), `mirror_near` (metres).
use super::*;

/// Eye, camera basis and limits of the frame.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Frame {
	vp: [[f32; 4]; 4],
	eye: [f32; 4],
	right: [f32; 4],
	down: [f32; 4],
	/// Strength, metres of another body, share of the distance, nothing.
	t: [f32; 4],
}

pub(crate) const MIRROR_WGSL: &str = r#"
struct FU { vp: mat4x4<f32>, eye: vec4<f32>, right: vec4<f32>, down: vec4<f32>, t: vec4<f32> };
@group(0) @binding(0) var<uniform> f: FU;
@group(0) @binding(1) var zs: texture_depth_multisampled_2d;
@group(1) @binding(0) var tw: texture_2d<f32>;
@group(1) @binding(1) var sw: sampler;
@group(1) @binding(2) var tl: texture_2d<f32>;
@group(1) @binding(3) var sl: sampler;

struct VO { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32>, @location(1) far: f32, @location(2) at: vec3<f32>, @location(3) n: vec3<f32>, @location(4) @interpolate(flat) o: vec4<f32> };

// As the level shader's `world_clip` (viewer.rs SHADER): the same depth as the scene's.
@vertex
fn vs_mirror(@location(0) p: vec3<f32>, @location(1) uv: vec2<f32>, @location(2) n: vec3<f32>, @location(3) o: vec4<f32>) -> VO {
	let m = f.vp;
	var c = m * vec4<f32>(p, 1.0);
	let wr = vec4<f32>(m[0][3], m[1][3], m[2][3], m[3][3]);
	let zr = vec4<f32>(m[0][2], m[1][2], m[2][2], m[3][2]);
	let ww = dot(wr.xyz, wr.xyz);
	if (ww > 1.0e-6) {
		let a = dot(zr.xyz, wr.xyz) / ww;
		let d = zr.xyz - a * wr.xyz;
		if (dot(d, d) <= 1.0e-10 * ww) { c.z = a * c.w + (zr.w - a * wr.w); }
	}
	return VO(c, uv, c.w, p, n, o);
}

// The game's reflection picture coordinates (`gloss_st` of retail_glow_layer.rs), here for every pixel instead of every corner.
fn mirror_st(p: vec3<f32>, n: vec3<f32>, o: vec4<f32>) -> vec2<f32> {
	let b = o.w > 0.5;
	let v = normalize(select(o.xyz, p, b) - f.eye.xyz);
	let nn = n * inverseSqrt(max(dot(n, n), 1.0e-12));
	let r = v - 2.0 * dot(v, nn) * nn;
	let k = select(vec2<f32>(0.3, 0.3), vec2<f32>(0.48, -0.48), b);
	return vec2<f32>(0.5) + k * vec2<f32>(dot(r, f.right.xyz), dot(r, f.down.xyz));
}

@fragment
fn fs_mirror(i: VO) -> @location(0) vec4<f32> {
	let weight = textureSample(tw, sw, i.uv).a * (255.0 / 128.0);
	let picture = textureSample(tl, sl, mirror_st(i.at, i.n, i.o)).rgb;
	let n = cross(dpdx(i.at), dpdy(i.at));
	let size = vec2<i32>(textureDimensions(zs));
	let z = textureLoad(zs, clamp(vec2<i32>(i.pos.xy), vec2<i32>(0), size - vec2<i32>(1)), 0);
	// Metres along the view from the scene's surface to the face; the more aslant the face is seen, the longer that way is.
	let gap = abs(i.far * (1.0 - (1.0 - i.pos.z) / max(1.0 - z, 1.0e-7)));
	let ray = i.at - f.eye.xyz;
	let slant = max(abs(dot(n, ray)) / max(length(n) * length(ray), 1.0e-20), 0.2);
	let free = max(f.t.z * i.far, f.t.y / slant);
	let here = (1.0 - smoothstep(free, 2.0 * free, gap)) * (1.0 - 0.6 * smoothstep(90.0, 260.0, i.far));
	if (here * weight <= 0.0) { discard; }
	let light = min(picture * (255.0 / 128.0), vec3<f32>(1.0)) * weight;
	return vec4<f32>(min(light, vec3<f32>(1.0)) * (here * f.t.x), 0.0);
}
"#;

pub(super) struct Mirror {
	module: wgpu::ShaderModule,
	group: wgpu::BindGroupLayout,
	layout: wgpu::PipelineLayout,
	ubuf: wgpu::Buffer,
	pipe: Option<((wgpu::TextureFormat, u32), wgpu::RenderPipeline)>,
}

/// `a + b - a b`, the target's alpha kept.
const SCREEN: wgpu::BlendState = wgpu::BlendState {
	color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::OneMinusDst, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add },
	alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Zero, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add },
};

impl Mirror {
	fn new(device: &wgpu::Device, textures: &wgpu::BindGroupLayout) -> Self {
		let label = "mirror layer";
		let module = crate::viewer::registry::shader(&device, wgpu::ShaderModuleDescriptor { label: Some(label), source: wgpu::ShaderSource::Wgsl(crate::devtune::wgsl(label, std::borrow::Cow::Borrowed(MIRROR_WGSL))) });
		let frag = wgpu::ShaderStages::FRAGMENT;
		let group = crate::viewer::registry::group(&device, &wgpu::BindGroupLayoutDescriptor { label: Some(label), entries: &[
			wgpu::BindGroupLayoutEntry { binding: 0, visibility: wgpu::ShaderStages::VERTEX | frag, ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }, count: None },
			wgpu::BindGroupLayoutEntry { binding: 1, visibility: frag, ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Depth, view_dimension: wgpu::TextureViewDimension::D2, multisampled: crate::viewer::scene_msaa::msaa() > 1 }, count: None },
		] });
		let layout = crate::viewer::registry::layout(&device, &wgpu::PipelineLayoutDescriptor { label: Some(label), bind_group_layouts: &[Some(&group), Some(textures)], immediate_size: 0 });
		let ubuf = device.create_buffer(&wgpu::BufferDescriptor { label: Some(label), size: std::mem::size_of::<Frame>() as u64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
		Self { module, group, layout, ubuf, pipe: None }
	}

	fn make(&mut self, device: &wgpu::Device, key: (wgpu::TextureFormat, u32)) {
		if self.pipe.as_ref().is_some_and(|p| p.0 == key) {
			return;
		}
		let pipe = crate::viewer::registry::render(&device, &wgpu::RenderPipelineDescriptor {
			label: Some("mirror layer"),
			layout: Some(&self.layout),
			vertex: wgpu::VertexState { module: &self.module, entry_point: Some("vs_mirror"), compilation_options: Default::default(),
				buffers: &[Some(wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<GlossVert>() as u64, step_mode: wgpu::VertexStepMode::Vertex, attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Float32x3, 3 => Float32x4] })] },
			fragment: Some(wgpu::FragmentState { module: &self.module, entry_point: Some("fs_mirror"), compilation_options: Default::default(), targets: &[Some(wgpu::ColorTargetState { format: key.0, blend: Some(SCREEN), write_mask: wgpu::ColorWrites::COLOR })] }),
			primitive: Default::default(),
			depth_stencil: None,
			multisample: wgpu::MultisampleState { count: key.1, ..Default::default() },
			multiview_mask: None,
			cache: None,
		});
		self.pipe = Some((key, pipe));
	}
}

impl RetailGlow {
	/// Over the opaque scene, before its lamps (`shine_core`). `msaa` / `scene` = the attachment and its single-sample picture. No pass may be open.
	pub(super) fn mirror_layer(&mut self, device: &wgpu::Device, queue: &presenter::GatedQueue, enc: &mut wgpu::CommandEncoder, (msaa, scene): (&wgpu::TextureView, &wgpu::TextureView), depth: &wgpu::TextureView, u: &Uniforms) {
		let tune = crate::devtune::f32;
		let gain = tune("mirror_layer", 1.);
		let Some((textures, vb, runs)) = self.layers.faces().filter(|_| gain > 0.) else { return };
		let m = self.mirror.get_or_insert_with(|| Mirror::new(device, textures));
		m.make(device, (scene.texture().format(), msaa.texture().sample_count()));
		let (right, down) = layer::basis(&u.view_proj);
		let four = |v: [f32; 3]| [v[0], v[1], v[2], 0.];
		queue.write_buffer(&m.ubuf, 0, bytemuck::bytes_of(&Frame { vp: u.view_proj, eye: [u.eye[0], u.eye[1], u.eye[2], 0.], right: four(right), down: four(down), t: [gain, tune("mirror_near", 0.03), 0.003, 0.] }));
		let z = depth.texture().create_view(&wgpu::TextureViewDescriptor { aspect: wgpu::TextureAspect::DepthOnly, ..Default::default() });
		let bind = device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("mirror layer"), layout: &m.group,
			entries: &[wgpu::BindGroupEntry { binding: 0, resource: m.ubuf.as_entire_binding() }, wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&z) }] });
		let keep = wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store };
		{
			let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor { label: Some("mirror layer"), color_attachments: &[Some(crate::viewer::scene_msaa::level_att(msaa, scene, true, true, keep))],
				depth_stencil_attachment: None, timestamp_writes: crate::viewer::passtime::rw("mirror layer"), occlusion_query_set: None, multiview_mask: None });
			pass.set_pipeline(&m.pipe.as_ref().expect("mirror layer").1);
			pass.set_bind_group(0, &bind, &[]);
			pass.set_vertex_buffer(0, vb.slice(..));
			for (tex, range) in runs {
				pass.set_bind_group(1, tex, &[]);
				pass.draw(range.clone(), 0..1);
			}
		}
		crate::viewer::scene_msaa::flush(enc);
	}
}
