//! Gpu::new (instance, adapter, device, surface, every pipeline and buffer), resize, surface configuration and present mode.

use super::*;
mod factories;

impl Gpu {
	pub fn new(window: Arc<Window>) -> Gpu {
		Self::from_adapter(window.clone(), super::renderer::open(&window),None)
	}

	pub fn begin_loading(window: Arc<Window>, dispatch: std::sync::mpsc::Sender<Box<dyn FnOnce()+Send>>) -> impl FnOnce() -> Gpu + Send + 'static {
		let adapter = super::renderer::open(&window);
		super::again::window_thread(&dispatch);
		let route=crate::viewer::fgen::present::SurfaceRoute::new(&window,dispatch);
        move || Self::from_adapter(window, adapter,Some(route))
	}

	pub(super) fn from_adapter(window: Arc<Window>, opened: (wgpu::Instance, wgpu::Surface<'static>, wgpu::Adapter),route:Option<crate::viewer::fgen::present::SurfaceRoute>) -> Gpu {
		// [PC] The graphics API: the Renderer row's `renderer=` in the options file, WGPU_BACKEND overrides (renderer.rs).
		let (instance, surface, adapter) = opened;
		super::tiegpu::note_adapter(&adapter);
		// [PC] perf round 3 (bindless.rs): texture binding arrays for the tie / shrub draws when the adapter has them.
		// (the device ladder below decides `bindless` / `multi`: device_plan.rs)
		// BRIDGE-64a: the shadow volumes count in a stencil aspect of the main depth target (Depth32FloatStencil8 where the
		// adapter has it, else the core Depth24PlusStencil8).
		let stencil32 = adapter.features().contains(wgpu::Features::DEPTH32FLOAT_STENCIL8);
		let stencil_feature = if stencil32 { wgpu::Features::DEPTH32FLOAT_STENCIL8 } else { wgpu::Features::empty() } | crate::texpack::gpu_features(&adapter) | (crate::pack::get().capture_features)(&adapter) | crate::viewer::volfog::gpu_features(&adapter) | super::passtime::features(&adapter) | super::flitquad::features(&adapter) | crate::gsfine::features(&adapter); // [PC] texture packs: BC formats when the adapter has them; GS capture (shares this device on Vulkan): pipeline cache
		// [PC] perf: the tie vertex buffer (64 B x ~3M vertices) is bound as one storage buffer, which needs more than
		// the 128 MiB default binding size where the adapter offers it (else the path stays off).
		// [PC] v0.5.2 (#98): the device ladder (device_plan.rs): bindless / the optional features / the storage binding degrade instead of ending the game.
		let (device, queue, bindless, multi) = super::again::device(&instance, &adapter, stencil_feature);
		crate::texpack::repl::set_bc_native(device.features().contains(wgpu::Features::TEXTURE_COMPRESSION_BC)); // [PC] v0.5.2 review: a lower ladder rung has no BC, so the pack loaders must decode (texpack `gpu_features` only knew the adapter)
		let depth_format = if device.features().contains(wgpu::Features::DEPTH32FLOAT_STENCIL8) { wgpu::TextureFormat::Depth32FloatStencil8 } else { wgpu::TextureFormat::Depth24PlusStencil8 };
		crate::viewer::scene_msaa::device_made(surface.get_capabilities(&adapter).usages, adapter.get_info().backend); // [PC] before the first target / pipeline (the scene sample count's latch)
		crate::viewer::gpu_errors::install(&device); super::registry::begin(&device); super::flitquad::device_created(&device); if !super::registry::enabled() { crate::viewer::pipewarm::init(&device, &adapter.get_info(), None); } // [PC] flitquad first: its probe decides the fire modules, part of pipewarm's key // [PC] level pipelines disk cache, after the uncaptured wgpu errors handler (its pool may build at once). The handler: a log line for players (no crash), the panic in test runs; lost device
		super::glass::configure(&device);
        super::gpuhero::device_created(&adapter, &device);  super::passtime::init(&device, &queue); // [PC] RAC_GPU_PASSES (passtime.rs)
		let size = window.inner_size();
		let mut config = surface.get_default_config(&adapter, size.width.max(1), size.height.max(1)).expect("surface config");
		config.usage |= wgpu::TextureUsages::COPY_SRC; // for --shot
		config.usage |= crate::viewer::scene_msaa::copy_usage() & surface.get_capabilities(&adapter).usages & wgpu::TextureUsages::COPY_DST; // the HUD pass's resolve copy at 1 sample
		// The GS blends and modulates raw 8-bit values: render in gamma space like it does.
		config.format = config.format.remove_srgb_suffix();
		config.present_mode = present_mode(&surface.get_capabilities(&adapter).present_modes, std::env::var("RAC_VSYNC").is_ok_and(|v| v == "1"), std::env::var("RAC_PRESENT").ok().as_deref());
		// [PC] Swapchain frames in flight: wgpu's 2, 3 on DirectX 12 (renderer.rs); RAC_FRAME_LATENCY (1..3) is the A/B knob.
		// The PAL Vulkan mailbox has a dedicated presenter. Give it one more image
        // of headroom during a CPU hitch. Keep FIFO, other adapters and overrides intact.
        let info = adapter.get_info();
        let mailbox = cfg!(feature="scene-winner") && info.vendor == 0x10de
            && info.backend == wgpu::Backend::Vulkan && config.present_mode == wgpu::PresentMode::Mailbox;
        if mailbox && (crate::devtune::f32("window_copy", 0.) > 0.5 ||
            crate::devtune::f32("window_after", 0.) > 0.5) {
            config.usage |= surface.get_capabilities(&adapter).usages & wgpu::TextureUsages::COPY_DST;
        }
        let latency = if !mailbox { config.desired_maximum_frame_latency }
            else if crate::devtune::f32("present_one",0.)>0.5 { 1 } else { 3 };
        config.desired_maximum_frame_latency = super::renderer::frame_latency(info.backend,
            std::env::var("RAC_FRAME_LATENCY").ok().and_then(|v| v.parse::<u32>().ok()),latency);
		crate::viewer::upscale_choice::card_known(&info.name, size.height); // [P85] a new player's automatic quality
		configure_surface(&surface, &device, &config);  let win = super::rscale::start_size(&device, &mut config); // [PC] Render scale (rscale.rs): `config` holds the RENDER size from here on, the swapchain above got the window size
		eprintln!("gpu: {:?} {}, present mode {:?}, frame latency {}", adapter.get_info().backend, adapter.get_info().name, config.present_mode, config.desired_maximum_frame_latency); if crate::diag::on() { crate::diag::note_gpu(&adapter.get_info(), &format!("{:?}", config.present_mode), config.desired_maximum_frame_latency, (size.width, size.height), (config.width, config.height), window.current_monitor()); } // [PC] RAC_DIAG system.txt (args built only while on)
		crate::gsfine::window(&device, &queue);
		// The driver (bug reports: a fault on one driver version only).
		let ai = adapter.get_info();
		eprintln!("gpu: driver {} {}, vendor {:#06x} device {:#06x}, {:?}", ai.driver, ai.driver_info, ai.vendor, ai.device, ai.device_type);
		// The GS capture shares this device when it is Vulkan, else it is on by default on NVIDIA only (gscap draw/gpu_shared.rs).
		if !super::again::under_way() { (crate::pack::get().capture_window)(&device, &queue, &ai, &adapter); }

		// [PC] the plain level module (as before the lane) and the fire module of the fire-shadow sets. DX12 LOD fix (texfilter.rs) once on the source, so both modules get it.
		let level_src = super::texfilter::frag_w_fix(super::metalfx::with_override(super::volfog::soft::level_source(SHADER, super::volfog::soft::early(&device))));
		// Neither the HUD, lines nor legacy oceans use a studio fragment. Keep their
		// driver inputs free of surface-table dispatch and the extra studio varyings.
		let basic = std::env::var_os("RAC_P5_SCENES").map(|_| super::flitquad::Modules::new(&device, "level-basic", level_src.clone()));
		let level_src = super::studio::level_source(&device, level_src);
        // The studio injector and custom WGSL have now produced the actual shader text.
        if super::registry::enabled() { super::pipewarm::init(&device, &ai, Some(&level_src)); }
		let level_mods = super::flitquad::Modules::new(&device, "level", level_src.clone());
		let shader = level_mods.plain.clone(); // review W7 item 8: single-set pipelines (oceans, partfx, props extras) stay on the plain module by design
		// [PC] Bindings 1 and 2: the dynamic-shadow cascades and their compare sampler (sunshadow.rs; read only while shadows run); 3 volfog/soft.rs.
		let (ulayout,tex_layout,layout)=factories::layouts(&device);
		let skin_layout = super::gpuskin::PropsGpu::layout(&device);
		let props_layout = crate::viewer::registry::layout(&device, &wgpu::PipelineLayoutDescriptor {
			label: Some("props skin"),
			bind_group_layouts: &[Some(&ulayout), Some(&tex_layout), Some(&skin_layout)],
			immediate_size: 0,
		});
		// [PC] Fire (review R7-9): `PropsGpu` keeps the maker and builds the mesh-flame pipelines (gpu/moby_fire.rs) only when a level
		// first shows a flame moby with Fire on.
		let maker = super::moby_fire::PropsMaker { layout: props_layout, mods: level_mods.clone(), format: config.format, depth_format };
		super::flitquad::opaque::ahead(&device, &maker); // [P85 FIRST START]
		let bindless = bindless.then(|| super::bindless::Bindless::new(&device, &ulayout, &level_src, (multi, &ai), (config.format, depth_format)).with_worldz(|| super::worldz::Maker { device: device.clone(), layout: layout.clone(), src: level_src.clone(), format: config.format, depth_format })); // [PC] moved to bindless.rs (+ the tie pre-pass, tiez.rs); build 118 C1: + the world pre-pass (worldz.rs)
		super::metalpipe::boot::ahead::start(super::metalpipe::LevelMaker { device: device.clone(), layout: layout.clone(), mods: level_mods.clone(), format: config.format, depth_format }, &level_src, &maker, bindless.as_ref()); // [PC] a first start's large shaders side by side
		let factories::Base { line_pipeline, sky_pipeline, clear_pipeline, sky_add_pipeline, hud_pipeline, p5_pipeline, part_pipelines, strip_pipeline, pool_pipeline, pool_add_pipeline, ocean_pipeline, ocean_g_pipeline, sets }=factories::level(&device,&layout,&level_mods,basic,config.format,depth_format);
		let super::metalpipe::LevelSets { pipeline, pipeline_cull, moby_pipelines, moby_cull, shrub_pipelines, tfrag_pipeline, tfrag_pipeline_lt, tie_pipelines } = sets;
		// [PC] perf round 3 (gpuskin.rs): the props batch's pipelines, posed in `vs_props` from the static model, the (slot, vertex)
		// attribute and the storage records; same fragment states as `pipeline`, `pipeline_cull` and `moby_pipelines`.
		let props_gpu = (|| {
			let make_props = |fs: &str, blend: Option<wgpu::BlendState>, depth_write: bool, compare: wgpu::CompareFunction, cull: Option<wgpu::Face>| {
				maker.make(&device, fs, blend, depth_write, compare, cull)
			};
			// The Metal On / Off sets (metalpipe.rs) of the props' opaque, cull and moby pipelines.
			let z = crate::gs_state::ztest();
			let add = super::moby_add::pipelines(&make_props);
			let sets = (maker.pipes(&device, super::metalpipe::opaque, z), maker.pipes(&device, super::metalpipe::opaque_cull, z), maker.pipes(&device, super::metalpipe::moby, z), maker.pipes(&device, super::metalpipe::moby_cull, z));
			super::gpuskin::PropsGpu::new(&device, skin_layout, sets, add, maker)
		})();
		super::registry::step("world");
		let sun = super::pipe_guard::build(&device, super::pipe_guard::Effect::SunShadow, || super::sunshadow::SunShadow::new(&device, Some(&props_gpu.layout), bindless.as_ref().filter(|b| b.indirect.is_some()).map(|b| &b.layout)));
		let ubuf = buffer(&device, "uniforms", bytemuck::bytes_of(&Uniforms::zeroed()), wgpu::BufferUsages::UNIFORM);
		let metalenv = super::metalenv::MetalEnv::new(&device, &queue, config.format, depth_format);
		let card_pipes = super::p5::CardPipes::new(&device, &layout, config.format, depth_format);
		let receivers = super::receivers::Screen::new(&device, &shader, &ulayout, &layout, &props_gpu.maker.layout);
		let ubind =device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("uniforms"), layout: &ulayout, entries: &sun.entries(&ubuf, &metalenv) });
		let (mirror, bed) = super::mirror::Mirror::all(&device, &ulayout, &sun, &metalenv);
		let pbuf = [0, 1, 2, 3, 4, 5, 6, 7].map(|_| buffer(&device, "preview uniforms", bytemuck::bytes_of(&Uniforms::zeroed()), wgpu::BufferUsages::UNIFORM));
		let pbind = [0, 1, 2, 3, 4, 5, 6, 7].map(|i| {
			device.create_bind_group(&wgpu::BindGroupDescriptor {
				label: Some("preview uniforms"),
				layout: &ulayout,
				entries: &sun.entries(&pbuf[i], &metalenv),
			})
		});
		let (sampler,clamp_sampler,wrap_samplers,nearest)=factories::samplers(&device);
		let depth = depth_view(&device, config.width, config.height, depth_format);
		let shadow = super::pipe_guard::build(&device, super::pipe_guard::Effect::ShadowVol, || super::shadowvol::ShadowPipes::new(&device, &ulayout, config.format, depth_format));
		let msaa = msaa_view(&device, config.format, config.width, config.height);
		let movie = crate::fmv::present::Presenter::new(&device, config.format);
		let (item_panel,popup_panel,portrait_panel)=factories::panels(&device,&tex_layout,&nearest,config.format,depth_format);
		let mut post = super::pipe_guard::build(&device, super::pipe_guard::Effect::Post, || super::post::Post::new(&device, config.format)); let volfog = super::volfog::VolFog::new(config.format, &ulayout); let volsmoke = super::volsmoke::VolSmoke::new(config.format); let volclouds = super::volclouds::VolClouds::new(config.format, depth_format);
		let waterfx = super::pipe_guard::build(&device, super::pipe_guard::Effect::Water, || super::waterfx::WaterFx::new(&device, &queue, config.format, depth_format, &tex_layout));
		post.bind_shores(&device, &waterfx);
		let under = super::underwater::Under::new(&device, config.format);
		let partfx = super::partfx::PartFx::new(&device, &shader, &ulayout, &tex_layout, config.format, depth_format);
		let veg = super::pipe_guard::build(&device, super::pipe_guard::Effect::Veg, || super::vegfx::VegFx::new(&device, &ulayout, &tex_layout, config.format, depth_format));
		super::registry::step("shadows and post");
		super::upscale::dlss_preset::card(&ai.name); // the automatic DLSS model follows the card
		let presenter = super::presenter::Presenter::new(queue.clone(), ai.vendor);
		let queue = presenter.gated();
		let screen = crate::viewer::fgen::present::Screen::open(route,instance, window.clone(), surface, &adapter, &device, &queue.raw(), &super::rscale::window_config(&config, (win.0, win.1))); /* [PC] fgen/present.rs: wgpu's surface, or our own swapchain (RAC_FG=null, FSR frame generation) */ let mut gpu = Gpu { portrait_world: Default::default(), window, screen, device, queue, presenter, config, pipeline, pipeline_cull, moby_pipelines, moby_cull, shrub_pipelines, clamp_sampler, wrap_samplers, tfrag_pipeline, tfrag_pipeline_lt, tie_pipelines, sky_pipeline, sky_add_pipeline, hud_pipeline, clear_pipeline, pbuf, pbind, preview: None, preview_gold: false, preview_pair: None, preview_worn: None, preview2: None, shop_models: Vec::new(), shop_panel_models: Vec::new(), item_panel, popup_panel, portrait_panel, portrait_shown: false, popup_bolt: None, icon_bolt: None, icon_bolt_sphere: None, popup_bolt_sphere: None, panel_posed: None, metal: MetalDraw::default(), metalenv, props_gpu, bindless, hud_split: None, mods_hidden: false, hud_textures: Vec::new(), hud_era: 0, nearest, hud: Vec::new(), retail_ov: None, retail_ov_opaque: false, retail_hd: None, menu_art: None, menu_art_anim: Default::default(), ov_depth: None, ubuf, ubind, tex_layout, sampler, depth, msaa, scene: None, lighting: None, reserved_lights: None, fog_live: None, fog_film: false, film_body: None, shrub_cap: shrubs::SHRUB_CAP, part_far: crate::prims::PART_FAR, under_flag: false, under_surf: None, under, points: [[0.0; 4]; 16], table: [None; 8], moby_dyn: Vec::new(), hero_placed: (gameplay::SPAWN_AMBIENT, 0), hero_env: gameplay::placed_env(gameplay::SPAWN_AMBIENT, 0), scene_actor_light: None, marker_v: None, prop_v: None, class_uv: HashMap::new(), marker_ghosts: [None; 5], marker_loose: [None; 3], hero_gens: (0, 0), marker_bomb: None, marker_light: None, part_pipelines, strip_pipeline, pool_pipeline, pool_add_pipeline, part_tex: None, part_verts: BTreeMap::new(), layer_fx: Default::default(), line_pipeline, card_pipes, receivers, p5_pipeline, line_verts: Vec::new(), part_defs: Vec::new(), fx_meshes: HashMap::new(), fx_tex: HashMap::new(), orig_gpu: Default::default(), fx_quads: Vec::new(), water_quads: Vec::new(), strip_draws: Vec::new(), pool_draws: Vec::new(), ocean_pipeline, ocean_tex: None, ocean_draws: Vec::new(), ocean_rgba: Vec::new(), ocean_frame: None, ocean_level_fog: false, ocean_fog: None, ocean_g_pipeline, ocean_ram: Vec::new(), warp_fx: None, movie, hero_tint_out: None, depth_format, shadow, volume_buf: None, volume_counts: (0, 0), marker_tilt: [0.0; 2], marker_fur_off: false, post, volfog, volsmoke, volclouds, waterfx, fur: Default::default(), ach_icons: Default::default(), mirror, bed, partfx, firefx: Default::default(), wfx: Default::default(), retail_glow: Default::default(), groundfx: Default::default(), lavafx: Default::default(), feetmist: Default::default(), waterspray: Default::default(), rainfx: Default::default(), tie_near: 0.0, veg, level: usize::MAX, studio_anchor: [0.;4], studio_ready: None, modern_ok: false, sun, ship_fight: false, hud_place: None, retail_ov_guard: Default::default(), reshade: Default::default(), rscale: Default::default(), upscale: Default::default(), ui_gpu: Default::default() }; gpu.upscale_probe(); /* [PC] upscale.rs: which upscalers run here, before any menu opens */ gpu.rscale_plan(win); gpu.ui_gpu.warm(&gpu.device, gpu.config.format); gpu.warm_menu_art_anim(); /* [PC] menu_art_anim.rs: the animated painting's pipeline, guarded; refused = plain painting */ /* [PC] modern menu pipelines (ui/gpu.rs): built and validated now, so a driver refusal is known before any menu opens */
		let font = gpu.upload(Some(&overlay::font_texture()), &gpu.nearest);
		gpu.hud_textures.push(font);
		// prog2 maps each sprite's full texture (our notes "Draw size"); this soft disc is only
		// the fallback for an effect type with no texture mapped [P].
		let disc = (0..64 * 64)
			.map(|i| {
				let (x, y) = ((i % 64) as f32 / 31.5 - 1.0, (i / 64) as f32 / 31.5 - 1.0);
				let a = (1.0 - (x * x + y * y)).max(0.0);
				[255, 255, 255, (a * a * 255.0) as u8]
			})
			.collect();
		gpu.part_tex = Some(gpu.upload_texture(Some(&Texture { w: 64, h: 64, rgba: disc })));
		super::registry::finish(&mut gpu,&level_src);
		crate::loadlog::say(|| "host: gpu ready (pipelines built)".into());
		gpu
	}

	pub fn resize(&mut self, w: u32, h: u32) {
		if w == 0 || h == 0 {
			return;
		}
		// [PC] Render scale (rscale.rs): (w, h) is the WINDOW size; `config` takes the render size, the swapchain the window size.
		self.presenter.flush();
		let (rw, rh) = self.rscale_plan((w, h));
		self.config.width = rw;
		self.config.height = rh;
		if crate::devtune::f32("vram_fit", 0.) > 0.5 { crate::vram::window((rw, rh), (w, h)); }
		crate::diag::note_sizes((w, h), (rw, rh)); // [PC] RAC_DIAG
		self.reconfigure_surface();
		self.depth = depth_view(&self.device, rw, rh, self.depth_format);
		self.msaa = msaa_view(&self.device, self.config.format, rw, rh);
		self.post.reset();
	}
}

/// [PC] the swapchain present mode: uncapped by default, Mailbox if the surface has it,
/// else Immediate, else Fifo; `vsync` (RAC_VSYNC=1) forces Fifo. `named` (RAC_PRESENT=immediate / mailbox / fifo) picks one
/// when the surface has it (Immediate tears but costs the least CPU per present). Only the render rate changes: the game
/// still steps its fixed 50 Hz ticks from the frame-time accumulator (handler.rs RedrawRequested).
/// [PC] (Re)creates the swapchain. An uncapped mode is configured over a Fifo swapchain: on Vulkan / NVIDIA (RTX 5070 Ti)
/// an Immediate swapchain created that way costs ~0.35 ms less CPU in submit + present per frame and has fewer present
/// stalls (bench medians: present 1.75 -> 1.42 ms, p99 18.8 -> 15.0 ms) than one created directly; harmless elsewhere.
pub(crate) fn configure_surface(surface: &wgpu::Surface, device: &wgpu::Device, config: &wgpu::SurfaceConfiguration) {
	crate::diag::cause(crate::diag::SWAPCHAIN); // [PC] RAC_DIAG spikes.txt
	let _no_capture_submit = (crate::pack::get().capture_submit_lock)(); // wgpu fails the configure's wait for idle when another thread submits meanwhile
	if config.present_mode != wgpu::PresentMode::Fifo {
		surface.configure(device, &wgpu::SurfaceConfiguration { present_mode: wgpu::PresentMode::Fifo, ..config.clone() });
	}
	surface.configure(device, config);
}

pub(super) fn present_mode(supported: &[wgpu::PresentMode], vsync: bool, named: Option<&str>) -> wgpu::PresentMode {
	use wgpu::PresentMode::{Fifo, Immediate, Mailbox};
	if vsync {
		return Fifo;
	}
	let named = match named {
		Some("immediate") => Some(Immediate),
		Some("mailbox") => Some(Mailbox),
		Some("fifo") => Some(Fifo),
		_ => None,
	};
	named.into_iter().chain([Mailbox, Immediate]).find(|m| supported.contains(m)).unwrap_or(Fifo)
}
