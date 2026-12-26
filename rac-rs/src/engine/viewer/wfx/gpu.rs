//! [PC] Weapon effects (b126 B0): the GPU side. Made on the first frame the kit has a card to draw (`WeaponFx::draw`), inside the build
//! guard (`pipe_guard::Effect::Wfx`: a refusal = the kit is off for the run and the retail sprites stay). One pipeline (wfx.wgsl), the
//! frame's cards in a storage buffer, the atlas array (atlas.rs: the code-drawn layer + the art layers, full mip chains) and [b133 WA2]
//! the explosion books (book.rs: RG8, full mip chains).
//! [b135 W1] Two pipelines over one layout: `pipe` (fs_wfx, every card but the ground marks) and `mark` (fs_wfx_mark, the ground marks
//! only, drawn first in the particle pass: RV134 B M1). The frame's cards are uploaded once (`upload`) and drawn as two instance ranges.

use super::super::firefx::FireEnv;
use super::super::*;
use super::atlas;
use super::book;
use super::budget::cards_cap;
use super::parts::Card;

pub(super) const WGSL: &str = include_str!("wfx.wgsl");

// Mounted action grades replace the particle shader. Use the same volume
// evaluation before either grade. Unknown shader layouts keep the flipbook.
fn charged(src: std::borrow::Cow<'static, str>) -> std::borrow::Cow<'static, str> {
    // Append the independent plasma entry points even when a mounted grade
    // doesn't match the optional fs_wfx substitutions below.
    // The installed action variants predate the wider kind field and the depth fixes.
	let src = src.replace("c.b.w % 16.0", "c.b.w % 32.0")
		.replace("const MARK_NEAR: f32 = 0.5;", "const MARK_NEAR: f32 = 0.04;")
		.replace("abs(nrm.z) / ln", "abs(nrm.z) / max(ln, 1.0e-10)")
		.replace("atan2(d.y, d.x)", "atan2(d.y, select(d.x, 1.0, all(d == vec2f(0.0))))");
	let src = super::look_rift::shader(src.into()); // g41
    let src = super::look_storm::shader(src); // g42
    let src = super::look_shock_nitro::shader(src); // g43
    let src = super::look_ry3no::shader(src); // g44
    let src = super::look_holo::shader(src); // g47
    let src = super::look_bouncer::shader(src); // g48
    let compact = src.lines().filter(|l| !l.trim().is_empty() && !l.trim_start().starts_with("//"))
		.collect::<Vec<_>>().join("\n");
	let mut shader = particles(compact.into()).into_owned();
    shader.push('\n');
    shader.push_str(&super::look_lash::shader_params());
    shader.push_str(include_str!("lash.wgsl"));
	shader.push_str(concat!("\n", include_str!("coil.wgsl")));
    shader.push_str(concat!("\n", include_str!("rift_bend.wgsl")));
    shader.into()
}

fn particles(src: std::borrow::Cow<'static, str>) -> std::borrow::Cow<'static, str> {
	const ALPHA: &str = "var a = clamp(tex.a * i.col.a, 0.0, 1.0);";
	let Some((head, body)) = src.split_once("@fragment fn fs_wfx(i: VOut) -> FxOut {") else { return src };
	if !body.contains(ALPHA) || !body.contains("var tex = vec4<f32>") { return src; }
	let head = head.replacen("} else if (kind == K_DECAL) {", r#"} else if (kind == 8.0) {
        let towards=unit_or(wu.eye.xyz-p,vec3f(0.,0.,1.));
        let offset=min(s*0.78,nd*0.45);
        w=p+towards*offset+(w-p)*max(0.55,1.0-offset/max(0.01,nd));
    } else if (kind == K_DECAL || kind == 7.0) {"#,1)
        .replacen("t2 * (q.y * s);","t2 * (q.y * select(s,0.5*c.m.w,kind == 7.0));",1)
        .replacen("o.fb.w = rim;",r#"o.fb.w = rim;
    if ((kind == 0.0 || kind == 3.0) && c.b.x <= -2.0 && c.f.x < 64.0) {
        o.mk.z = clamp(-2.0 - c.b.x, 0.0, 1.0);
    }
    if kind == 13.0 {o.fb=vec4f(c.g.x,c.f.w,0.,0.);}
	if kind == K_SEG && (c.g.x > 0. || c.g.x == -9.) {o.fb=vec4f(c.g.x,a,select(1.,5.,c.g.x == -9.),0.);}
    if (kind >= 10.0 && kind <= 12.0) { o.fb.x=c.g.x; }
    if (kind == 9.0) { o.fb=vec4f(c.g.x,age,0.0,0.0); }
    if (kind == 7.0 || kind == 8.0) {
        o.fb=c.c1;
        o.mk=vec4f(c.g.x,c.m.w/max(c.m.z,0.001),c.f.w,c.g.z);
    }"#,1);
	let head=head
        .replacen("let ctr = vec3<f32>(c.p0.xy, c.p0.z + MARK_UP - hh);",
            "let ctr = select(vec3f(c.p0.xy,c.p0.z+MARK_UP-hh),c.p0.xyz,c.g.z < -1.5);",1)
        .replacen("let rs = sqrt(rad * rad + hh * hh);","let rs=select(sqrt(rad*rad+hh*hh),rad,c.g.z < -1.5);",1)
        .replacen("o.mk = vec4<f32>(c.p0.xyz, rad);",r#"o.mk = vec4f(c.p0.xyz,rad);
    if c.g.z < -1.5 {
        o.fb=vec4f(a,c.g.x,-c.g.z,c.f.w);
        if c.g.z == -5.0 {o.fb=vec4f(c.b.xy,5.0,a);}
		else if c.g.z < -2.5 {o.fb=vec4f(c.b.xy,select(4.0,3.0,c.g.x>0.5),c.f.w);}
        o.col=c.c0;
    }"#,1)
        .replacen("return fs_mark(i, sp, sx, sy);",r#"if i.fb.z == 5.0 {return coil_surface(i,sp-i.mk.xyz,sx,sy);}
	if i.fb.z == 2.0 {return current_ground(i,sp-i.mk.xyz,sx,sy);}
    if i.fb.z >= 3.0 {return wfx_foot(i,sp-i.mk.xyz,sx,sy);}
    return fs_mark(i, sp, sx, sy);"#,1);
    let code = body.replacen(ALPHA, &format!("if (i.k.z == 6.0) {{ tex = wfx_ion(local, tex, wu.t.x); }}\n\t{ALPHA}"), 1)
        .replacen("var tex = vec4<f32>(0.0);",r#"if i.k.z == 13.0 || (i.k.z == K_SEG && i.fb.z == 5.0) {
		return coil_air(i,max(length(gx),length(gy))/max(0.001,i.cell.z));
	}
	if (i.k.z == K_SEG && i.fb.z == 1.0) {
        return current_bundle(i,2.0*max(abs(gx.y),abs(gy.y))/max(0.001,i.cell.z));
    }
    if (i.k.z >= 10.0 && i.k.z <= 12.0) {
        return wfx_detail(i,2.0*max(length(gx),length(gy))/max(0.001,i.cell.z));
    }
    if (i.k.z == 9.0) { return wfx_flake(i); }
    if (i.k.z == 7.0 || i.k.z == 8.0) {
        return wfx_field(i,2.0*max(length(gx),length(gy))/max(0.001,i.cell.z));
    }
    var tex = vec4<f32>(0.0);"#,1)
        .replacen("let rgb = tex.rgb * i.col.rgb * a;",r#"let emitted = tex.rgb * i.col.rgb * a;
    let white = min(emitted.r, min(emitted.g, emitted.b));
    let excess = max(white - 1.0, 0.0);
    let rgb = emitted * (1.0 - i.mk.z * excess / max(white, 1.0));"#,1);
	std::borrow::Cow::Owned(format!("{head}\n{}\n{}\n{}\n@fragment fn fs_wfx(i: VOut) -> FxOut {{{code}", include_str!("ion.wgsl"), include_str!("cells.wgsl"), concat!(include_str!("current.wgsl"),"\n",include_str!("detail.wgsl"))))
}

/// wfx.wgsl `WU`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct WfxU {
	eye: [f32; 4],
	right: [f32; 4],
	up: [f32; 4],
	/// (kit time s, soft distance m, glow gain, -).
	t: [f32; 4],
}

/// Soft-particle fade distance (m) and glow gain.
const SOFT_M: f32 = 0.3;
const GLOW: f32 = 1.0;

pub(super) struct Res {
	pipe: wgpu::RenderPipeline,
	pub(super) bend: wgpu::RenderPipeline,
	pub(super) lens: wgpu::RenderPipeline,
	pub(super) backdrop: wgpu::BindGroupLayout,
	lash: wgpu::RenderPipeline,
	/// [b135 W1] The ground marks' pipeline (wfx.wgsl `fs_wfx_mark`).
	mark: wgpu::RenderPipeline,
	ubuf: wgpu::Buffer,
	sbuf: wgpu::Buffer,
	pub(super) bind: wgpu::BindGroup,
	scene_layout: wgpu::BindGroupLayout,
	scene: std::cell::RefCell<Option<(wgpu::Buffer, wgpu::TextureView, wgpu::BindGroup)>>,
	cap: usize,
}

fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
	[a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn unit(v: [f32; 3]) -> [f32; 3] {
	let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-6);
	[v[0] / l, v[1] / l, v[2] / l]
}

/// The atlas array: every layer and mip of `atlas::chain()`.
fn atlas_view(env: &FireEnv<'_>) -> wgpu::TextureView {
	let layers = atlas::layers().max(1);
	let size = wgpu::Extent3d { width: atlas::LAYER, height: atlas::LAYER, depth_or_array_layers: layers };
	let tex = env.device.create_texture(&wgpu::TextureDescriptor { label: Some("wfx atlas"), size, mip_level_count: atlas::MIPS, sample_count: 1, dimension: wgpu::TextureDimension::D2, format: wgpu::TextureFormat::Rgba8Unorm, usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST, view_formats: &[] });
	for (z, mips) in atlas::chain().iter().enumerate().take(layers as usize) {
		for (l, data) in mips.iter().enumerate().take(atlas::MIPS as usize) {
			let w = (atlas::LAYER >> l).max(1);
			if data.len() < (w * w * 4) as usize {
				continue;
			}
			let origin = wgpu::Origin3d { x: 0, y: 0, z: z as u32 };
			env.queue.write_texture(wgpu::TexelCopyTextureInfo { texture: &tex, mip_level: l as u32, origin, aspect: wgpu::TextureAspect::All }, data, wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(w) }, wgpu::Extent3d { width: w, height: w, depth_or_array_layers: 1 });
		}
	}
	// (A one-layer texture's default view is D2: the array view is asked for by name.)
	tex.create_view(&wgpu::TextureViewDescriptor { label: Some("wfx atlas"), dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() })
}

/// [b133 WA2] The explosion books (book.rs): every book and mip of `book::chain()`, RG8.
fn book_view(env: &FireEnv<'_>) -> wgpu::TextureView {
	let chain = book::chain();
	let layers = (chain.len() as u32).max(1);
	let size = wgpu::Extent3d { width: book::SIZE, height: book::SIZE, depth_or_array_layers: layers };
	let tex = env.device.create_texture(&wgpu::TextureDescriptor { label: Some("wfx books"), size, mip_level_count: book::MIPS, sample_count: 1, dimension: wgpu::TextureDimension::D2, format: wgpu::TextureFormat::Rg8Unorm, usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST, view_formats: &[] });
	for (z, mips) in chain.iter().enumerate() {
		for (l, data) in mips.iter().enumerate().take(book::MIPS as usize) {
			let w = (book::SIZE >> l).max(1);
			if data.len() < (w * w * 2) as usize {
				continue;
			}
			let origin = wgpu::Origin3d { x: 0, y: 0, z: z as u32 };
			env.queue.write_texture(wgpu::TexelCopyTextureInfo { texture: &tex, mip_level: l as u32, origin, aspect: wgpu::TextureAspect::All }, data, wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 2), rows_per_image: Some(w) }, wgpu::Extent3d { width: w, height: w, depth_or_array_layers: 1 });
		}
	}
	tex.create_view(&wgpu::TextureViewDescriptor { label: Some("wfx books"), dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() })
}

// WFX art stays straight RGBA8. The texture-pack PNG reader doubles alpha
// for GS replacements, so use the straight-alpha reader here.
type LashLevel = (u32, u32, Vec<[u8; 4]>);
type LashLayers = Vec<Vec<LashLevel>>;
static LASH_ART: std::sync::OnceLock<std::sync::Mutex<Option<LashLayers>>> = std::sync::OnceLock::new();
fn lash_art() -> &'static std::sync::Mutex<Option<LashLayers>> {
	LASH_ART.get_or_init(|| std::sync::Mutex::new(Some(decode_lash())))
}
pub(super) fn prewarm_lash() {
	static START: std::sync::Once = std::sync::Once::new();
	START.call_once(|| {
		if std::thread::Builder::new()
			.name("wfx plasma".into())
			.spawn(|| {
				let _art = lash_art();
			})
			.is_err()
		{
			let _art = lash_art();
		}
	});
}
pub(super) fn wait_lash_art() { let _art = lash_art(); }
pub(super) fn lash_ready() -> bool {
	LASH_ART.get().is_some()
}
fn decode_lash() -> LashLayers {
	macro_rules! images {
        ($($name:literal),*) => { [$(include_bytes!(concat!("lash/", $name, ".png")).as_slice()),*] }
    }
	let pngs = images!(
		"blade", "filament", "wake", "bolt0", "bolt1", "bolt2", "bolt3", "bolt4", "bolt5", "bolt6", "bolt7", "burst", "emitter", "spark0", "spark1"
	);
	let coil = [
		include_bytes!("coil/knot.png").as_slice(), include_bytes!("coil/fork.png").as_slice(),
		include_bytes!("coil/scatter.png").as_slice(), include_bytes!("coil/surface.png").as_slice(),
	];
	pngs.iter().chain(&coil[..3])
		.chain(&super::look_shock_nitro::PAINT)
		.chain(&super::look_ry3no::PAINT)
		.chain([include_bytes!("holo_arc.png").as_slice()].iter())
		.chain(&coil[3..])
		.chain([include_bytes!("rift/paint.png").as_slice(), include_bytes!("storm.png").as_slice()].iter())
		.map(|png| {
			let (w, h, pixels) = crate::omni::draw_art::png::decode(png).expect("embedded plasma mask");
			let mut chain = vec![(w as u32, h as u32, pixels)];
			while let Some(&(w, h, ref src)) = chain.last() {
				if w == 1 && h == 1 {
					break;
				}
				let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
				let mut mip = Vec::with_capacity((nw * nh) as usize);
				// Alpha-weighted reduction. Include the last texel at odd sizes.
				for y in 0..nh {
					for x in 0..nw {
						let mut sum = [0u32; 3];
						let (mut alpha, mut count) = (0u32, 0);
						for j in y * h / nh..(y + 1) * h / nh {
							for i in x * w / nw..(x + 1) * w / nw {
								let p = src[(j * w + i) as usize];
								let a = p[3] as u32;
								for k in 0..3 {
									sum[k] += p[k] as u32 * a;
								}
								alpha += a;
								count += 1;
							}
						}
						let [r, g, b] = sum.map(|v| ((v + alpha / 2) / alpha.max(1)) as u8);
						mip.push([r, g, b, ((alpha + count / 2) / count) as u8]);
					}
				}
				chain.push((nw, nh, mip));
			}
			chain
		})
		.collect()
}
fn lash_views(env: &FireEnv<'_>) -> [wgpu::TextureView; 10] {
	let layers = lash_art().lock().unwrap_or_else(|e| e.into_inner()).take().unwrap_or_else(decode_lash);
	// Keep the six lash slots fixed. Separate layers prevent bleed at coarse mips.
	[(0, 3), (3, 8), (11, 1), (12, 1), (13, 1), (14, 1), (15, 20), (35, 1), (36, 1), (37, 1)].map(|(start, count)| {
		let mips = &layers[start];
		let size = wgpu::Extent3d {
			width: mips[0].0,
			height: mips[0].1,
			depth_or_array_layers: count as u32,
		};
		let tex = env.device.create_texture(&wgpu::TextureDescriptor {
			label: Some("wfx plasma masks"),
			size,
			mip_level_count: mips.len() as u32,
			sample_count: 1,
			dimension: wgpu::TextureDimension::D2,
			format: wgpu::TextureFormat::Rgba8Unorm,
			usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
			view_formats: &[],
		});
		for (z, chain) in layers[start..start + count].iter().enumerate() {
			for (l, (w, h, data)) in chain.iter().enumerate() {
				let origin = wgpu::Origin3d { x: 0, y: 0, z: z as u32 };
				env.queue.write_texture(
					wgpu::TexelCopyTextureInfo {
						texture: &tex,
						mip_level: l as u32,
						origin,
						aspect: wgpu::TextureAspect::All,
					},
					bytemuck::cast_slice(data),
					wgpu::TexelCopyBufferLayout {
						offset: 0,
						bytes_per_row: Some(w * 4),
						rows_per_image: Some(*h),
					},
					wgpu::Extent3d {
						width: *w,
						height: *h,
						depth_or_array_layers: 1,
					},
				);
			}
		}
		tex.create_view(&wgpu::TextureViewDescriptor {
			dimension: Some(if count > 1 {
				wgpu::TextureViewDimension::D2Array
			} else {
				wgpu::TextureViewDimension::D2
			}),
			..Default::default()
		})
	})
}

impl Res {
	pub(super) fn new(env: &FireEnv<'_>) -> Res {
		let device = env.device;
		let variant = charged(crate::viewer::studio::action::auxiliary("wfx", WGSL));
		let module = crate::viewer::registry::shader(&device, wgpu::ShaderModuleDescriptor { label: Some("wfx"), source: wgpu::ShaderSource::Wgsl(crate::devtune::wgsl("wfx", variant)) });
		let view = atlas_view(env);
		let books = book_view(env);
		let lash = lash_views(env);
		atlas::release(); // [b134 EN] the CPU copies (~21 MiB) are not read again
		let cl = wgpu::AddressMode::ClampToEdge;
		let lin = wgpu::FilterMode::Linear;
		let samp = device.create_sampler(&wgpu::SamplerDescriptor { label: Some("wfx"), address_mode_u: cl, address_mode_v: cl, mag_filter: lin, min_filter: lin, mipmap_filter: wgpu::MipmapFilterMode::Linear, ..Default::default() });
		let repeat = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("plasma strips"), address_mode_u: wgpu::AddressMode::Repeat, address_mode_v: cl,
            mag_filter: lin, min_filter: lin, mipmap_filter: wgpu::MipmapFilterMode::Linear, ..Default::default()
        });
        let cap = cards_cap(3) + super::look_lash::CAP + super::look_bouncer::CAP;
		let ubuf = device.create_buffer(&wgpu::BufferDescriptor { label: Some("wfx"), size: std::mem::size_of::<WfxU>() as u64, usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
		let sbuf = device.create_buffer(&wgpu::BufferDescriptor { label: Some("wfx cards"), size: (cap * std::mem::size_of::<Card>()) as u64, usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false });
		let (vs, fs, vf) = (wgpu::ShaderStages::VERTEX, wgpu::ShaderStages::FRAGMENT, wgpu::ShaderStages::VERTEX_FRAGMENT);
		let e = |binding, visibility, ty| wgpu::BindGroupLayoutEntry { binding, visibility, ty, count: None };
		let mask = |binding| e(binding, fs, wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: if binding < 7 || binding == 12 { wgpu::TextureViewDimension::D2Array } else { wgpu::TextureViewDimension::D2 },
            multisampled: false,
        });
        let layout = crate::viewer::registry::group(&device, &wgpu::BindGroupLayoutDescriptor {
			label: Some("wfx"),
			entries: &[
				e(0, vf, wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }),
				e(1, vs, wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: true }, has_dynamic_offset: false, min_binding_size: None }),
				e(2, fs, wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2Array, multisampled: false }),
				e(3, fs, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
				e(4, fs, wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2Array, multisampled: false }),
                mask(5), mask(6), mask(7), mask(8), mask(9), mask(10), mask(12), mask(13),
                mask(14), // g41
                mask(15), // g42
                e(11, fs, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
			],
		});
		let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
			label: Some("wfx"),
			layout: &layout,
			entries: &[
				wgpu::BindGroupEntry { binding: 0, resource: ubuf.as_entire_binding() },
				wgpu::BindGroupEntry { binding: 1, resource: sbuf.as_entire_binding() },
				wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&view) },
				wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&samp) },
				wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::TextureView(&books) },
				wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(&lash[0]) },
				wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(&lash[1]) },
				wgpu::BindGroupEntry { binding: 7, resource: wgpu::BindingResource::TextureView(&lash[2]) },
				wgpu::BindGroupEntry { binding: 8, resource: wgpu::BindingResource::TextureView(&lash[3]) },
				wgpu::BindGroupEntry { binding: 9, resource: wgpu::BindingResource::TextureView(&lash[4]) },
				wgpu::BindGroupEntry { binding: 10, resource: wgpu::BindingResource::TextureView(&lash[5]) },
                wgpu::BindGroupEntry { binding: 11, resource: wgpu::BindingResource::Sampler(&repeat) },
			wgpu::BindGroupEntry { binding: 12, resource: wgpu::BindingResource::TextureView(&lash[6]) },
			wgpu::BindGroupEntry { binding: 13, resource: wgpu::BindingResource::TextureView(&lash[7]) },
			wgpu::BindGroupEntry { binding: 14, resource: wgpu::BindingResource::TextureView(&lash[8]) }, // g41
			wgpu::BindGroupEntry { binding: 15, resource: wgpu::BindingResource::TextureView(&lash[9]) }, // g42
			],
		});
		// The world layout has ten sampled textures. Only the two matrices
		// and the optional action palette are consumed by these pipelines.
		let l0 = crate::viewer::registry::group(&device, &wgpu::BindGroupLayoutDescriptor {
			label: Some("wfx camera and palette"),
			entries: &[
				e(0, vf, wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None }),
				e(17, fs, wgpu::BindingType::Texture {
					sample_type: wgpu::TextureSampleType::Float { filterable: true },
					view_dimension: wgpu::TextureViewDimension::D2Array, multisampled: false,
				}),
			],
		});
		let pl = crate::viewer::registry::layout(&device, &wgpu::PipelineLayoutDescriptor { label: Some("wfx"), bind_group_layouts: &[Some(&l0), Some(&layout), Some(env.partfx.soft_layout())], immediate_size: 0 });
		let bf = |src_factor, dst_factor| wgpu::BlendComponent { src_factor, dst_factor, operation: wgpu::BlendOperation::Add };
		use wgpu::BlendFactor::{One, OneMinusSrcAlpha};
		let (pre, add) = (bf(One, OneMinusSrcAlpha), bf(One, One));
		let targets = [Some(wgpu::ColorTargetState { format: env.format, blend: Some(wgpu::BlendState { color: pre, alpha: pre }), write_mask: wgpu::ColorWrites::ALL }), Some(wgpu::ColorTargetState { format: partfx::glow_format(), blend: Some(wgpu::BlendState { color: add, alpha: add }), write_mask: wgpu::ColorWrites::ALL })];
		// Only local coverage and emission. The scene bright pass sees this once.
		// Preserve scene alpha for the subsequent resolve.
		let mut over = targets.clone();
		for target in over.iter_mut().flatten() {
			target.write_mask = wgpu::ColorWrites::COLOR;
		}
		let backdrop = crate::viewer::registry::group(device, &wgpu::BindGroupLayoutDescriptor {
			label: Some("rift backdrop"), entries: &[mask(18), mask(19)],
		});
		let bend_layout = crate::viewer::registry::layout(device, &wgpu::PipelineLayoutDescriptor {
			label: Some("rift bend"), immediate_size: 0,
			bind_group_layouts: &[Some(&l0), Some(&layout), Some(env.partfx.soft_layout()), Some(&backdrop)],
		});
		let make = |vs: &'static str, label: &'static str, fs: &'static str, targets: &[Option<wgpu::ColorTargetState>]| {
			let resolved = matches!(label, "rift bend" | "rift head");
			crate::viewer::registry::render(&device, &wgpu::RenderPipelineDescriptor {
				label: Some(label),
				layout: Some(if fs == "fs_rift_bend" { &bend_layout } else { &pl }),
				vertex: wgpu::VertexState { module: &module, entry_point: Some(vs), compilation_options: Default::default(), buffers: &[] },
				fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some(fs), compilation_options: Default::default(), targets }),
				primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
				depth_stencil: (!resolved).then_some(wgpu::DepthStencilState { format: env.depth_format, depth_write_enabled: Some(false), depth_compare: Some(wgpu::CompareFunction::Less), stencil: Default::default(), bias: Default::default() }),
				multisample: wgpu::MultisampleState { count: if resolved { 1 } else { msaa() }, ..Default::default() },
				multiview_mask: None,
				cache: None,
			})
		};
		let (pipe, mark) = (make("vs_wfx", "wfx", "fs_wfx", &targets), make("vs_wfx", "wfx marks", "fs_wfx_mark", &targets));
		over[1].as_mut().unwrap().write_mask = wgpu::ColorWrites::empty();
        let lash = make("vs_lash", "wfx lash", "fs_lash", &over);
		// The resolved pass replaces covered colour and light together.
		// The shader does the occlusion blend. Preserve both coverage channels.
		for target in over.iter_mut().flatten() {
			target.write_mask = wgpu::ColorWrites::COLOR;
			target.blend = None;
		}
		let bend = make("vs_wfx", "rift bend", "fs_rift_bend", &over);
		let lens = make("vs_wfx", "rift head", "fs_wfx", &targets);
		Res { pipe, mark, lash, bend, lens, backdrop, ubuf, sbuf, bind, cap, scene_layout: l0, scene: Default::default() }
	}

	/// [P88 MEMORY] Lets go of the level's plates; the next draw binds the new ones.
	pub(super) fn forget_scene(&self) {
		*self.scene.borrow_mut() = None;
	}

	pub(super) fn set_scene(&self, pass: &mut wgpu::RenderPass<'_>, device: &wgpu::Device, (camera, plates): (&wgpu::Buffer, &wgpu::TextureView)) {
		let mut cache = self.scene.borrow_mut();
		if cache.as_ref().is_none_or(|(u, p, _)| u != camera || p != plates) {
			let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
				label: Some("wfx camera and palette"), layout: &self.scene_layout,
				entries: &[
					wgpu::BindGroupEntry { binding: 0, resource: camera.as_entire_binding() },
					wgpu::BindGroupEntry { binding: 17, resource: wgpu::BindingResource::TextureView(plates) },
				],
			});
			*cache = Some((camera.clone(), plates.clone(), bind));
		}
		if let Some((_, _, bind)) = cache.as_ref() { pass.set_bind_group(0, bind, &[]); }
	}

	/// [b130 E] First-use warm-up: one invisible card (born in the far future: the vertex shader returns a degenerate triangle, no
	/// fragment) through the full draw state, on the frame the pipeline is made, not at the first shot. Pictures unchanged.
	pub(super) fn warm(&self, pass: &mut wgpu::RenderPass<'_>, env: &FireEnv<'_>, cam: &Camera, t: f32) {
		let card = Card { p0: [0.0, 0.0, 0.0, 1.0e9], v0: [0.0, 0.0, 0.0, 1.0], ..Default::default() };
		if self.upload(env, cam, t, &[card]) == 1 {
			self.draw_range(pass, true, 0..1);
			self.draw_range(pass, false, 0..1);
			self.draw_lash(pass, 0..1);
		}
	}

	/// [b135 W1] The frame's cards into the card buffer (once per frame: a second `write_buffer` in the same submission would replace
	/// the first for both draws), `t` = kit time; returns how many fit (`cap`).
	pub(super) fn upload(&self, env: &FireEnv<'_>, cam: &Camera, t: f32, cards: &[Card]) -> u32 {
		let n = cards.len().min(self.cap);
		if n == 0 {
			return 0;
		}
		let f = [cam.pitch.cos() * cam.yaw.cos(), cam.pitch.cos() * cam.yaw.sin(), cam.pitch.sin()];
		let right = unit(cross3(f, cam.up));
		let up = cross3(right, f);
		let u = WfxU { eye: [cam.pos[0], cam.pos[1], cam.pos[2], 0.0], right: [right[0], right[1], right[2], 0.0], up: [up[0], up[1], up[2], 0.0], t: [t, SOFT_M, GLOW, 0.0] };
		env.queue.write_buffer(&self.ubuf, 0, bytemuck::bytes_of(&u));
		env.queue.write_buffer(&self.sbuf, 0, bytemuck::cast_slice(&cards[..n]));
		n as u32
	}

	/// All plasma cards share the same depth-tested instance range.
	pub(super) fn draw_lash(&self, pass: &mut wgpu::RenderPass<'_>, range: std::ops::Range<u32>) {
		if range.is_empty() { return; }
		pass.set_pipeline(&self.lash);
		pass.set_bind_group(1, &self.bind, &[]);
		pass.draw(0..6, range);
	}
	pub(super) fn draw_range(&self, pass: &mut wgpu::RenderPass<'_>, marks: bool, range: std::ops::Range<u32>) {
		if range.is_empty() {
			return;
		}
		pass.set_pipeline(if marks { &self.mark } else { &self.pipe });
		pass.set_bind_group(1, &self.bind, &[]);
		pass.draw(0..6, range);
		crate::viewer::passtime::lap(pass, if marks { "wfx_mark" } else { "wfx" });
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	/// Validate the complete mounted shader, including plasma entry points; the uniform block is 64 bytes and a card 128.
	#[test]
	fn wfx_shader_validates() {
		let source = super::charged(WGSL.into());
		let m = naga::front::wgsl::parse_str(&source).unwrap_or_else(|e| panic!("wfx: {}", e.emit_to_string(&source)));
		let names: Vec<_> = m.entry_points.iter().map(|e| e.name.as_str()).collect();
		for want in ["vs_wfx", "fs_wfx", "fs_wfx_mark", "vs_lash", "fs_lash"] {
			assert!(names.contains(&want), "missing entry {want}");
		}
		let mut v = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all());
		v.validate(&m).unwrap_or_else(|e| panic!("wfx validates: {e:?}"));
		assert_eq!(std::mem::size_of::<WfxU>(), 64);
		assert_eq!(std::mem::size_of::<Card>(), 128);
	}

	/// DX12 parity: the shader also goes through naga's HLSL writer (as firefx `fire_shader_writes_hlsl`).
	#[cfg(windows)]
	#[test]
	fn wfx_shader_writes_hlsl() {
		let source = super::charged(WGSL.into());
		let m = naga::front::wgsl::parse_str(&source).expect("wgsl parse");
		let info = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all()).validate(&m).expect("wgsl validate");
		let (options, pipeline) = (naga::back::hlsl::Options::default(), naga::back::hlsl::PipelineOptions::default());
		let mut out = String::new();
		naga::back::hlsl::Writer::new(&mut out, &options, &pipeline).write(&m, &info, None).expect("HLSL writes");
		assert!(out.contains("vs_wfx") && out.contains("fs_wfx") && out.contains("fs_wfx_mark"), "the entry points are in the HLSL");
	}
}
