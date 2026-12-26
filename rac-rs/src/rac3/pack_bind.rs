//! The R&C3 pack's answers to the engine (engine/pack.rs): the PC options (options.rs), R&C3's key table (kbm_table.rs), the PC
//! Options page (modern_menu.rs) and the engine's neutral defaults (no achievements) with the player folder, the mods folder and the
//! GS capture's device hooks.

use rac_engine::pack::{ModsRule, NONE, Pack, SizeReset};

pub static RAC3: Pack = Pack {
    retail_layer: crate::retail_ui::policy,
    retail_entry: crate::retail_ui::entry,
	capture_features: rac_engine::gscap::gpu_window_features,
	capture_window: rac_engine::gscap::gpu_window,
	capture_submit_lock: rac_engine::gscap::gpu_submit_lock,
	// As the launcher's layout: <install>/rac3/player (RAC_PLAYER_DIR overrides it).
	// [b20 F1, tour 19 item 1] The engine's plant planner runs only while `running` and `pc_ext` say yes (viewer/vegfx/plain.rs
	// `plan_veg_plain`); NONE's `no` kept the Vegetation row dead on every level since build 17 (no `veg:` line in any run). As R&C2.
	running: || true,
	pc_ext: || true,
	debug_mode: crate::p4::debug_on, // [b72 K] the engine's split view (F10) answers only in Debug mode

	veg_for_load: || crate::options::graphics().veg,
	player: "rac3/player",
	own_controls: true, // Camera Static, Mouse speed up to 300 %
	diag_facts: crate::frame_metrics::facts,
	diag_detail: true,
	diag_mark_key: winit::keyboard::KeyCode::Insert,
	mods: ModsRule { game: "rac3", beside_player: true },
	// [b16 O] PC options (options.rs): Graphics verdict (b17: lighting / shadows / AO / GI, the atmosphere rows, water, frame smoothing), fps limit, render scale, size reset.
	graphics: crate::options::graphics,
	fps_setting: crate::options::fps_setting,
	render_scale_pct: crate::options::render_scale_pct,
	reset_sizes: Some(SizeReset { names: "Render scale and Aspect ratio", reset: crate::options::reset_sizes }),
	scene_msaa_default: 1,
	// [b16 W] R&C3's key table (kbm_table.rs: the Controls tab's actions) and the PC Options page (modern_menu.rs).
	kbm: &crate::kbm_table::TABLE,
	ui: Some(&crate::modern_menu::PACK),
	// Match the sharp retail overlay for game art in native UI panels.
	ui_sharp: |height| height as f32 >= 448.0 * rac_engine::gscap::HD_MIN_PX_PER_ROW && crate::options::hud_sharp(),
	// [b17] per-level looks: sun / world shadows (S), air / sky / clouds / plants (A), water (W): looks.rs
	looks: &crate::looks::LOOKS,
	// [b19 M] fur on Ratchet (fur.rs, rows per armor fur_armor.rs) and the metal surfaces (metal_mat.rs)
	fur: crate::fur::spec,
	fur_prop: crate::fur::hero_class,
	metal_textures: crate::metal_mat::METAL_TEXTURES,
	metal_subdued_textures: crate::metal_mat::SUBDUED,
	// [b19 X] weapon lights from the game lights, explosion fire as the pack's blasts (fx_lights.rs)
	shot_lights: crate::fx_lights::SHOTS,
	wfx_rows: crate::weapon_fx::rows,
	world_art: crate::supporters::world_art,
	smoke: crate::fx_smoke::ROWS,
	fire_rows: crate::fire_puffs::rows,
	// [b19 S] Snow & sand: the listed sand of levels 1 / 18 (ground.rs)
	ground: crate::ground::ROWS,
	world_z: true, // [b74 GP] the engine's exact depth pre-pass in AUTO (viewer/worldz_auto.rs picks the faster side per scene; measured b73 exe: level pass -0.2..-0.35 ms at 1440p on levels 8 / 16 / 18, +0.2 ms on level 12 where AUTO keeps it off)
	achievements: Some(&crate::ach::PACK), // [b25 A]
	ui_sound: rac_engine::ui::sound::request, // [b33 NM1] the engine's menu ticks (PC Options pages, native title)
	..NONE
};
