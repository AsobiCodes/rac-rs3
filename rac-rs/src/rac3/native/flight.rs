//! [PC] [062 TRAVEL] What a map needs of its own files only, begun when the game asks for the travel and not when it has arrived: the level file's
//! textures, the texture pack over them, and through the engine (studio_ahead.rs) the packet and the light data. What reads the game's memory (the
//! terrain and tie colours, the check of the core) stays at the arrival. The old map leaves the renderer now: nothing of it is drawn from here on
//! (`Tracker::camera` drops the view with the exit flag). `RAC_TUNE travel_ahead=0` = as before.
use crate::shared::Shared;
use crate::world::Pictures;
use rac_formats::level::Level;
use std::sync::atomic::Ordering;
use std::sync::{Mutex, MutexGuard};
use std::thread::JoinHandle;

/// The level file as `load_level_image` gives it, with its textures.
pub(crate) type Early = (Level, Vec<u8>, Pictures);
struct Job {
	iso: String,
	level: usize,
	thread: JoinHandle<Option<Early>>,
}
static JOB: Mutex<Option<Job>> = Mutex::new(None);

fn job() -> MutexGuard<'static, Option<Job>> {
	JOB.lock().unwrap_or_else(|e| e.into_inner())
}

/// The level file and textures of `level` if they were begun (waited for), once. Those of another level go.
pub(crate) fn take(iso: &str, level: usize) -> Option<Early> {
	let j = job().take()?;
	if j.iso != iso || j.level != level { return None; } // its thread ends by itself, the result goes with it
	let t = std::time::Instant::now();
	let r = j.thread.join().ok().flatten();
	eprintln!("rac3: native: level {level} waited {} ms for its textures begun on the way, taken: {}", t.elapsed().as_millis(), r.is_some());
	r
}

fn begin(iso: &str, level: usize) {
	let mut slot = job();
	if slot.as_ref().is_some_and(|j| j.iso == iso && j.level == level) { return; }
	let path = iso.to_string();
	*slot = rac_engine::viewer::bgpool::spawn("rac3-flight", 64 << 20, move || {
		let _read = rac_engine::viewer::gpu::studio_ahead::Read(level); // however it ends
		let t = std::time::Instant::now();
		let (l, raw) = rac_formats::rc3::level::load_level_image(&path, level).map_err(|e| eprintln!("rac3: native: level {level} on the way: {e}")).ok()?;
		let mut p = Pictures::of(&l).map_err(|e| eprintln!("rac3: native: level {level} on the way: {e}")).ok()?;
		p.begin();
		crate::glow::truth(&l, &raw, &p.textures);
		// The new scenery's walls need the collision of the map before its packet is there (engine solid/live.rs).
		if rac_engine::solid::live::on() {
			let n = rac_formats::rc2::level::chunk_blocks(&raw).map_or(0, |b| b.len()).max(1);
			rac_engine::solid::live::ground(level, (0..n).map(|k| crate::veg::collision_cached(&l, &raw, k)).collect());
		}
		eprintln!("rac3: native: level {level}: file and textures read on the way in {} ms", t.elapsed().as_millis());
		Some((l, raw, p))
	}).ok().map(|thread| Job { iso: iso.to_string(), level, thread });
}

/// The terrain chunk + 1 a map had at its last arrival in this session (0 = not seen yet).
static LANDED: [std::sync::atomic::AtomicU8; 64] = [const { std::sync::atomic::AtomicU8::new(0) }; 64];

static UNDER_WAY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The chunk a travel ends in: as the last time, else the core's own.
fn landing(level: usize) -> usize {
	match LANDED.get(level).map_or(0, |a| a.load(Ordering::Relaxed)) {
		0 => (level == 7) as usize,
		n => n as usize - 1,
	}
}

/// A whole map was decoded at the arrival.
pub(super) fn landed(level: usize, chunk: usize) {
	if !UNDER_WAY.swap(false, Ordering::Relaxed) { return; } // a quick load stands anywhere on its map
	if let Some(a) = LANDED.get(level) { a.store(chunk.min(200) as u8 + 1, Ordering::Relaxed); }
}

impl super::Tracker {
	/// The exit flag is up and `level`, another one than the renderer holds, is where the game goes.
	pub(super) fn depart(&mut self, field: u64, ram: &[u8], level: u32, sh: &Shared) {
		if !rac_engine::viewer::gpu::studio_ahead::on() || !crate::omni_bind::exit(ram) || super::picture() != super::Picture::Native
			|| super::first_upload::cancelled(sh) || crate::scenery::view().is_some() || crate::shared::review_waits() { return; }
		let Ok(mut s) = sh.native.lock() else { return };
		// No level in the renderer (the title, a load that still runs), or the same one again (a restart): as before.
		if !s.renderer.open() || s.resident.is_none_or(|(old, _)| old == level) || self.loading.load(Ordering::Acquire) || s.scene_ctx.is_none() { return; }
		eprintln!("rac3: native: on the way to level {level} from field {field}: begun ahead");
		rac_engine::hot::waited(true);
		UNDER_WAY.store(true, Ordering::Relaxed);
		let old = self.invalidate(&mut s);
		if let Some(ctx) = &s.scene_ctx { ctx.studio_ahead(level as usize, landing(level as usize)); }
		drop(s);
		if let Some(old) = old {
			let _ = std::thread::Builder::new().name("rac3-retire".into()).spawn(move || drop(old));
		}
		begin(&self.iso, level as usize);
	}
}
