//! [PC] R&C3's PC options (build 16 item 1; R&C2's `rac2/options.rs` way): `<player dir>/pc_options.txt` (engine/pcopts.rs; the
//! launcher's Settings page and the in-game Options screen write it). LIVE: the window polls the file twice a second (`poll`) and a
//! change is in force from the next frame; `change` is the writer the Options rows use (opt_rows.rs `set`).
//! The engine reads the rest by itself once the pack answers: render scale (`Pack::render_scale_pct`), the fps limit
//! (`Pack::fps_setting`), the renderer (Gpu::new reads `renderer`), the aspect box, upscaler / frame generation / brightness /
//! contrast / resolution (their engine statics, set by `apply`). [b17] The Graphics verdict comes from the Graphics rows (`verdict`)
//! with the Frame smoothing row (smooth.rs). Also read here: the HUD row (`hud=sharp|original`) and the Picture row
//! (`picture=pc|ps2`, native.rs).

use rac_engine::gfx::Graphics;
use rac_engine::pcopts::{self, PcOptions};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant, SystemTime};

/// The options in force and the file stamp (modified time, length) they were read from.
struct Live {
	opts: Arc<PcOptions>,
	stamp: Option<(SystemTime, u64)>,
	path: PathBuf,
}

static LIVE: RwLock<Option<Live>> = RwLock::new(None);
/// Serialises loads and writes (the first `get` of two threads, `poll` against `change`).
static LOAD: Mutex<()> = Mutex::new(());
/// What the player changed and the file did not take (it could not be read or written then): on top of the next good read.
static KEPT: Mutex<pcopts::Changes> = Mutex::new(Vec::new());
/// The file was gone or damaged at the last look.
static GONE: AtomicBool = AtomicBool::new(false);
/// When `poll` last looked at the file.
static POLLED: Mutex<Option<Instant>> = Mutex::new(None);
const POLL_EVERY: Duration = Duration::from_millis(500);

/// The Picture row's key (`pc` = the native picture, the default; `ps2` = the emulated PS2 picture). Read once at the start.
pub const KEY_PICTURE: &str = "picture";

fn stamp_of(path: &Path) -> Option<(SystemTime, u64)> {
	let m = std::fs::metadata(path).ok()?;
	Some((m.modified().ok()?, m.len()))
}

/// The player's options in force (read on first use).
pub fn get() -> Arc<PcOptions> {
	if let Some(l) = LIVE.read().unwrap_or_else(|e| e.into_inner()).as_ref() {
		return l.opts.clone();
	}
	let _g = LOAD.lock().unwrap_or_else(|e| e.into_inner());
	if let Some(l) = LIVE.read().unwrap_or_else(|e| e.into_inner()).as_ref() {
		return l.opts.clone();
	}
	install(pcopts::file(), None)
}

/// Reads `path` and makes it the options in force (`old` = the ones it replaces, None at the start); LOAD held. A file that cannot be read
/// now changes nothing (`old` stays, the next look tries again); at the start its last copy is in force until then (engine pcopts_keep.rs).
fn install(path: PathBuf, old: Option<&Arc<PcOptions>>) -> Arc<PcOptions> {
	let stamp = stamp_of(&path);
	let mut settings=match old {
		None => PcOptions::load_for(&path,true),
		Some(old) => match PcOptions::load_now(&path,true) {
			Ok(o) => o,
			Err(true) => return old.clone(),
			// Gone or damaged: the options in force stay; still so at the next look, `poll` writes them back.
			Err(false) => {
				let mut o = (**old).clone();
				o.unread = false;
				let o = Arc::new(o);
				GONE.store(true, Relaxed);
				*LIVE.write().unwrap_or_else(|e| e.into_inner()) = Some(Live { opts: o.clone(), stamp, path });
				return o;
			}
		},
	};
	let mut stamp = stamp;
	{
		let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
		if !kept.is_empty() && !settings.unread {
			settings = pcopts::with(&settings, &kept, true);
			if settings.store(&path).is_ok() {
				eprintln!("rac3: PC options: {} change(s) made while the file could not be used are saved", kept.len());
				kept.clear();
				stamp = stamp_of(&path);
			}
		}
	}
    if old.is_none(){crate::modern_menu::native::launch(&mut settings);}
    let o=Arc::new(settings);
	let old = old.map(|o| &**o);
	if let Some(previous) = old {
		if previous.extra_get("resolution") != o.extra_get("resolution") {
			rac_engine::viewer::resolution::init(&o);
		}
		if previous.extra_get("framegen") != o.extra_get("framegen") {
			rac_engine::viewer::fgen_choice::reload(&o);
		}
	}
	apply(&o, old);
	*LIVE.write().unwrap_or_else(|e| e.into_inner()) = Some(Live { opts: o.clone(), stamp, path });
	o
}

/// The engine statics the options drive (at the start and after every change).
fn apply(o: &PcOptions, old: Option<&PcOptions>) {
	// Aspect ratio (engine viewer/aspect_box.rs): Auto = the window; a shape = the whole picture in a box of it.
	rac_engine::viewer::aspect_box::init(o);
	// Brightness / Contrast follow the file; Resolution and Frame Generation are read once at the start (the menu sets its own choice).
	let pic = |p: &PcOptions| (p.extra_get("brightness").map(str::to_owned), p.extra_get("contrast").map(str::to_owned));
	if old.is_none_or(|p| pic(p) != pic(o)) {
		rac_engine::viewer::picture_adjust::init(o);
	}
	if old.is_none() {
		rac_engine::viewer::fgen_choice::guess_card_from_name(true);
		rac_engine::viewer::fgen_choice::init(o);
		rac_engine::viewer::resolution::init(o);
	}
	// Upscaler and Upscale quality: from the file at the start and when the file's keys changed outside the menu.
	let up = |p: &PcOptions| (p.extra_get("dlss_preset").map(str::to_owned), p.extra_get("upscaler").map(str::to_owned), p.extra_get("upscale_q").map(str::to_owned));
	if old.is_none_or(|p| up(p) != up(o)) {
		rac_engine::viewer::upscale_choice::init(o);
	}
	// [b17 A] the atmosphere rows' engine statics (Smooth texture detail).
	crate::opt_rows_atmo::init(o);
	// [b19 M] Metal and Metal reflections (engine metal_option / metal_detail): live from the file.
	crate::opt_rows_fx::init(o);
	crate::weapon_options::init(o);
	rac_engine::gsfine::choice::init(o); // the PS2 picture under F1
	crate::supporters::set(crate::opt_rows_p4::value(o,"supporters")==Some(1));
	rac_engine::lava_option::init(o);
	rac_engine::achievements::popup::init(o);
	crate::opt_rows_fire::init(o); // [b19 X] Fire and volumetric smoke
	crate::opt_rows_ground::init(o); // [b19 S] Snow & sand, Surface detail, Craters
	// [b17 F] key binds / mouse rows / glyphs edited in the file outside the game (the launcher).
	if let Some(old) = old {
		crate::pc_controls::reload_if_changed(old, o);
	}
}

/// Window thread, every redraw: the file is looked at twice a second; a change (the launcher, a hand edit) is read and in force from
/// the next frame. True = re-read.
pub fn poll() -> bool {
	{
		let mut p = POLLED.lock().unwrap_or_else(|e| e.into_inner());
		if p.is_some_and(|t| t.elapsed() < POLL_EVERY) {
			return false;
		}
		*p = Some(Instant::now());
	}
	let _g = LOAD.lock().unwrap_or_else(|e| e.into_inner());
	let (path, stamp, old) = match LIVE.read().unwrap_or_else(|e| e.into_inner()).as_ref() {
		Some(l) => (l.path.clone(), l.stamp, l.opts.clone()),
		None => return false,
	};
	let same = stamp_of(&path) == stamp;
	if GONE.swap(false, Relaxed) && same {
		let saved = old.store(&path);
		eprintln!("rac3: PC options: the file was gone or damaged, written again{}", saved.err().map_or_else(String::new, |e| format!(": {e}")));
		if let Some(l) = LIVE.write().unwrap_or_else(|e| e.into_inner()).as_mut() {
			l.stamp = stamp_of(&path);
		}
		return false;
	}
	if same && !old.unread {
		return false;
	}
	let o = install(path, Some(&old));
	if Arc::ptr_eq(&o, &old) || GONE.load(Relaxed) {
		return false;
	}
	if *o != *old {
		eprintln!("rac3: PC options re-read (pc_options.txt changed)");
	}
	true
}

/// A writer (the Options rows, F11): `f` changes a copy, which is saved and in force at once.
pub fn change(f: impl FnOnce(&mut PcOptions)) -> std::io::Result<()> {
	let _g = LOAD.lock().unwrap_or_else(|e| e.into_inner());
	let live = LIVE.read().unwrap_or_else(|e| e.into_inner()).as_ref().map(|l| l.opts.clone());
	let mut cur = live.unwrap_or_else(|| install(pcopts::file(), None));
	// Not read yet, or changed by another program (the launcher) since the last look: once more now, so that the change goes on top of it.
	let stamp = LIVE.read().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|l| l.stamp);
	if cur.unread || stamp_of(&pcopts::file()) != stamp {
		cur = install(pcopts::file(), Some(&cur));
	}
	let mut o = (*cur).clone();
	f(&mut o);
	let path = LIVE.read().unwrap_or_else(|e| e.into_inner()).as_ref().map_or_else(pcopts::file, |l| l.path.clone());
	let saved = o.store(&path);
	{
		let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
		*kept = if saved.is_ok() { Vec::new() } else { pcopts::changes(std::mem::take(&mut *kept), &cur, &o) };
	}
	let o = Arc::new(o);
	apply(&o, Some(&cur));
	*LIVE.write().unwrap_or_else(|e| e.into_inner()) = Some(Live { opts: o, stamp: stamp_of(&path), path });
	saved
}

/// Writes `(key, value)` lines (package K's Controls / mouse / glyph rows hand them over: `pc_controls::tick`,
/// `pc_mouse::take_changes`, `pc_prompts::take_changes`) into the file in one save; nothing to write = no save.
pub fn write_extras(lines: Vec<(&'static str, Option<String>)>) {
	if lines.is_empty() {
		return;
	}
	if let Err(e) = change(|o| lines.into_iter().for_each(|(k, v)| o.extra_set(k, v))) {
		eprintln!("rac3: PC options: cannot save: {e}");
	}
}

/// The value of an extra key in force (package K's `load(&dyn Fn(&str) -> Option<String>)`).
pub fn extra(key: &str) -> Option<String> {
	get().extra_get(key).map(str::to_owned)
}

/// [PC] pc_options `hud=sharp|original` (default sharp; `RAC_HUD=original` wins over the file): the HUD and menus over the world
/// drawn a second time at the window's resolution by the GPU capture; original = the 512-wide picture of the game.
pub fn hud_sharp() -> bool {
	static ENV_ORIGINAL: OnceLock<bool> = OnceLock::new();
	get().hud_sharp() && !*ENV_ORIGINAL.get_or_init(|| std::env::var("RAC_HUD").is_ok_and(|v| v.eq_ignore_ascii_case("original")))
}

/// [PC] The Picture row (item 14): true = the native PC picture (no key, `pc`), false = `picture=ps2`.
pub fn picture_pc(o: &PcOptions) -> bool {
	!o.extra_get(KEY_PICTURE).is_some_and(|v| v.trim().eq_ignore_ascii_case("ps2"))
}

/// [PC] Frame smoothing (`smoothing`, on by default; smooth.rs).
pub fn smoothing() -> bool {
	get().smoothing.unwrap_or(true)
}

/// The pack's Graphics verdict (`Pack::graphics`, every frame).
pub fn graphics() -> Graphics {
	verdict(&get())
}

/// [b17] The Graphics verdict from the rows (R&C2's way): package S's light rows first (Lighting Enhanced by default on R&C3,
/// `opt_rows_light::LIGHTING_DEFAULT`), then the atmosphere rows (opt_rows_atmo.rs `fill`) and the water rows (opt_rows_water.rs
/// `fill`); both read `lighting` from the part before. Frame smoothing as before.
pub(crate) fn verdict(o: &PcOptions) -> Graphics {
	let r = o.graphics_rows();
	let lighting = crate::opt_rows_light::lighting(o);
	let lit = lighting != 0;
	let shadows_q = o.shadows.map_or(if lit { 3 } else { 0 }, |v| v.min(3));
	let g = Graphics {
		lighting,
		ao: lit && r[1] != 0,
		ao_q: if lit { r[1] } else { 0 },
		shadows: lit && shadows_q != 0,
		shadows_q: if lit { shadows_q } else { 0 },
		gi_q: if lit { r[10] } else { 0 },
		smoothing: o.smoothing.unwrap_or(true),
		..Graphics::CLASSIC
	};
	let g = crate::opt_rows_atmo::fill(g, o);
	let g = crate::opt_rows_water::fill(g, o);
	crate::opt_rows_fx::fill(g, o) // [b19 M] fur
}

/// [PC] FPS limit (`Pack::fps_setting`): `fps=30|60|120|144|off` (no key = the display's refresh rate).
pub fn fps_setting() -> u32 {
	get().fps_limit()
}

/// [PC] Render scale (`Pack::render_scale_pct`): `renderscale=50|75|100|125|150|200` (no key = 100).
pub fn render_scale_pct() -> u32 {
	get().render_scale()
}

/// [PC] Pack `reset_sizes` (engine gpu_errors.rs: lasting wgpu errors): Render scale 100 % and Aspect ratio Auto, saved and in force
/// from the next frame.
pub fn reset_sizes() -> bool {
	let r = change(|o| {
		o.extra_set("renderscale", None);
		rac_engine::viewer::aspect_box::set_from_ui(o, 0);
	});
	if let Err(e) = r {
		eprintln!("rac3: PC options: cannot save the size reset: {e}");
	}
	true
}

#[cfg(test)]
#[path = "options_tests.rs"]
mod tests;
