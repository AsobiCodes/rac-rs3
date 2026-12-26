//! [b37 WX2] The menu's own 3D model drawn natively (standing rule: nothing shown made by the imitated GS / VU1). Retail draws the
//! selected item of the vendor and of the pause Weapons / Gadgets pages with the moby program (VU1 program 11); until build 37 those
//! runs went to the GS overlay (engine gsfull/overlay.rs: `menu_3d` in a frozen-screen menu, else the orphan rule: the class is in no
//! moby table, so its packets were nobody's).
//! Path: game thread (scene.rs) adds a record of the class to the field's list (`add`: decoded, textures asked, stamped) and hands
//! its index-list keys to the engine (`keys`); the engine keeps the moby program's input of each menu run and skips the run
//! (gsfull/menu_model.rs); the window (scene_draw.rs) builds the class like any moby (Props) but draws it with the game's own
//! matrices read from that input (`wx2_vu`) over the overlay picture (engine viewer/gpu/menu_model.rs), not in the world.
//! `RAC3_WX2=0`: old path (the overlay draws the model). `RAC3_WX2LOG=1`: one line per change of the draw.
use crate::scene::MobyRec;
use rac_engine::gsfull::menu_model as mm;
use rac_engine::viewer::gpu::menu_model::MenuDraw;
use std::sync::atomic::{AtomicBool, Ordering};

/// The menu model's class buffer [C: b36 WX facts].
pub const MENU_CLASS: u32 = 0x1f0_c000;

/// Off = everything as before build 37 (no record added, the engine never captures or skips a run).
pub fn on() -> bool {
	static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*ON.get_or_init(|| std::env::var("RAC3_WX2").is_ok_and(|v| v.trim() == "1"))
}

fn log_on() -> bool {
	static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*ON.get_or_init(|| std::env::var_os("RAC3_WX2LOG").is_some())
}

/// Boot (lib.rs): the engine captures and skips the menu runs (the only setter of `menu_model::set_native`).
pub fn init() {
	mm::set_native(on());
}

/// Is `m` the menu model's record (never a world moby)?
pub fn is_menu(m: &MobyRec) -> bool {
	// The ship and other live models can occupy this buffer too.
	// Only add() below makes a synthetic record with no RAM address.
	m.addr == 0 && m.hdr == MENU_CLASS
}

/// Game thread, each field: the menu class as a record of the list while the buffer holds a class (decoded / stamped / its textures
/// asked like the held weapon; the window never places it in the world). Bind pose (`pose` None) [I: the record 0x8a5d40 had no
/// animation running, b36 WX].
pub fn add(ram: &[u8], list: &mut Vec<MobyRec>) {
	if !on() {
		return;
	}
	if !crate::scene::class_shape(ram, MENU_CLASS) || list.iter().any(|m| m.hdr == MENU_CLASS) {
		keys(&[]);
		return;
	}
	// Its index-list keys every field (a new item's lists are known before its decode: its runs are never the overlay's).
	keys(&crate::scene::index_keys_of(ram, MENU_CLASS));
	let scale = ram.get(MENU_CLASS as usize + 0x24..MENU_CLASS as usize + 0x28).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).filter(|s| s.is_finite() && *s > 0.0).unwrap_or(1.0);
	let rows = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
	list.push(MobyRec { retail_id: u16::MAX, addr: 0, class: MENU_CLASS, hdr: MENU_CLASS, pose: None, tint: None, pos: [0.0; 3], rows, scale, alpha: 0x80, additive: false, light: ([0x40; 3], 0), metal: None });
}

/// Game thread: the class's index-list keys (the engine tells the menu runs by them).
pub fn keys(keys: &[u64]) {
	mm::set_keys(keys); // (used only while the engine wants menu runs: native on, or its RAC_MENU_VUDUMP debug)
}

static READY: AtomicBool = AtomicBool::new(false);

/// Game thread: the window draws the class's current model (else nothing is drawn meanwhile: the run is still skipped).
pub fn set_ready(r: bool) {
	READY.store(r, Ordering::Relaxed);
}

/// The menu runs of the picture's field (the same field, else the newest of the last few).
fn runs(field: u64) -> Option<std::sync::Arc<Vec<mm::Run>>> {
	if let Some(r) = mm::runs_at(field).filter(|r| !r.is_empty()) {
		return Some(r);
	}
	mm::newest().filter(|(f, _)| f.abs_diff(field) <= 2).map(|x| x.1)
}

/// Window, each frame (scene_draw.rs after the classes are built): the model's mesh (`built`: stamp of the build, mesh, textures) to
/// the engine and its draw from this field's runs.
pub fn frame(g: &mut rac_engine::viewer::Gpu, field: u64, menu: bool, built: Option<(u64, &rac_formats::mesh::Mesh, &std::collections::HashMap<u32, rac_formats::level::Texture>)>) {
	let runs_now = runs(field);
	let draw = match (on(), menu, built, &runs_now) {
		(true, true, Some((stamp, mesh, tex)), Some(runs)) if READY.load(Ordering::Relaxed) => {
			let mut keys: Vec<u32> = mesh.faces.iter().map(|f| f.0 & rac_formats::mobies::SLOT_MASK).collect();
			keys.sort_unstable();
			keys.dedup();
			g.add_texture_slots(&keys, tex);
			if g.set_menu_model_mesh(stamp, mesh) { runs.first().and_then(crate::wx2_vu::draw_of) } else { None }
		}
		_ => None,
	};
	if log_on() {
		static LAST: std::sync::Mutex<Option<(bool, bool, bool, Option<MenuDraw>)>> = std::sync::Mutex::new(None);
		let now = (menu, built.is_some(), runs_now.is_some(), draw);
		if let Ok(mut l) = LAST.lock() {
			if *l != Some(now) {
				eprintln!("wx2: field {field} rec {menu} built {} runs {:?} ready {} draw {draw:?}", now.1, runs_now.as_ref().map(|r| r.len()), READY.load(Ordering::Relaxed));
				*l = Some(now);
			}
		}
	}
	g.set_menu_model_draw(draw);
}

#[cfg(test)]
#[path = "wx2_menu_tests.rs"]
mod tests;
