//! The game-neutral engine (engine split stage E1; plan: our notes): window and frame loop,
//! wgpu renderer and the PC effects, audio, movies, GS capture and GS-full, input devices, texture packs, the mod host, run log.
//! It must not reach into `rac1` (boundary test `src/boundary_tests.rs`, today's crossings in BOUNDARY_CAPS.txt, which only
//! shrink). Stage E1 is a pure move: each module kept its name, and the crate root re-exports it, so old paths still work.
//! Stage E3: its own crate, `rac-engine` (manifest rac-rs/crates/engine/Cargo.toml); it depends on `rac-formats`
//! only, so the compiler holds the boundary (no path into `rac1` compiles).

/// [P83 INSTALL] The folder this crate was built in (dev trees: files beside the source). The public exe (feature `split`) must not hold a path of the
/// PC it was built on: there it is the current folder.
#[cfg(not(feature = "split"))]
macro_rules! here {
	() => {
		env!("CARGO_MANIFEST_DIR")
	};
}
#[cfg(feature = "split")]
macro_rules! here {
	() => {
		"."
	};
}

pub mod achievements;
pub mod scan_gate;
pub(crate) mod portrait;
pub mod camera_turn;
pub mod camera_obstacles;
pub mod camera_cables;
pub mod camera_drop;
pub mod modcam_pose;
pub mod reticle;
pub mod wfx_option;
pub mod modcam_probe;
pub mod modcam_marker;
pub mod modcam_look;
pub mod modcam_shoulder;
pub mod modcam_shoulder_side;
pub mod modcam_frame;
pub mod modcam_level;
pub mod sea_bodies;
pub mod view_cull; // [b72 Q] R3-CORNERS: the drawn views for the game-side visible lists
pub mod devcam; // [b73 D] Debug mode's free camera, freeze / step, planet list, readout (game-neutral; R&C3 first)
pub mod devcam_draw; // [b73 D] its on-screen part
#[cfg(test)]
mod modcam_pose_tests;
pub mod audio;
pub mod audio_out;
pub mod awake;
pub mod awake_linux;
pub mod cursor_vis;
pub mod devtune;
pub mod serve;
pub mod solid;
pub mod diag;
pub mod disc_awake; // [PC] the drive with the disc image does not sleep while a game runs
pub mod dialog_linux;
pub mod display_res;
#[cfg(any(test, target_os = "linux"))]
pub mod update_notice;
pub mod dynlight;
pub mod field;
pub mod fmv;
pub mod fxpool;
pub mod gauss;
pub mod gfx;
pub mod gscap;
pub mod hang;
pub mod update_check;
pub mod gscap_guard;
pub mod gsfull;
pub mod gsfine; // [PC] the PS2 picture at 2x / 4x on the graphics card
pub mod fmath;
pub mod fxhash;
pub mod hot;
pub mod input;
pub mod loadlog;
pub mod looks;
pub mod furspec;
pub mod omni;
pub mod overlay;
pub mod hud_boxes;
pub mod pack;
pub mod pcopts;
pub mod profile_save;
pub mod card_safe; // [PC] the memory card file: locks, damage, a second writer
pub mod game_lock; // [PC] one game for one player folder
pub mod pipecache;
pub mod posefix;
pub mod prims;
pub mod prop;
pub mod quit;
pub mod slim;
pub mod render;
pub mod rtss_crash;
pub mod rtss_layer;
pub mod driver_store;
pub mod vram;
pub mod vram_stores;
pub mod exit_lock;
pub mod heap_who;
pub mod choice_box; // [PC] a message with our own words on its buttons
pub mod closing;
pub mod runlog;
#[cfg(any(test, target_os = "linux"))]
pub mod runlog_linux;
pub mod runlog_policy;
pub mod shadowgeom;
pub mod splitview;
pub mod spumix;
pub mod spurev;
pub mod texfilter;
pub mod texcensus; mod texcensus_look;
pub mod metal_option;
pub mod detail_option; // [b104] Surface detail (bump + grain) setting
pub mod smoke_option;
pub mod snow_option;
pub mod lava_option;
pub mod ground_rows;
pub mod ground_crater;
pub mod ground_feed;
pub mod ground_tune;
pub mod ground_src; // [b88 D3b]
pub mod smoke_rows;
pub mod shot_rows;
pub mod fire_option;
pub mod texpack;
// [UI-M]
pub mod draw_gate;
pub mod retail_layer;
// [/UI-M]
pub mod ui;
pub mod anim_decode;
pub mod viewer;
pub mod vendor_page;
pub mod warp;
pub mod wine;
pub mod install;
pub mod level_gate; // [P84 GATE] maps whose files are still coming
pub mod refused; // [P83 INSTALL] data files that are there but not usable
pub mod install_data; // [P83 INSTALL] start without a script: play.cfg, data folder

pub use install::{app_name, install_root};

// The modules of the crates below, under their old root paths (`crate::wad`, `crate::viewer`, ...).
use rac_formats::{anim, bytes, gameplay, gs_state, hud, iso, level, mesh, mobies, occlusion, physics, shrubs, sky, sound, terrain, ties, vumath};
#[cfg(test)]
use rac_formats::anim_pose;
