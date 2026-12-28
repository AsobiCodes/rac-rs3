//! The Ratchet & Clank 3 pack, first playable (PAL SCES-52456): the retail game on the oracle (interpreter; the recompiled code
//! joins later, see README.md) with the emulated PS2 picture in an engine window, sound, keyboard + controller and the memory
//! card file. No native renderer, no PC extras. Sources: args.rs (command line), pack_bind.rs (engine pack), game.rs (game
//! thread), host.rs (window), input.rs (pad), shots.rs (PNG of the picture).
// A world on its way holds textures of the card: the compiler looks through all of wgpu for its thread rules.
#![recursion_limit = "256"]

mod addrs;
mod addrs_moby;
mod args;
mod chunks;
mod tex_census;
mod dynlights; // [b14 L2] the game's dynamic light slots for the terrain relight
mod feed;
mod game;
mod serve; // the test server (RAC_SERVE)
mod pc_save;
mod frame_metrics;
mod glow;
mod host;
mod host_movie;
mod input;
mod movie;
mod code_sites;
mod native;
mod options; // [b16 O] pc_options.txt (its tests module is options_tests.rs)
mod opt_rows; // [b16 O] Options row tables + values
mod opt_rows_display;
mod opt_rows_upscale;
mod hud_layout; // [b16 O3c] HUD position / scale on the sharp HUD
mod uw_sides; // [b22 UW] ultrawide: overlay edge margins
mod uw_cull; // [b22 UW2] ultrawide: side-cull restore
mod pc_display; // [b16 O3c] display mode, resolution, picture shape
mod pc_frame; // [b16 O3c] the PC side of one redraw
mod pack_bind;
mod ram_anim;
mod scene;
mod scene_draw;
mod vendor_past; // [0.6.2 J] no memory card row in the shop; the discount comes from the saves of R&C1 / R&C2
mod vendor_exit; // [P91] Back always leaves the shop
mod vendor_net; // [P83] a shop that takes no key gets its input back
mod level_gate; // [P84 GATE] maps whose files are still coming
mod game_code; // [P83 INSTALL] linked, or the library made from the disc
mod prepare; // [P83 INSTALL] --prepare: the shaders alone
mod held_field; // [063] the PS2 picture while the game is held
mod first_card; // the first preset by the card's memory
mod install_start; // [P83 INSTALL] folders and switches of an installed game
mod plain_page; // [P83 OWN-PAGE]
mod prop_stretch;
mod door_pane; // one even pane at the open tram door
mod glass_gloss; // no second PS2 gloss layer on live glass
mod visor; // the glass of the pilot's helmet
mod p6b_moby; // [P6b] packs for RAM moby textures
mod shadows;
mod shared;
mod shots;
mod states;
mod update_check; // [b76 SY] the update check (off until a release exists)
mod update_notice_linux;
mod hang_phase; // [b76 SY] game thread step marker + stall monitor
mod quick_keep;
mod card_slots;
mod save_guard; // [PC] one game per player folder, the card file is never lost
mod rain; // the game's rain, for the engine's own
mod quit; // [b16 Q2] Quit to Desktop after the card save
mod skip; // [b16 Q2] intro skip, Start-skips-cutscenes, the player's mode clear
mod tex_guard;
mod tex_wait; // [b21 T] a class missing textures after the wait stays with the overlay
mod fx_carriers;
mod fx_motion;
mod orb_layers; // [b22 X2] R3-17: the GS world layers (nanotech orb crystal, glows) drawn natively
mod file_tex; // [b22 X, R3-18] level moby classes drawn with the level file's textures (R&C2 build 54)
mod mouse_look;
mod kbm_table; // [b16 K]
mod kbm_feed; // [b20 K] RAC3_KEYS: scripted keyboard for test runs
mod branch_keys;
mod menu_keys; // [b20 K] the Menu layer in frozen retail screens
mod cue_keys;
mod kbm_prompts; // [b22 K] key names in the game's prompts (the text lookup hand)
mod kbm_hover; // [b22 K2] mouse hover / click on the game's own pause rows
mod kbm_canary; // [b22 K2] dev canary of the prompt pool
mod weapon_keys; // [b20 K] keys 1..8, wheel, last weapon
mod pad_binds;
mod pc_controls;
mod pc_mouse;
mod pc_prompts;
mod modern_open; // [b16 M2] the door to the PC Options page on the retail pause Options page
mod modern_label; // [b16 M2] the "[Square] PC OPTIONS" entry
mod modern_menu; // [b16 M2] the PC Options page rows (Pack::ui)
mod orbit;
mod orbit_notices;
mod first_picture;
mod load_pace;
mod memory_note;
mod mods_note; // a damaged file of the mods: one line on the screen
mod rescue; // the graphics card is gone: save, tell, start again
mod save_note; // [PC] what the player is told about his saves, in the picture
mod orbit_passage;
mod orbit_c11;
mod orbit_c13;
mod c09_menu;
mod modern2_style; // [b20 U] Menu style (Modern 2.0 / Original / Classic), the engine skin
mod modern2_pause; // [b20 U] the Modern 2.0 pause root page (builder)
mod modern2_optlist; // [b23 P1] the Modern 2.0 Options list (game side)
mod modern2_optlist_page; // [b23 P1] its page builder
mod modern2_audio; // [b23 P1] the Modern 2.0 Audio / Visual page (game side)
mod modern2_audio_page; // [b23 P1] its page builder
mod modern2_save; // [b25 P1b] the Modern 2.0 Save / Load pages (game side)
mod modern2_save_page; // [b25 P1b] their page builder
mod modern2_ctl; // [b26 P2f] the Modern 2.0 Controls / Camera page (game side)
mod modern2_ctl_page; // [b26 P2f] its page builder
mod modern2_title; // [b27 P2g] the Modern 2.0 title screen (game side)
mod modern2_title_page; // [b27 P2g] its page builder
mod nm1_native; // [b33 NM1] hands: the native front end's actions are the game's own menu functions
mod nm2_opts; // [b34 NM2] hand: the native pause Options list (rows / Quit / back are the game's own code)
mod nm2_pause; // [b34 NM2] hand: the native pause root (picks / back are the game's own root code)
mod nm3_hand; // [b35 NM3] shared helpers of the native pause sub-page hands
mod nm3_save; // [b35 NM3] hand: the native pause Save / Load pages
mod nm3_ms; // [b35 NM3] hand: the native pause Missions page (Back / Close)
mod nm3_av; // [b35 NM3] hands: the native pause Audio / Visual and Controls pages
mod nm4_grid; // [b36 NM4] hands: the native pause Weapons / Gadgets / Items grids, Quick Select Back / Close
mod nm4_list; // [b36 NM4] hands: the native pause Help / Special lists
mod nm5_qs; // [b37 NM5] hand: the native pause Quick Select page (moves, ring slot, assignment, mouse)
mod nm5_sp; // [b37 NM5] hands: the native read-only pause sub pages (Moves, Skill Points, Cinematics, Movies, Cheats, Help Log)
mod nm1_hush; // [b33 NM1] native front end: retail hushed, our own menu ticks
mod nm1_slots; // [b33 NM1] native front end: actions + Load / New Game slot pages (game side)
mod nm1_slots_page; // [b33 NM1] its page builder
mod modern2_sp; // [b28 P2i] the Modern 2.0 Moves / Skill Points pages (game side)
mod qm_ask; // [b31 QM] Quit to Desktop asks Yes / No first (default No)
mod p2k_box; // [b30 P2k] in-world message boxes (Save failed, Continue) in the modern box look + held-button guard
mod modern2_sp_page; // [b28 P2i] their page builder
mod modern2_ms; // [b26 P2f] the Modern 2.0 Missions page (game side)
mod modern2_ms_page; // [b26 P2f] its page builder
mod modern2_ms_pic; // [b26 P2f] its picture box (cropped from the retail page)
mod modern2_help; // [b23 P2] the Modern 2.0 Help and Special pages (game side)
mod modern2_help_page; // [b23 P2] their page builder
mod icons; // [b25 I] real icons cropped from the retail pages for the modern grid / vendor pages
mod modern2_grid; // [b23 P2c] the Modern 2.0 Weapons grid (game side)
mod modern2_grid_page; // [b23 P2c] its page builder
mod battle_menu; // Battle Missions operation picker
mod comic_pause;
mod story_menu;
mod menu_sites;
mod nm1_options;
mod vendor_native;
mod modern2_vendor; // [b25 P3] the Modern 2.0 weapon vendor (game side)
mod l10n; // [b31 L10N] the game language byte for the Modern pages
mod modern2_vendor_page; // [b25 P3] its page builder
mod modern2_items; // [b24 P2e] Items page reading
mod sk_desc; // [b32 SK] Skins description by structure
mod sk_wp; // [b32 SK] Weapons Power / Next from the record + XP
mod scan_gate; // [b26 R] rate limit for full-RAM scans
mod p1_probe; // [b23 P1] find-out probe (env only)
mod pause_root; // [b20 U] the retail pause root: finder, facts, cursor drive
#[path = "host/screens.rs"]
mod host_screens; // [b16 M2] the page's window side (host.rs calls it)
#[path = "host/screens_sub.rs"]
mod host_screens_sub; // [b23 P1] the Options list's window side
#[path = "host/screens_sub2.rs"]
mod host_screens_sub2; // [b23 P2c] the Weapons grid window side
#[path = "host/screens_sub3.rs"]
mod host_screens_sub3; // [b25 P3] the weapon vendor window side
#[path = "host/screens_sub4.rs"]
mod host_screens_sub4; // [b26 P2f] the Missions / Controls window side
#[path = "host/screens_sub5.rs"]
mod host_screens_sub5; // [b27 P2g] the title screen window side
#[path = "host/screens_sub6.rs"]
mod host_screens_sub6; // [b28 P2i] the Moves / Skill Points window side
mod situation; // [b159 CONTROLS2] on foot / vehicle / turret / Clank
mod interact; // [b159 CONTROLS2] what the game offers now
mod prompt_kind; // [b159 CONTROLS2] what a glyph in a text means
mod mouse_turn;
mod mouse_fp; // [b16 K2] first-person look by mouse
mod mouse_qs; // [b16 K2] Quick Select by mouse direction
mod mouse_turret; // [fix-RF] the gun of a turret by mouse
mod wheel_use; // [062] a press that uses something shows no weapon wheel
mod quick_pick; // [062] the weapon wheel keeps a fast pick
mod pick_item; // [062] every weapon pick until Ratchet holds it
mod aim_rows;
mod c4_rows; // [b29 C4] Camera extras rows: wheel zoom, strafe aim, first-person toggle
mod tie_drop; // [b75 TD] the PS2 tie triangle drop (engine viewer/tie_drop.rs), opt-in RAC3_TIEDROP / tiedrop=on
mod c4_zoom;
mod c4_fp;
mod late_look; // [b20 C] the drawn camera turns by the mouse turn the game has not shown yet
mod opt_rows_camera; // [b20 C] Camera tab rows (mouse + Mouse camera response)
mod opt_rows_cam_mode; // [b21 S] Camera tab row Camera: Smooth / Classic
mod smooth_cam; // [b21 S] the Smooth camera: the PC holds the follow camera's heading and elevation
// Shared camera solver with game-specific hooks.
#[allow(dead_code)] mod modcam_pose;
#[allow(dead_code)] mod modcam_frame;
#[allow(dead_code)] mod modcam_look;
#[allow(dead_code)] mod modcam_shoulder;
#[allow(dead_code)] mod modcam_shoulder_side;
#[allow(dead_code)] mod modcam_late;
mod arsenal;
mod weapon_options;
mod weapon_fx;
mod aim3;
mod lock3;
mod aim_hud;
// [UI-H]
pub mod native_hud;
mod retail_ui;
// [/UI-H]
mod camera_mode;
mod tie_stand; // the game's own standing surface of scenery it moves
mod cam_mobys; // ships, lifts and gates as walls of the Modern camera
mod cam3_hand; // [b34 CAM3] Smooth inside retail's follow camera update (relocatable hand)
mod cam4_classic; // [b35 CAM4] Classic mouse turn inside the follow update
mod sky_turn; // sky shells the game turns
mod tie_hide;
mod tie_move;
mod tie_tint; // lamps the game lets pulse
mod sea_air; // its bubbles outside the windows
mod tie_modes;
mod faded_feet;
mod tiecol; mod tie_light;
mod v3_tiedbg;
mod v4_dbg;
mod travel;
mod unwind;
mod metal;
mod metal_mat; // [b19 M] metal surfaces per level (Pack::metal_textures)
mod fur; // [b19 M] fur on Ratchet (Pack::fur / fur_prop)
mod studio;
mod scenery;
mod fur_armor; // [b19 M] fur rows per armor body texture
mod opt_rows_fx; // [b19 M] Fur / Fur style / Metal / Metal reflections rows
mod opt_rows_fire; // [b19 X] Fire row
mod opt_rows_stick; // [b23 P5] Stick dead zone row (R&C2 pc_stickdz)
mod fx_pool;
mod blast_layers; mod barriers; mod fx_smoke; mod fire_puffs; mod swing_trail;
mod fx_lights; // [b19 X] weapon lights + explosion fire from the game lights
mod ground; // [b19 S] Snow & sand: listed sand + sources (hero, walkers)
mod crater_coll; // [b19 S] sand-crater collision (game RAM, Craters row)
mod opt_rows_ground; // [b19 S] Snow & sand / Surface detail / Craters rows
mod opt_rows_ps2; // PS2 picture (F1): Original / 2x / 4x
mod opt_rows_dead; // [b20 F1] rows greyed where the level has no grass / sand / metal
mod moby_dbg;
mod field_lag;
mod moby_fade;
mod moby_parts;
mod moby_census; // [b20 P] RAC3_MOBYCENSUS: overlay-drawn moby classes per field
mod lake;
mod own_places;
mod fur_zones;
mod liquid_glass; // [062] weapon windows with a liquid behind glass
mod moby_liquids; // [b73 Z3] R3-LIQUID-SHADER: liquids drawn as mobies (class, kind) per level
mod water;
mod weapon_shape; // [PC] a weapon's first shape until V5
mod weapon_stamp; // [b13 W2] content stamp of a RAM class (the held weapon buffer)
mod wx_hold; // [b36 WX] held weapon unseen (not GS overlay) until its native model is built
mod wx2_menu; // [b37 WX2] menu weapon model drawn natively (no GS MENU_PROG 11)
mod wx2_vu; // [b37 WX2] its matrix / light from the moby program's input
mod water_gain;
mod ice_floor;
mod detached_light;
mod live_fog;
mod world;
#[cfg(test)]
mod surface62;
#[cfg(test)]
mod sun_fit; // [b17 S] the painted-sun fit per level (ignored disc test + rule tests)
mod planet_sun; // [b17 S] the sun per level, world shadows (Looks sun fns)
mod planets; // [b24 P4] level -> planet name table
mod p4; // [b24 P4] fast travel + debug mode entry
mod section_skip;
mod cheats; // Cheats tab: the three skips
mod opt_rows_start; // the rows that are read at the start (p30*, keyprompts, scene_msaa, dlss_preset)
mod debug_keys; // [b29 D] debug keys: god, ammo, bolts, hide HUD
mod ps2_view; // F1: the whole PS2 picture (RAC3_EMU_FIELDS)
mod split_view; // [b72 K] F10 split view (engine splitview.rs)
mod build_info; // [b28 P7] build number (window title, first log line)
mod button_swap; // [b28 P7] Cross / Circle swap
mod pad_dz; // [b29 U] left / right stick dead zone rows
mod real_clock; // [PC] the real date on the saves of a player
mod ru_rumble; // [b22 RU] controller rumble
mod ls_timer; // [b30 LS] speedrun timer + splits
mod omni_bind;
mod mod_page;
mod omni_pc;
mod hero_tree;
mod omni_art;
mod omni_mastery;
mod omni_options;
mod omni_card;
mod omni_cast;
mod supporters; // [b32 OM] R&C3 binding of the script-mod loader
mod omni_dyn; // [b32 OM] hero record / moby table window
mod mods_omni; // [b32 OM] loader init / pad / tick
mod god_mode; // Infinite health
mod ammo_max; // [b30 LS] Ammo Max
mod opt_rows_ls; // [b30 LS] their rows
mod strafe_lock; // [b33 OM2] Lock Strafe (row in opt_rows_ls)
mod opt_rows_p4; // [b24 P4] Fast travel + Debug mode rows
mod opt_rows_ach; // [b25 A] Achievements row
mod movie_skin;
mod ship_monitor;
mod director;
mod upgrade; // [b71 A] weapon upgrade reveal (engine viewer::reveal)
mod achievement_icons;
pub mod ach; // [b25 A] achievements list + detector
mod opt_rows_light; // [b17 S] Lighting / AO / Dynamic shadows / World shadows / GI rows
mod opt_rows_atmo;
mod planet_fog;
mod planet_ice;
mod planet_sky;
mod veg;
mod solid_new;
mod solid_whose;
mod plant_scan;
mod shape_scan;
mod water_fx; // the game's own water pictures
mod water_touch; // the hero and the movers for the wakes and rings
mod water_looks; // [b17 W] water looks per level (Looks fns, Graphics water part)
#[allow(dead_code)]
mod under; // [b17 W] underwater look: no R&C3 flag found (module doc)
mod opt_rows_water; // [b17 W] Water / Waves rows
mod texpack; // [b17 X] PCSX2 texture packs
mod opt_rows_mods; // [b17 X] Mods tab rows (texture packs)
mod looks; // [b17 coord] the Looks table (S / A / W per-level fns)
mod smooth; // [b16 O3b] frame smoothing (camera, mobies, overlay warp)

use std::process::ExitCode;
use std::sync::Arc;

static REGISTER: std::sync::OnceLock<fn()> = std::sync::OnceLock::new();

/// The exe passes `ee_game_rc3::register` (the recompiled retail code, oracle/rc3gen) here before it calls `main`.
pub fn set_register(f: fn()) {
	let _ = REGISTER.set(f);
}

/// Registers the recompiled R&C3 code (none in unit tests or a build without the feature `rec`: the interpreter runs alone).
/// The game's code is linked into this exe (or this is no public exe: then the interpreter may run alone).
pub(crate) fn linked() -> bool {
	REGISTER.get().is_some() || !cfg!(feature = "split")
}

pub(crate) fn register() {
	if let Some(f) = REGISTER.get() {
		f();
	}
}

pub fn main() -> ExitCode {
	rac_engine::exit_lock::prepare(); // before any other thread
	rac_engine::heap_who::start();
	liquid_glass::install(); // before the first shader
	eprintln!("{}", build_info::log_line()); // [b28 P7] the first line of the run log
	rac_engine::pack::set(&pack_bind::RAC3);
	rac_engine::rtss_layer::apply();
	// [0.6.1] Packs or checks the files of the installed game: no game, no window (slim/run.rs).
	if let Some(c) = rac_engine::slim::run::main(&std::env::args().skip(1).collect::<Vec<_>>()) {
		return ExitCode::from(c);
	}
	// [P83 INSTALL] Shaders only: no game, no visible window, no boxes.
	if std::env::args().skip(1).eq(["--prepare"]) {
		rac_engine::install_data::PLAIN.store(true, std::sync::atomic::Ordering::Relaxed);
		if install_start::apply(0).is_err() {
			return ExitCode::from(2);
		}
		// SAFETY: startup settings are complete, no worker has started.
		unsafe { rac_engine::install_data::medium::apply() };
		rac_engine::driver_store::apply(); // [P85] the same store as the game's
		return prepare::run();
	}
	if update_check::at_start() {
		return ExitCode::SUCCESS; // [b76 SY] the update window took over
	}
	let argv: Vec<String> = std::env::args().skip(1).collect();
	if let [a, root, out @ ..] = &argv[..] && a == "--page-packs" && out.len() < 2 {
		return ExitCode::from(rac_engine::viewer::studio::page_packs(root.as_ref(), out.first().map(std::path::Path::new)));
	}
	if let [a, iso, maps, out] = &argv[..] && a == "--solid-scan" {
		solid_new::scan(iso, maps, out);
		return ExitCode::SUCCESS;
	}
	if let [a, maps, out] = &argv[..] && a == "--skin-scan" {
		for id in maps.split(',').filter_map(|m| m.trim().parse::<usize>().ok()) {
			let lines = rac_engine::viewer::studio::sharpness(id, 0);
			eprintln!("skin scan: map {id}: {:?} bodies", lines.as_ref().map(Vec::len));
			let _ = std::fs::write(format!("{out}/m{id}.skins"), lines.unwrap_or_default().join("\n"));
		}
		return ExitCode::SUCCESS;
	}
	if let [a, maps, out] = &argv[..] && a == "--form-scan" {
		for (id, chunk) in maps.split(',').filter_map(|m| m.trim().parse::<usize>().ok()).flat_map(|id| (0..4).map(move |c| (id, c))) {
			let Some(lines) = rac_engine::viewer::studio::forms(id, chunk) else { continue };
			let _ = std::fs::write(format!("{out}/m{id}_{chunk}.forms"), lines.join("\n") + "\n");
		}
		return ExitCode::SUCCESS;
	}
	if let [a, iso, maps, out] = &argv[..] && matches!(a.as_str(), "--shape-scan" | "--plain-scan") {
		shape_scan::scan(iso, maps, out, a == "--plain-scan");
		return ExitCode::SUCCESS;
	}
	if let [a, iso, maps, out] = &argv[..] && a == "--plant-scan" {
		plant_scan::scan(iso, maps, out);
		return ExitCode::SUCCESS;
	}
	if install_start::apply(argv.len()).is_err() {
		return ExitCode::from(2);
	}
	// SAFETY: as for install_start above, before starting the game workers.
	unsafe { rac_engine::install_data::medium::apply() };
	rac_engine::driver_store::apply(); // [P85] the driver's shaders in the game's own folder, before the first Vulkan call
	// [P85] Tests of the installed start: any real argument would skip the setup's own start above, so RAC3_TEST_ARGS brings them after it
	// (`--fields;300;--shots;D:\\x;--every;100`, parted by `;`).
	let argv = match std::env::var("RAC3_TEST_ARGS") {
		Ok(t) if argv.is_empty() => t.split(';').filter(|w| !w.is_empty()).map(str::to_string).collect(),
		_ => argv,
	};
	let a = match args::parse(&argv, std::env::var("RAC3_ISO").ok()) {
		Ok(a) => a,
		Err(e) => {
			eprintln!("rac3-play: {e}");
			return ExitCode::from(2);
		}
	};
	// [P88] Every way out ends the process here, without taking the renderer and the libraries apart.
	match run(a) {
		Ok(()) => rac_engine::closing::end(0),
		Err(e) => {
			eprintln!("rac3-play: {e}");
			rac_engine::closing::end(1)
		}
	}
}

fn run(a: args::Args) -> Result<(), String> {
	rac_engine::level_gate::start(); // [P84 GATE] before any list of files is read
	// [R3Q] The child of an F9 quick load waits for the old process (window, sound, card file) first.
	let child = states::wait_for_parent();
	let player = rac_engine::pcopts::player_dir();
	std::fs::create_dir_all(&player).map_err(|e| format!("{}: {e}", player.display()))?;
	save_guard::lock(&player, child)?; // before the log: the other game writes into it
	rac_engine::runlog::start(&player);
	save_guard::start(&args::card_path(&player), child)?;
	install_start::report();
	rac_engine::driver_store::note();
	rac_engine::viewer::bgpool::frame_pool_init();
	// [b16 K] The Controls tab's bindings, the mouse rows and the glyph style from pc_options.txt (the window saves their changes).
	pc_controls::load(&options::extra);
	let shots = a.shots.clone().map(|d| shots::Shots::new(d, a.every)).transpose()?;
	// [R3Q] RAC3_STATE / F9 child: the quick save unpacked into a state dir (the GS pipe takes its GS memory and VU1 from it).
	let state = states::start_dir(&a.iso);
	rac_formats::ties::set_tie_draw_cap(f32::INFINITY); // [b14] R&C3 draws ties past R&C1's 720 m cap (level 16's far skyscraper)
	rac_engine::gsfull::gs_front::set_on(true); // effects in front of a moby are a layer of their own (explosion debris)
	rac_engine::gsfull::gs_mask::set_on(true); // a screen wipe of mask passes covers the whole picture (level 35)
	rac_engine::gsfull::gs_mask::set_world_fog(true); // [b72 D] skipped world programs leave FOG 255 (Blackwater blast smoke, R3-BLACKWATER)
	rac_engine::gsfull::gs_bloom::set_on(true); // [b14 S3] the retail bloom chain is not rasterized: the native glow replaces it
	rac_engine::gsfull::gs_bloom::set_ovl_glow(true); // [b75 GL] the overlay's own glow sources go to the native glow (RAC_OVLGLOW=0 = the PS2 chain in a hot field)
	rac_engine::gsfull::gs_fill::set_on(true); // a white flash over the whole screen is one colour, no overlay pixels
	rac_engine::gsfull::gs_dim::set_on(true); // a fade the game draws straight into the shown buffer (the fade after a death)
	rac_engine::gsfull::gs_cover::set_on(true); // the dust clouds / water dim the effects behind them (level 29's beam)
	rac_engine::gsfull::vu1::efu::set_on(true); // [b33 WATER2] R3-19: the lake / sea program's ESUM / ESADD / MFP (Florana's lake)
	wx2_menu::init(); // [b37 WX2] the menu weapon model: the engine keeps the moby program's input and skips the run; drawn natively (RAC3_WX2=0: overlay)
	rac_engine::gsfull::vif_rc2::set_extra_fx(&[water::LAKE_PROG]); // [b33 WATER2] the lake program runs in the native picture's overlay, depth-tested
	orb_layers::enable(native::picture() == native::Picture::Native); // [b22 X2] R3-17: world layers drawn by the engine
	// [b16 O3c] The sharp HUD (pc_options `hud`, default Sharp): the GPU capture splits the HUD into `Frame::hd` (pc_frame.rs).
	let (tx, gs) = rac_engine::gsfull::ovl_pipe::start_from(pc_frame::start_sharp(), state.as_deref().unwrap_or("")).ok_or("gsfull start")?;
	if shots.is_some() && a.fields > 0 && std::env::var_os("RAC_TEST_WINDOW").is_some_and(|v| v == "hidden") {
		if let Ok(list) = std::env::var("RAC3_CAPTURE_FIELDS") {
			let schedule = rac_engine::gsfull::capture_fields::CaptureFields::parse(&list, a.fields)?;
			gs.capture.set(schedule).map_err(|_| "duplicate capture schedule")?;
		}
	}
	movie::register();
	let shared = Arc::new(shared::Shared::default());
	let serving = rac_engine::serve::on();
	real_clock::init(serving || a.fields > 0 || a.shots.is_some(), child);
	let r = game::Run { iso: a.iso.clone(), fields: a.fields, card: args::card_path(&player), state, gs: gs.clone() };
	let sh = shared.clone();
	let game = std::thread::Builder::new().name("ee".into()).stack_size(256 << 20);
	let game = if serving { game.spawn(move || { let (iso, card) = (r.iso.clone(), r.card.clone()); drop((r, tx)); serve::run(iso, card, sh) }) } else { game.spawn(move || game::game(r, tx, sh)) }.map_err(|e| e.to_string())?;
	let res = host::run(gs, shared.clone(), shots, a.iso.clone());
	let over = shared.clone();
	rac_engine::closing::begin(move || over.over.load(std::sync::atomic::Ordering::Acquire) && !states::saving()); // [P88] what follows may hang too
	rac_engine::texpack::discover::finish(); // [P6] RAC_TEXNAMES final write + the texture pack HUD counters line (as R&C2 host/game.rs; test runs)
	rac_engine::gscap_guard::quit();
	shared.quit.store(true, std::sync::atomic::Ordering::Relaxed);
	let _ = game.join();
	// [R3Q] A quick save still being written is finished first.
	states::wait_for_save();
	rac_engine::game_lock::release(); // no save can follow; the driver's shader files may take 30 s more
	res
}
