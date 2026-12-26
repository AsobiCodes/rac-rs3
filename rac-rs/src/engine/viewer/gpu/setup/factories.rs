//! Setup factories shared by both boot modes. Keep the original creation order.
use super::super::*;
use wgpu::{BindGroupLayout as B,TextureFormat as F,Sampler as S,RenderPipeline as P};

pub(super) fn layouts(device:&wgpu::Device)->(B,B,wgpu::PipelineLayout) {
		let ulayout = crate::viewer::registry::group(&device, &wgpu::BindGroupLayoutDescriptor {
			label: Some("uniforms"),
			entries: &crate::viewer::studio::trace::layout(&device,&[
				wgpu::BindGroupLayoutEntry {
					binding: 0,
					visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
					ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
					count: None,
				},
				wgpu::BindGroupLayoutEntry {
					binding: 1,
					visibility: wgpu::ShaderStages::FRAGMENT,
					ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Depth, view_dimension: wgpu::TextureViewDimension::D2Array, multisampled: false },
					count: None,
				},
				wgpu::BindGroupLayoutEntry { binding: 2, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison), count: None }, crate::viewer::volfog::soft::LAYOUT_ENTRY, crate::viewer::metalenv::LAYOUT_ENTRIES[0], crate::viewer::metalenv::LAYOUT_ENTRIES[1], crate::viewer::metalenv::LAYOUT_ENTRIES[2], crate::viewer::metalenv::LAYOUT_ENTRIES[3], crate::viewer::metalenv::LAYOUT_ENTRIES[4], crate::viewer::metalenv::LAYOUT_ENTRIES[5], crate::viewer::sunshadow::omni_mom::LAYOUT_ENTRY, crate::viewer::sunshadow::tiles::LAYOUT_ENTRY,
				crate::viewer::studio::LAYOUT[0], crate::viewer::studio::LAYOUT[1], crate::viewer::studio::LAYOUT[2], crate::viewer::studio::LAYOUT[3],
			]),
		});
		let tex_layout = crate::viewer::registry::group(&device, &wgpu::BindGroupLayoutDescriptor {
			label: Some("texture"),
			entries: &[
				wgpu::BindGroupLayoutEntry {
					binding: 0,
					visibility: wgpu::ShaderStages::FRAGMENT,
					ty: wgpu::BindingType::Texture {
						sample_type: wgpu::TextureSampleType::Float { filterable: true },
						view_dimension: wgpu::TextureViewDimension::D2,
						multisampled: false,
					},
					count: None,
				},
				wgpu::BindGroupLayoutEntry {
					binding: 1,
					visibility: wgpu::ShaderStages::FRAGMENT,
					ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
					count: None,
				},
			],
		});
		let layout = crate::viewer::registry::layout(&device, &wgpu::PipelineLayoutDescriptor {
			label: Some("level"),
			bind_group_layouts: &[Some(&ulayout), Some(&tex_layout)],
			immediate_size: 0,
		});

    (ulayout,tex_layout,layout)
}

pub(super) struct Base {
    pub(super) line_pipeline:P,
    pub(super) sky_pipeline:P,
    pub(super) clear_pipeline:P,
    pub(super) sky_add_pipeline:P,
    pub(super) hud_pipeline:[P;8],
    pub(super) p5_pipeline:Option<P>,
    pub(super) part_pipelines:[P;14],
    pub(super) strip_pipeline:P,
    pub(super) pool_pipeline:P,
    pub(super) pool_add_pipeline:P,
    pub(super) ocean_pipeline:[P;6],
    pub(super) ocean_g_pipeline:[P;4],
    pub(super) sets:crate::viewer::metalpipe::LevelSets,
}

pub(super) fn level(device:&wgpu::Device,layout:&wgpu::PipelineLayout,
    level_mods:&crate::viewer::flitquad::Modules,basic:Option<crate::viewer::flitquad::Modules>,
    format:F,depth_format:F)->Base {
		// [PC] Metal On / Off sets (metalpipe.rs): the level pipelines that can reach the metal look are built per set on first use.
		let lm = crate::viewer::metalpipe::LevelMaker { device: device.clone(), layout: layout.clone(), mods: level_mods.clone(), format: format, depth_format };
		let simple = basic.map(|mods| crate::viewer::metalpipe::LevelMaker { device: device.clone(), layout: layout.clone(), mods, format: format, depth_format });
		let make_prim = |vs: &str, fs: &str, blend: Option<wgpu::BlendState>, depth_write: bool, compare: wgpu::CompareFunction, primitive: wgpu::PrimitiveState| {
			let select = if fs.starts_with("fs_hud") || fs.starts_with("fs_ocean") || fs == "fs_line" { simple.as_ref().unwrap_or(&lm) } else { &lm };
			let built = select.prim(crate::viewer::metalpipe::set(true, true) /* no FIRE bit: the plain module (flitquad.rs) */, vs, fs, blend, depth_write, compare, primitive);
			crate::viewer::compile_progress::completed();
			built
		};
		let make_cull = |vs: &str, fs: &str, blend: Option<wgpu::BlendState>, depth_write: bool, compare: wgpu::CompareFunction, cull: Option<wgpu::Face>| make_prim(vs, fs, blend, depth_write, compare, wgpu::PrimitiveState { cull_mode: cull, ..Default::default() });
		let make = |vs: &str, fs: &str, blend: Option<wgpu::BlendState>, depth_write: bool, compare: wgpu::CompareFunction| make_cull(vs, fs, blend, depth_write, compare, None);
		// KER-92: pool draw mode 2, GS PRIM line + IIP, ALPHA_1 0x44 (alpha-over), depth-tested as the particles, no writes.
		if crate::viewer::registry::enabled() {crate::gscap::boot_capture();}
		crate::viewer::registry::step("modules");
		let line_pipeline = make_prim("vs", "fs_line", Some(wgpu::BlendState::ALPHA_BLENDING), false, crate::gs_state::ztest(), wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::LineList, ..Default::default() });
		let sets = crate::viewer::metalpipe::level_sets(&lm, crate::gs_state::ztest());
		let sky_pipeline = make("vs_sky", "fs_sky", Some(wgpu::BlendState::ALPHA_BLENDING), false, wgpu::CompareFunction::LessEqual);
		let clear_pipeline = make("vs_hudz", "fs_hud", Some(wgpu::BlendState::ALPHA_BLENDING), true, wgpu::CompareFunction::Always);
		// GS draw flags 0x48 (alpha) and 0x44 (additive) [I]: depth-tested, no depth writes.
		let additive = wgpu::BlendState {
			color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::SrcAlpha, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add },
			alpha: wgpu::BlendComponent::OVER,
		};
		// ARI-4: the sky sprites blend additively (ALPHA_1 0x48) at the far plane like the shells.
		let sky_add_pipeline = make("vs_sky", "fs_sky", Some(additive), false, wgpu::CompareFunction::LessEqual);
		let hud_pipeline = [
			make("vs_hud", "fs_hud", Some(wgpu::BlendState::ALPHA_BLENDING), false, wgpu::CompareFunction::Always),
			make("vs_hud", "fs_hud", Some(additive), false, wgpu::CompareFunction::Always),
			// REN-9b: the item-panel blit is opaque (GS ALPHA FIX 0x80 = Cs).
			make("vs_hud", "fs_hud", None, false, wgpu::CompareFunction::Always),
			// Retail mode: the GS overlay is premultiplied colour plus transmission, out = Cs + As * Cd.
			make(
				"vs_hud",
				"fs_hud",
				Some(wgpu::BlendState {
					color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::SrcAlpha, operation: wgpu::BlendOperation::Add },
					alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Zero, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add },
				}),
				false,
				wgpu::CompareFunction::Always,
			),
			// Retail screen filter (`RETAIL_FILTER_TEX`): GS ALPHA 0x42 Cd - Cs*As (unorm target: clamped at 0).
			make("vs_hud", "fs_hud_flat", Some(wgpu::BlendState { color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::ReverseSubtract }, alpha: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Zero, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add } }), false, wgpu::CompareFunction::Always),
			make("vs_up", "fs_up_back", Some(wgpu::BlendState::ALPHA_BLENDING), true, wgpu::CompareFunction::Always), make("vs_up", "fs_up_model", Some(wgpu::BlendState::ALPHA_BLENDING), true, wgpu::CompareFunction::LessEqual), make("vs_up", "fs_up_front", Some(wgpu::BlendState::ALPHA_BLENDING), false, wgpu::CompareFunction::Always),
		];
		// Finish the inexpensive sets first. The card can show actual progress
		// before the driver enters its longest static-scene compile.
		crate::viewer::registry::step("HUD and sky");
		let p5_pipeline = std::env::var_os("RAC_P5_SCENES").map(|_| make("vs_p5", "fs", None, true, crate::gs_state::ztest()));
		let part_pipelines = crate::viewer::gpu::part_pipes::part_pipelines(&make, additive);
		// BRIDGE-23: GS ALPHA A=Cs B=Cd C=FIX D=Cd, out = Cs * k + Cd * (1 - k) with k = the blend constant (FIX / 128).
		let fix_blend = wgpu::BlendState {
			color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Constant, dst_factor: wgpu::BlendFactor::OneMinusConstant, operation: wgpu::BlendOperation::Add },
			alpha: wgpu::BlendComponent::OVER,
		};
		// The strip callbacks inherit the frame's TEST_1 0x5360b (ZTST GEQUAL, set after the sky pass; our notes):
		// the nearer or equal z passes = LessEqual on rac-rs depth (our notes, Kalebo glass).
		let strip_pipeline = make("vs", "fs_part_fix", Some(fix_blend), false, wgpu::CompareFunction::LessEqual);
		// The Hoven pools: TEST_1/2 0x50000 (ZTE, ZTST GEQUAL: the nearer or equal z passes, so pass 2 lands on pass 1) and Z written
		// (our notes, Hoven water pools).
		let pool_pipeline = make("vs", "fs_part_fix", Some(fix_blend), true, wgpu::CompareFunction::LessEqual);
		// Effects layer, ALPHA A=Cs B=0 C=FIX D=Cd (0x68): out = Cs * k + Cd, no Z write (WorldStrip.add).
		let fix_add = wgpu::BlendState {
			color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::Constant, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add },
			alpha: wgpu::BlendComponent::OVER,
		};
		let pool_add_pipeline = make("vs", "fs_part_fix", Some(fix_add), false, wgpu::CompareFunction::LessEqual);
		// ARI-49b: the Aridia ocean is opaque (ALPHA FIX 0x80 = Cs) and writes Z (TEST_1 0x5360a, no alpha test); its
		// own fog words and FOGCOL, or the level fog while the Visibomb is live.
		// KER-30: the Kerwan ocean (FIX 0x20 < 0x80) blends (Cs - Cd) * FIX / 128 + Cd with the BRIDGE-23 constant blend,
		// depth-tested without Z write (TEST_1 0x5370b: vertex alpha 0 fails the alpha test, RGB only); its own fog
		// (fs_ocean_k), or the level fog while the Visibomb is live. Index = (fix < 0x80) * 2 + level fog.
		let ocean_pipeline = [
			make("vs", "fs_ocean", None, true, crate::gs_state::ztest()),
			make("vs", "fs_part_fix", None, true, crate::gs_state::ztest()),
			make("vs", "fs_ocean_k", Some(fix_blend), false, crate::gs_state::ztest()),
			make("vs", "fs_part_fix", Some(fix_blend), false, crate::gs_state::ztest()),
			// Retail-mode RAM oceans (`fs_ocean_f`): 4 = opaque (FIX 0x80), 5 = FIX-blended.
			make("vs", "fs_ocean_f", None, true, crate::gs_state::ztest()),
			make("vs", "fs_ocean_f", Some(fix_blend), false, crate::gs_state::ztest()),
		];
		// Retail mode: the oceans of Rilgar, Umbris and Gaspar (own fog per vertex, `fs_ocean_g`): opaque with Z, or FIX-blended without Z.
		// 2 / 3 = the Gaspar second lava pass (coplanar with the first: GS TEST ZTST GEQUAL = nearer or equal passes).
		let ocean_g_pipeline = [
			make("vs", "fs_ocean_g", None, true, crate::gs_state::ztest()),
			make("vs", "fs_ocean_g", Some(fix_blend), false, crate::gs_state::ztest()),
			make("vs", "fs_ocean_g", None, true, wgpu::CompareFunction::LessEqual),
			make("vs", "fs_ocean_g", Some(fix_blend), false, wgpu::CompareFunction::LessEqual),
		];

    Base { line_pipeline, sky_pipeline, clear_pipeline, sky_add_pipeline, hud_pipeline, p5_pipeline, part_pipelines, strip_pipeline, pool_pipeline, pool_add_pipeline, ocean_pipeline, ocean_g_pipeline, sets }
}

pub(super) fn samplers(device:&wgpu::Device)->(S,S,[S;3],S) {
		let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
			address_mode_u: wgpu::AddressMode::Repeat,
			address_mode_v: wgpu::AddressMode::Repeat,
			mag_filter: wgpu::FilterMode::Linear,
			min_filter: wgpu::FilterMode::Linear,
			mipmap_filter: wgpu::MipmapFilterMode::Linear,
			anisotropy_clamp: 8,
			..Default::default()
		});
		// Shrub billboards: GS CLAMP_1 = 5 clamps both axes; the mip level is chosen in the shader, so the sampler only filters within it.
		let clamp_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
			address_mode_u: wgpu::AddressMode::ClampToEdge,
			address_mode_v: wgpu::AddressMode::ClampToEdge,
			mag_filter: wgpu::FilterMode::Linear,
			min_filter: wgpu::FilterMode::Linear,
			mipmap_filter: wgpu::MipmapFilterMode::Nearest,
			..Default::default()
		});
		// Shrub meshes: the material's GS CLAMP_1 (shrubs::WRAP_SHIFT) clamps u (wrap 1), v (wrap 2) or both (wrap 3); same filtering
		// as `sampler`. Repeat (wrap 0) is `sampler` itself.
		let wrap_samplers = [(true, false), (false, true), (true, true)].map(|(cu, cv)| {
			let mode = |c: bool| if c { wgpu::AddressMode::ClampToEdge } else { wgpu::AddressMode::Repeat };
			device.create_sampler(&wgpu::SamplerDescriptor {
				address_mode_u: mode(cu),
				address_mode_v: mode(cv),
				mag_filter: wgpu::FilterMode::Linear,
				min_filter: wgpu::FilterMode::Linear,
				mipmap_filter: wgpu::MipmapFilterMode::Linear,
				anisotropy_clamp: 8,
				..Default::default()
			})
		});
		// Nearest, repeating: menu frame sprites tile (0x1a noise, 0x1c scanlines).
		let nearest = device.create_sampler(&wgpu::SamplerDescriptor { address_mode_u: wgpu::AddressMode::Repeat, address_mode_v: wgpu::AddressMode::Repeat, ..Default::default() });

    (sampler,clamp_sampler,wrap_samplers,nearest)
}

pub(super) fn panels(device:&wgpu::Device,tex_layout:&B,nearest:&S,format:F,depth_format:F)->(ItemPanel,ItemPanel,ItemPanel) {
		let new_panel = || {
			let (w, h) = ITEM_PANEL_SIZE;
			let size = wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 };
			let tex = |label, format, sample_count, usage| device.create_texture(&wgpu::TextureDescriptor { label: Some(label), size, mip_level_count: 1, sample_count, dimension: wgpu::TextureDimension::D2, format, usage, view_formats: &[] });
			let resolved = tex("item panel", format, 1, wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING).create_view(&Default::default());
			let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
				label: Some("item panel"),
				layout: &tex_layout,
				entries: &[
					wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&resolved) },
					wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&nearest) },
				],
			});
			ItemPanel {
				msaa: tex("item panel msaa", format, crate::viewer::scene_msaa::msaa(), wgpu::TextureUsages::RENDER_ATTACHMENT).create_view(&Default::default()),
				depth: tex("item panel depth", depth_format, crate::viewer::scene_msaa::msaa(), wgpu::TextureUsages::RENDER_ATTACHMENT).create_view(&Default::default()),
				resolved,
				bind,
			}
		};
		(new_panel(),new_panel(),new_panel())

}
