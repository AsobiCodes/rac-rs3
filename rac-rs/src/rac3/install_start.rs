//! [PC] The no-argument start of an installed R&C3: which switch belongs to which folder of `<root>/data`, and the start rows of the options
//! menu (`opt_rows.rs START`, `p30*`) that the test start files read. The engine half is `install_data.rs`; folder names:
//! `our notes`. A test start passes the disc as an argument and never comes here.
use rac_engine::install_data::{self, Install};
use std::collections::HashMap;
use std::ffi::OsString;
use std::path::Path;

/// The options of a new player (no `pc_options.txt` yet, or one without a setting): preset High and the Modern 3.0 menus, as in the test
/// profiles; no cheats, no skips. The rows' `def` ("Reset to default") says the same: test `a_new_file_is_the_reset_and_preset_high`.
pub(crate) const FIRST: &str = "version=1\nmenustyle=modern3\nao=high\nshadows=high\nwater=high\nparticles=high\nsunrays=high\nvegetation=lush\ngi=high\ndraw=high\nfog=high\nclouds=high\nfire=high\nsmoke=high\nfurstyle=fluffy\nsnow=high\nmetal=on\nmetal_detail=high\nmetal_reflect=100\nsurfdetail=bump\ndisplay=fullscreen\np30glass=on\np30menus=on\np30hud=on\nupscaler=auto\nupscale_q=auto\n";

/// Switch, folder under `data`.
const ART: [(&str, &str); 7] = [
	("RAC_STUDIO_OVERLAY", "models_Surfaces"),
	("RAC_STUDIO_LUSH_KIT", "lush"),
	("RAC_BASE_PACKS", "mods"),
	("RAC_P5_TEXTURES", "shared"),
	("RAC_P5_SCENES", "scenes"),
	("RAC_P5_LOD", "lod"),
	("RAC_STUDIO_LOD_ROOT", "lod_actors"),
];
const LOOK: &str = "studio_weather";
const PACKETS: &str = "packets/Surfaces/winner19";
/// Story maps with a scenery packet.
const MAPS: &str = "1,2,3,4,5,6,7,8,9,10,11,12,13,14,16,17,18,19,20,21,22,23,24,26,27,28,29";
const TUNE: &str = "shield_gain=0.057,metal_planar=0,scene_streams=0,post_opaque_skip=0,r13_cloud=1,r13_lava_bed=1,winner_equipment_pages=1,winner_cast_pages=1";
const TUNE_FAST: &str = ",winner_panel_edges=1,winner_fade=1,winner_live_cast=1,s09_ordered=1,s09_texel=1,s09_rigid=1,s09_picture=1,studio_trace_fast=1,studio_subject_z=1,studio_pose_bounds=0,studio_covered_rays=1,studio_prop_front=1,studio_layer_mask=1,winner_panel_packet=1,winner_metal_sheet=2,winner_split_material=1";
const TUNE_PACKETS: &str = ",studio_winner=3,winner_actors=0,winner_crowd=1,winner_ordered=1,winner_pool=1,fur_compute=1,studio_chunks=3,winner_equipment=1,winner_scale=1,winner_world_pages=1";

// Installed defaults. install_data::apply puts config and environment overrides
// after these values. The same plan runs for shader preparation and gameplay.
// The consumers retain their own tier, memory, feature and device limits.
const TUNE_064: &str = concat!(
	",shield_phase=1,phase_late=1,slot_ticket=1,dim_plane=1,motion_copy=1,post_input=1",
	",vram_fit=1,index_window=1,gear_warm=1,pose_upload=1,scene_retire=1,fg_recover=1",
	",safe_new_game=1,clean_f4=1,classic_fly=1,menu_idle=1,phoenix_slides=1,saber_pad=1,weapon_upright=1",
);
const TUNE_064_PACKETS: &str = concat!(
	",winner_shell_rate=2,trace_beside=1,shared_indices=1,cast_room=2,winner_ahead=0,load_peak=1",
	",winner_join=1,coarse_lighting=2,lamp_samples=1,sun_grid=1,rt_stable=1,cast_warm=1,tie_restore=2",
);

type Sets = Vec<(String, OsString)>;

/// The switches for this data folder and these options. `there`: is this path (relative to `data`) complete?
fn plan(data: &Path, o: &HashMap<String, String>, there: &dyn Fn(&str) -> bool) -> (Sets, Vec<String>) {
	let mut s: Sets = Vec::new();
	let mut missing = Vec::new();
	let opt = |k: &str| o.get(k).map_or("", String::as_str);
	let mut put = |k: &str, v: &str| s.push((k.to_string(), v.into()));
	for (k, v) in [("RAC_SHADER_BOOT", "1"), ("RAC3_MOVIES", "1"), ("RAC_L01", "1"), ("RAC_P30_FIXED_ART", "1"), ("RAC_P30_FAMILY", "Surfaces"), ("RAC_STUDIO_VARIANT", "0000"), ("RAC_NEED_RT", "1")] {
		put(k, v);
	}
	// The start rows of the options menu.
	put("RAC_FAST_GLASS", if opt("p30glass") == "off" { "1" } else { "0" });
	for (row, word, k, v) in [
		("p30rt", "off", "RAC_STUDIO_RT", "0"),
		("p30vsync", "on", "RAC_VSYNC", "1"),
		("p30hudtex", "off", "RAC_TEXPACK_HUD", "0"),
		("p30fps", "on", "RAC_FPS_METER", "1"),
		("p30stars", "off", "RAC_STARS", "0"),
		("p30haze", "off", "RAC_HAZE", "0"),
		("p30title", "off", "RAC3_TITLE_MODERN", "0"),
		("p30bg", "off", "RAC3_TITLE_BG", "0"),
	] {
		if opt(row) == word {
			put(k, v);
		}
	}
	if opt("p30glow") != "on" {
		put("RAC_GLOW", "0");
	}
	if matches!(opt("p30language"), "0" | "1" | "2" | "3" | "4") {
		put("RAC3_LANG", opt("p30language"));
	}
	if matches!(opt("p30armour"), "0" | "1" | "2" | "3" | "4") {
		put("RAC3_STUDIO_SUIT", opt("p30armour"));
	}
	if !matches!(opt("menustyle"), "" | "modern3") {
		put("RAC3_UI_DRAW_GATE", "0");
		put("RAC3_HUD_DRAW_GATE", "0");
	}
	put("RAC_LIQUID_RT", "1");
	// Old files may say `p30quality=1` / `3` or `p30optimized=off` (the scenery before the packets): no row could take that back.
	put("RAC_STUDIO_QUALITY", "2");
	// The folders.
	let mut tune = String::from(TUNE);
	let mut at = |s: &mut Sets, k: &str, f: &str| {
		let ok = there(f);
		if ok {
			s.push((k.to_string(), data.join(f).into_os_string()));
		} else {
			missing.push(f.to_string());
		}
		ok
	};
	let look = at(&mut s, "RAC_STUDIO_DIR", LOOK);
	if look {
		// The full clouds belong to High; the lower rows keep the general sky.
		if !matches!(opt("clouds"), "classic" | "off" | "0" | "low" | "medium" | "1" | "2") {
			tune += ",cl_q=0";
		} else {
			s.push(("RAC_STUDIO_SKY".into(), "low".into()));
		}
	}
	for (k, f) in ART {
		at(&mut s, k, f);
	}
	if there("lod") {
		s.push(("RAC_P5_INDEXED".into(), "1".into()));
	}
	at(&mut s, "RAC_P5_MAPS", "maps");
	let tier = if matches!(opt("p30tier"), "low" | "medium") { opt("p30tier") } else { "high" };
	for (k, v) in [("RAC_P30_FIXED_CAST", "1"), ("RAC_RENDER_TIER", tier), ("RAC_LIGHT_FILTER", "field4")] {
		s.push((k.into(), v.into()));
	}
	tune += TUNE_FAST;
	tune += TUNE_064;
	// The scenery packets (approved snow, ice and rocks live only there); without them the road over light data and .p5s.
	if at(&mut s, "RAC_STUDIO_WINNER_ROOT", PACKETS) {
		s.push(("RAC_STUDIO_WINNER_MAPS".into(), MAPS.into()));
		s.push(("RAC_FULL_LIGHT".into(), "maps=02,05,06,21".into()));
		tune += TUNE_PACKETS;
		tune += TUNE_064_PACKETS;
		if at(&mut s, "RAC_GF_SOURCES", "final_ids") {
			s.push(("RAC_GF_RESIDUAL".into(), "1".into()));
		}
		at(&mut s, "RAC_STUDIO_RESPONSE", "sheet_tables");
	}
	if opt("p30bounds") == "off" {
		tune += ",studio_actor_bound=0,studio_bounds=0";
	}
	s.push(("RAC_TUNE".into(), tune.into()));
	(s, missing)
}

/// First in `main`. Err: the text of the box that was shown, the game does not start.
pub fn apply(args: usize) -> Result<(), String> {
	if args > 0 || std::env::var_os("RAC3_ISO").is_some() {
		return Ok(());
	}
	let i: Install = install_data::read().inspect_err(|e| install_data::tell(e))?;
	let player = i.root.join("player");
	let mut sets: Sets = i.cfg.sets.iter().map(|(k, v)| (k.clone(), v.into())).collect();
	sets.push(("RAC3_ISO".into(), i.iso.clone().into_os_string()));
	sets.push(("RAC_PLAYER_DIR".into(), player.clone().into_os_string()));
	sets.push(("RAC_READY_DIR".into(), i.data.join("ready").into_os_string())); // [P84 GATE]
	sets.push(("RAC_GSGPU_CACHEDIR".into(), i.root.join("generated").join("shaders").into_os_string()));
	// [P85 FIRST START] The packs come while the game (or `--prepare`) already runs. With the look folder there, every switch is set as in the
	// finished install: a switch that comes later would change the shader texts and so make the shaders built so far worthless.
	// The graphics preset the card can carry: a new player's file, and once in the file of who already plays.
	let first = crate::first_card::start(&player, FIRST);
	let (options, there) = (install_data::player_options(&player, &first), |f: &str| i.data.join(f).is_dir());
	let (_, missing) = plan(&i.data, &options, &there);
	let (more, _) = plan(&i.data, &options, &|f| there(LOOK) || there(f));
	sets.extend(more);
	// SAFETY: first in `main`, no other thread runs yet.
	unsafe { install_data::apply(sets) };
	if let Some(l) = i.cfg.lang.as_deref().and_then(rac_engine::pcopts::Lang::from_code) {
		rac_engine::pcopts::set_setup_lang(l);
	}
	let _ = MISSING.set((i.data, missing));
	Ok(())
}

static MISSING: std::sync::OnceLock<(std::path::PathBuf, Vec<String>)> = std::sync::OnceLock::new();

/// Once the run log is open: what of the picture data is not there.
pub fn report() {
	let Some((data, missing)) = MISSING.get() else { return };
	eprintln!("install: picture data {}{}", data.display(), if missing.is_empty() { ": complete".to_string() } else { format!(", not there: {}", missing.join(", ")) });
	if missing.iter().any(|m| m == LOOK) {
		install_data::tell(&format!("The new picture data is not there:\n{}\n\nThe game starts with its old PS2 models. Run {} again to get the new ones.", data.join(LOOK).display(), rac_engine::setup_name!()));
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn of<'a>(s: &'a Sets, k: &str) -> Option<&'a str> {
		s.iter().find(|(n, _)| n == k).and_then(|(_, v)| v.to_str())
	}

	/// Three things say what a new player has: the start file, "Reset to default" of every row, and preset High. They must not part.
	#[test]
	fn a_new_file_is_the_reset_and_preset_high() {
		let o = rac_engine::pcopts::PcOptions::parse(FIRST);
		let m = crate::modern_menu::menu();
		// Found out on this PC (`auto`), or for the player to switch on: ui/live.rs `START`, `UNTOUCHED`.
		let own = ["upscaler", "upscale_q", "framegen"];
		for (_, _, r) in m.rows().filter(|(_, _, r)| !own.contains(&r.id)) {
			let now = if r.id == crate::modern2_style::ID { Some(crate::modern2_style::file_style(&o).index()) } else { crate::opt_rows::value(&o, r.id) };
			if let Some(v) = now {
				assert_eq!(v, r.def, "{}: reset is not the start file", r.id);
			}
		}
		for (id, v) in m.presets[2].sets.iter().filter(|(id, _)| !own.contains(id)) {
			assert_eq!(crate::opt_rows::value(&o, id), Some(*v), "{id}: preset High is not the start file");
		}
		assert!(crate::opt_rows_fx::metal_on(&o) && crate::opt_rows_fx::METAL.def == 3 && !m.rows().any(|(_, _, r)| r.id.starts_with("metal")));
		assert!(m.presets.iter().all(|p| p.sets.iter().all(|(id, _)| *id != "renderer")), "a preset leaves the renderer alone");
	}

	#[test]
	fn a_full_install_is_the_high_start() {
		let (s, missing) = plan(Path::new("d"), &HashMap::new(), &|_| true);
		assert!(missing.is_empty());
		assert_eq!(of(&s, "RAC_RENDER_TIER"), Some("high"));
		assert!(of(&s, "RAC_TUNE").unwrap().contains("cl_q=0") && of(&s, "RAC_TUNE").unwrap().contains("studio_winner=3"));
		assert_eq!(of(&s, "RAC3_STUDIO_SUIT"), None, "the suit the player wears");
	}

	#[test]
	fn a_missing_folder_leaves_its_switches_out() {
		let (s, missing) = plan(Path::new("d"), &HashMap::new(), &|f| f != PACKETS && f != LOOK);
		assert_eq!(missing, [LOOK, PACKETS]);
		assert_eq!(of(&s, "RAC_STUDIO_WINNER_ROOT"), None);
		assert_eq!(of(&s, "RAC_STUDIO_WINNER_MAPS"), None);
		assert!(!of(&s, "RAC_TUNE").unwrap().contains("studio_winner"));
	}
}
