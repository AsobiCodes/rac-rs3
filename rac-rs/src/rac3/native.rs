//! The native picture of R&C3 (first stage: terrain, shrubs, textures and lights of the level from the disc; no mobies).
//! `RAC3_PICTURE` (wins over the Options row Picture, `picture=pc|ps2`, default pc = native) = `gs` (the emulated PS2 picture alone), `native` (the native world with the GS picture's HUD over it,
//! the GS pipe in overlay mode) or `compare` (the native world alone in the window; `--shots` saves the GS picture fNNNNNN.png
//! AND the native picture nNNNNNN.png of the same field).
//! The game thread's `Tracker` finds the camera block (addrs.rs) after every field, keeps the recent views by field and loads the
//! level's World on a level change; the window takes the World and draws with the view of the GS frame's field.

use crate::addrs::{Addrs, NEXT_LEVEL, View, u32_at};
use crate::shared::Shared;
use crate::scene_draw::body64::{self, field_owner};
use crate::world::World;
use rac_engine::viewer::gpu::arrival;
use rac_engine::viewer::studio::ahead::shot;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

mod first_upload;
pub(crate) mod images;
pub(crate) mod flight;
mod scene_load;
mod obstacles;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Picture {
	Gs,
	Native,
	Compare,
}

/// The value of `RAC3_PICTURE` (anything unknown = gs).
pub fn picture_of(v: Option<&str>) -> Picture {
	match v.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
		Some("native") => Picture::Native,
		Some("compare") => Picture::Compare,
		_ => Picture::Gs,
	}
}

/// [b16 item 14] `RAC3_PICTURE` wins when set; else the Options row Picture (`picture=pc|ps2`; no key = the native PC picture).
pub fn picture_from(env: Option<&str>, pc: bool) -> Picture {
	match env {
		Some(v) => picture_of(Some(v)),
		None if pc => Picture::Native,
		None => Picture::Gs,
	}
}

/// The picture of this run (read once at the start).
pub fn picture() -> Picture {
	static P: OnceLock<Picture> = OnceLock::new();
	*P.get_or_init(|| {
		let env = std::env::var("RAC3_PICTURE").ok();
		let p = picture_from(env.as_deref(), crate::options::picture_pc(&crate::options::get()));
		rac_engine::viewer::fgen_follow::set_flat_picture(p != Picture::Native); // [FG] no generated frames on the flat console picture
		p
	})
}

/// Views kept for the window (the GS threads run a few fields behind the game thread).
const KEEP: usize = 32;

#[derive(Default)]
pub struct NativeState {
	/// Per-window startup, shared with the tracker only while it waits on a world.
	renderer: first_upload::Renderer,
	/// (field, the game's camera at the end of that field).
	pub views: VecDeque<(u64, View)>,
	near: VecDeque<(u64,usize,f32)>,
	// Field, level, fog, film lighting, explicit cutscene mark.
	fog: VecDeque<(u64, usize, Option<crate::live_fog::Fog>, bool, bool)>,
	/// A newly loaded level, for the window to take.
	pub(crate) world: Option<scene_load::Ready>,
	pub(crate) scene_ctx: Option<rac_engine::viewer::gpu::SceneCtx>,
	pub(crate) resident: Option<(u32,u32)>,
	pub(crate) bodies: field_owner::World,
	/// Carried with the first world of a level, never with streaming chunks.
	pub upload: Option<arrival::Upload>,
	/// [R3W6] (field, the mobies drawn that field), the classes decoded from RAM this level and the level generation (scene.rs).
	pub mobies: VecDeque<(u64, Arc<Vec<crate::scene::MobyRec>>)>,
	/// Match geometry ownership to the packet field, independently of pose lag.
	pub residual: VecDeque<(u64, Arc<Vec<(u32, Vec<u64>)>>)>,
	pub moby_classes: Vec<Arc<crate::scene::RamClass>>,
	/// [P89 SWITCH] Classes that got other contents (a weapon switch): (the field it counts from, the class before), oldest first.
	moby_before: Vec<(u64, Arc<crate::scene::RamClass>)>,
	pub moby_level: u64,
	/// [R3W16] (field, the shadow casters of that field and the mobies of the game's caster list) (shadows.rs).
	pub shadows: VecDeque<(u64, Arc<Casters>)>,
	/// [R3T] The newest level's tie colours (tiecol.rs) and whether its capture still has to start (the window starts it once the
	/// world above is taken, i.e. the engine has that level's ties).
	pub tie_cols: crate::tiecol::TieCols,
	pub tie_start: bool,
	/// [R3W11] The world waiting above is another terrain chunk of the level in the renderer: `tie_cols` stays and is written
	/// into the rebuilt scene again (`TieCols::reapply`).
	pub tie_redo: bool,
	/// [R3] The ties the game hides (tie_hide.rs): the flags by tie record of the fields they changed in (`note_ties`), and what
	/// the engine was told.
	pub tie_flags: VecDeque<(u64, Arc<Vec<bool>>)>,
	pub tie_hide: crate::tie_hide::TieHide,
	/// [b74 QA] The occlusion mask the game's tie draw used, by the field it changed in (`note_occ`; empty = none: hidden-by-design).
	occ_masks: VecDeque<(u64, Arc<[u8; 128]>)>,
	tie_history: crate::tie_move::History,
	tie_floors: Arc<crate::tie_stand::Floors>,
	/// The lamps the game colours itself, by the field they changed in (tie_tint.rs), and what the engine was told.
	tie_tints: VecDeque<(u64, Arc<crate::tie_tint::Tints>)>,
	tie_tint: crate::tie_tint::TieTint,
	/// The turning sky shells by field (sky_turn.rs).
	sky_turns: VecDeque<(u64, crate::sky_turn::Angles)>,
	tie_move: crate::tie_move::TieMove,
	/// [b14 L2] The game's dynamic light slots (dynlights.rs) by the field they changed in (`note_lights`).
	pub bursts: VecDeque<(u64, Arc<crate::fx_pool::Frame>)>,
	pub lights: VecDeque<(u64, crate::dynlights::Table)>,
	/// [b15 P] The level `lights` belong to (a level change clears the history) and the serial table the native picture's own world
	/// relight follows (`tie_frame`; `Gpu.table` stays free, so mobies and debris take no light from it).
	pub lights_level: i32,
	pub world_table: [Option<rac_engine::dynlight::SlotLight>; rac_engine::dynlight::LIGHT_SLOTS],
	/// The tracker holds a valid camera block this field (false: front end, flights, a level the finder does not know), and the
	/// renderer holds the world of the level the tracker is in (false from a new level's load start until the window took it).
	/// Without both the window shows the whole emulated picture.
	pub live: bool,
	pub world_ok: bool,
}

/// The window can accept a scene now. This does not acknowledge the scene itself.
pub(crate) fn renderer_started(sh: &Shared) {
	if let Ok(s) = sh.native.lock() {
		s.renderer.started();
	}
	sh.scene_ready.notify_all();
}

// Keep first-upload and capture deadlines on the far side of the opt-in renderer build.
pub(crate) fn await_shader_boot(sh: &Shared) -> bool {
    use std::time::{Duration, Instant};
    use rac_engine::viewer::{compile_progress, registry};
    let mut last_change = Instant::now();
    let mut progress = compile_progress::counts();
    let Ok(mut state) = sh.native.lock() else { return false };
    while !state.renderer.open() || !registry::ready() {
        if sh.quit.load(Ordering::Relaxed) || sh.quit_req.load(Ordering::Relaxed) { return false; }
        // A cold first launch can exceed ten minutes. Keep the time limit
        // for a stalled device, never abandon a growing shader inventory.
        let now = compile_progress::counts();
        if progress != now {
            progress = now;
            last_change = Instant::now();
        }
        if last_change.elapsed() >= Duration::from_secs(600) {
            eprintln!("rac3: renderer startup stalled at {} / {} for ten minutes", progress.0, progress.1);
            return false;
        }
        let Ok((s, _)) = sh.scene_ready.wait_timeout(state, Duration::from_millis(100)) else { return false };
        state = s;
    }
    true
}

/// [R3W16] One field's shadow records and the record addresses of the mobies that cast them.
pub type Casters = (Vec<rac_engine::shadowgeom::RecCaster>, Vec<u32>);

impl NativeState {
	/// [R3W16] The casters of `field` (else the newest before it; none while the game builds no shadows).
	pub fn shadows_at(&self, field: u64) -> Option<Arc<Casters>> {
		self.shadows.iter().rev().find(|(f, _)| *f <= field).map(|x| x.1.clone())
	}

	/// [R3W6] The mobies of `field` (else the newest before it) with the level generation and every class decoded so far.
	pub fn mobies_at(&self, field: u64) -> Option<(u64, Vec<Arc<crate::scene::RamClass>>, Arc<Vec<crate::scene::MobyRec>>)> {
		let l = self.records_at(field)?;
		// [P89 SWITCH] The pose is that of `l`'s field: a gun switched later than that is not shown yet.
		let classes = self.classes_at(l.0).cloned().collect();
		Some((self.moby_level, classes, l.1.clone()))
	}

	/// Position-only clients do not need to resolve the class table or
	/// clone its references while holding the native scene lock.
	pub(crate) fn records_at(&self, field: u64) -> Option<&(u64, Arc<Vec<crate::scene::MobyRec>>)> {
		self.mobies.iter().rev().find(|(f, _)| *f <= field).or(self.mobies.front())
	}

	pub(crate) fn classes_at(&self, sample: u64) -> impl Iterator<Item = &Arc<crate::scene::RamClass>> {
		self.moby_classes.iter().map(move |c| crate::weapon_stamp::in_step(c, &self.moby_before, sample, |o| o.hdr == c.hdr))
	}

	pub fn push(&mut self, field: u64, v: View) {
		self.views.push_back((field, v));
		while self.views.len() > KEEP {
			self.views.pop_front();
		}
	}

	/// [R3] The game's tie hide flags after `field` (None = no tie table: a level change); only a changed set is kept.
	pub fn note_ties(&mut self, field: u64, hid: Option<Arc<Vec<bool>>>) {
		let Some(h) = hid else { return self.tie_flags.clear() };
		if self.tie_flags.back().is_some_and(|(_, l)| Arc::ptr_eq(l, &h)) {
			return;
		}
		self.tie_flags.push_back((field, h));
		while self.tie_flags.len() > KEEP {
			self.tie_flags.pop_front();
		}
	}

	/// [b15 P] `note_lights` for the running `level`: a level change drops the old level's light history first (a slot alive at the
	/// old level's last view must not light the new terrain), as does `clear_lights` where the views are dropped.
	pub fn note_lights_for(&mut self, level: i32, field: u64, t: crate::dynlights::Table) {
		if self.lights_level != level {
			self.lights_level = level;
			self.clear_lights();
		}
		self.note_lights(field, t);
	}

	pub fn clear_lights(&mut self) {
		self.lights.clear();
		self.bursts.clear();
	}

	/// [b14 L2] The game's light slots after `field`; only a changed table is kept.
	pub fn note_lights(&mut self, field: u64, t: crate::dynlights::Table) {
		if self.lights.back().map_or(t.iter().all(|l| l.is_none()), |(_, l)| *l == t) {
			return;
		}
		self.lights.push_back((field, t));
		while self.lights.len() > KEEP {
			self.lights.pop_front();
		}
	}

	/// Never borrow a future flash. Before a level's first lit field all slots were free.
	pub fn lights_at(&self, field: u64) -> crate::dynlights::Table {
		self.lights.iter().rev().find(|(f, _)| *f <= field).map_or([None; rac_engine::dynlight::LIGHT_SLOTS], |x| x.1)
	}

	/// [b74 QA] The game's occlusion mask after `field` (None = no mask copy in the level's code: a level change, menus).
	pub fn note_occ(&mut self, field: u64, mask: Option<Arc<[u8; 128]>>) {
		let Some(m) = mask else { return self.occ_masks.clear() };
		if self.occ_masks.back().is_some_and(|(_, l)| Arc::ptr_eq(l, &m)) {
			return;
		}
		self.occ_masks.push_back((field, m));
		while self.occ_masks.len() > KEEP {
			self.occ_masks.pop_front();
		}
	}

	/// [b74 QA] The game's occlusion mask of `field` (the newest of a field up to it; none older: the fallback mask is a superset).
	pub fn occ_at(&self, field: u64) -> Option<[u8; 128]> {
		self.occ_masks.iter().rev().find(|(f, _)| *f <= field).map(|x| *x.1)
	}

	/// The tie hide flags of `field`: the newest set of a field up to it, else the oldest one kept.
	pub fn ties_at(&self, field: u64) -> Option<Arc<Vec<bool>>> {
		self.tie_flags.iter().rev().find(|(f, _)| *f <= field).or(self.tie_flags.front()).map(|x| x.1.clone())
	}

	/// The view of `field`, else the newest one before it.
	pub fn view_at(&self, field: u64) -> Option<View> {
		self.views.iter().rev().find(|(f, _)| *f <= field).map(|x| x.1)
	}
}

// Classes are appended or replaced in place. TEX0 moves keep the model number.
fn visible_models(
	old: &[Arc<crate::scene::RamClass>],
	new: &[Arc<crate::scene::RamClass>],
	list: &[crate::scene::MobyRec],
) -> Vec<Arc<rac_formats::mobies::MobyClass>> {
	let stamp = |c: &Arc<crate::scene::RamClass>| (c.hdr, c.model);
	let slots = first_models(old.iter().map(stamp), new.iter().map(stamp), list.iter().filter(|m| m.alpha != 0).map(|m| m.class));
	slots.into_iter().flatten().map(|i| new[i].class.clone()).collect()
}

fn first_models(
	mut old: impl Iterator<Item = (u32, u32)>,
	new: impl Iterator<Item = (u32, u32)>,
	visible: impl Iterator<Item = u32> + Clone,
) -> [Option<usize>; 4] {
	let mut first = [(usize::MAX, None); 4];
	for (i, model) in new.enumerate() {
		if old.next() == Some(model) { continue }
		let Some(pos) = visible.clone().take(first[3].0).position(|unit| unit == model.0) else { continue };
		let at = first.partition_point(|&(n, _)| n < pos);
		first[at..].rotate_right(1);
		first[at] = (pos, Some(i));
	}
	first.map(|(_, i)| i)
}

#[test]
fn visible_units_skip_tex0_changes_and_follow_the_new_weapon() {
	let gun = 0x19_1ed0;
	let old = [(1, 0), (gun, 7)];
	let new = [(1, 0), (gun, 8), (2, 0), (3, 0), (4, 0), (5, 0), (6, 0), (7, 0)];
	let visible = [1, 6, 6, gun, 4, 2, 5, 3];
	assert_eq!(first_models(old.into_iter(), new.into_iter(), visible.into_iter()), [Some(6), Some(1), Some(4), Some(2)]);
	assert_eq!(first_models(old.into_iter(), old.into_iter(), visible.into_iter()), [None; 4]);
}

/// The game thread's side: one `field` call after every field.
pub struct Tracker {
	/// A new scene supersedes the old scene's start-of-field readiness.
	/// Only its own upload can make the very first overlay safe.
	arrived: Option<bool>,
	iso: String,
	addrs: Option<Addrs>,
	/// The last nonzero next-level word (the front end writes the level it loads; inside the level the word is 0).
	level: u32,
	/// The (level, core address) of the last load started, and the field before which it is not retried after a failure.
	tried: Option<(u32, u32)>,
	retry_at: u64,
	find_at: u64,
	loading: Arc<AtomicBool>,
	failed: Arc<AtomicBool>,
	/// [b72 X] The last failure was "the core in RAM is not this level's": nothing to retry until the level word or the core changes.
	stale: Arc<AtomicBool>,
	/// [R3W11] The terrain chunk (chunks.rs) the last load was started for (None: the level's chunks were not known then) and
	/// the one the last finished load decoded.
	asked: Option<usize>,
	loaded: Arc<AtomicUsize>,
	/// [b73 SH, R3-SHADOW-L9] The installed terrain block when it took only part of the game's colours (world.rs `Unlit`, set by
	/// the loader; `recolour`).
	unlit: Arc<std::sync::Mutex<Option<crate::world::Unlit>>>,
	/// [b73 SH] The chunk a crossing waits for and the field the wait began (`settled`).
	crossing: Option<(usize, u64)>,
	/// [R3W6] The moby reader (scene.rs).
	mobies: crate::scene::Reader,
	clearance: rac_engine::camera_obstacles::Clearance,
	/// [R3W16] The level's shadow pass (shadows.rs) and the field of the next search for it.
	shadow: Option<crate::shadows::ShadowAddrs>,
	shadow_at: u64,
	/// [R3] The hidden-tie reader (tie_hide.rs).
	tie_hide: crate::tie_hide::Reader,
	/// [b74 QA] The game's occlusion mask reader (tie_hide.rs `MaskReader`).
	occ_mask: crate::tie_hide::MaskReader,
	sky_turn: crate::sky_turn::Reader,
	tie_mats: crate::tie_move::Reader,
	tie_stand: crate::tie_stand::Reader,
	/// [b14 L2] The game's dynamic light slots (dynlights.rs).
	lights: crate::dynlights::Reader,
	particles: crate::fx_pool::Reader,
	weapons: crate::weapon_fx::Events,
}

/// Waits until RAM at `core` holds every fragment lit,
/// at most `CROSS_WAIT` fields (then the chunk is decoded with what is lit and `Tracker::recolour` decodes it again later); the old
/// chunk stays drawn meanwhile. A block not known yet (`world::chunk_ready` None) does not wait.
fn settled(wait: &mut Option<(usize, u64)>, level: usize, chunk: usize, field: u64, ram: &[u8], core: u32) -> bool {
	const CROSS_WAIT: u64 = 100;
	let Some((lit, total)) = crate::world::chunk_ready(level, chunk, ram, core) else { return true };
	let since = match *wait {
		Some((c, f)) if c == chunk && f <= field => f,
		_ => {
			*wait = Some((chunk, field));
			field
		}
	};
	let go = lit == total || field - since >= CROSS_WAIT;
	if go {
		*wait = None;
		if field > since {
			eprintln!("rac3: native: level {level} terrain chunk {chunk}: {lit} of {total} fragments lit by the game after {} fields", field - since);
		}
	}
	go
}

impl Tracker {
	pub fn new(iso: &str) -> Tracker {
		Tracker { arrived: None, iso: iso.to_string(), addrs: None, level: 0, tried: None, retry_at: 0, find_at: 0, loading: Arc::default(), failed: Arc::default(), stale: Arc::default(), asked: None, loaded: Arc::default(), unlit: Arc::default(), crossing: None, mobies: Default::default(), clearance: Default::default(), shadow: None, shadow_at: 0, tie_hide: Default::default(), occ_mask: Default::default(), sky_turn: Default::default(), tie_mats: Default::default(), tie_stand: Default::default(), lights: Default::default(), particles: Default::default(), weapons: Default::default() }
	}

	/// Sample before choosing this field's native models. Only a completed
	/// first upload may make a newly selected scene ready in the same field.
	pub fn track(&mut self, field: u64, ram: &[u8], gp: u32, sh: &Arc<Shared>) -> bool {
		let ready = sh.native_live.load(Ordering::Acquire);
		self.field(field, ram, gp, sh);
		self.arrived.unwrap_or(ready)
	}

	/// The game is held (held_field.rs): the picture of the next field is drawn from the camera that stands in `ram` now, not from the one kept for `field`.
	pub fn seen_from(&self, field: u64, ram: &[u8], sh: &Shared) {
		let Some(v) = self.addrs.as_ref().and_then(|a| View::read(ram, a)) else { return };
		if let Ok(mut s) = sh.native.lock() && let Some(k) = s.views.iter_mut().rev().find(|k| k.0 == field) {
			k.1 = v;
		}
	}

	/// During travel the level word changes before the previous camera and
	/// core disappear. Keep the retail flight until the loader releases it.
	fn camera(&mut self, field: u64, ram: &[u8], sh: &Shared) {
		let exiting = crate::omni_bind::exit(ram);
		if self.addrs.as_ref().is_some_and(|a| exiting || !a.valid(ram)) {
			self.addrs = None;
			if let Ok(mut s) = sh.native.lock() {
				s.bodies.reset();
				s.live = false;
				s.views.clear();
				s.near.clear();
				s.fog.clear();
				s.shadows.clear();
				crate::scene_draw::retire::history(&mut s);
				s.tie_history = Default::default();
				s.clear_lights();
			}
		}
		if !exiting && self.addrs.is_none() && field >= self.find_at {
			self.addrs = Addrs::find(ram);
			if let Some(a) = &self.addrs {
				eprintln!("rac3: native: camera block at {:#x} (field {field})", a.basis);
			} else {
				// [062 TRAVEL] Every 25 fields was up to half a second of the arrival; under the loading page the search disturbs nobody.
				self.find_at = field + if crate::orbit_passage::covered(field.saturating_sub(1)) { 4 } else { 25 };
			}
		}
	}

	/// [b76 SP] The level word names a playable level that is not the one in the renderer (the flight to it, a restore): its level
	/// image is read ahead on its own thread (formats `rc3::level::prefetch`), so the world decode at the arrival, which holds the
	/// game (`first_upload`), does not also read and unpack it. Once per named level; the result is what the decode reads itself.
	fn read_ahead(&mut self, field: u64, ram: &[u8], sh: &Shared) {
		static ASKED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
		let named = u32_at(ram, NEXT_LEVEL).filter(|&l| l != 0 && l < 64).or_else(|| u32_at(ram, crate::addrs::CUR_LEVEL).filter(|&l| l != 0 && l < 64));
		let Some(l) = named.filter(|&l| crate::planets::get(l).is_some()) else { return };
		self.depart(field, ram, l, sh);
		if self.tried.is_some_and(|k| k.0 == l) || ASKED.swap(l, Ordering::Relaxed) == l {
			return;
		}
		if rac_formats::rc3::level::prefetch(&self.iso, l as usize) && std::env::var_os("RAC3_LOG").is_some() {
			eprintln!("rac3: native: level {l} image read ahead from field {field}");
		}
	}

	pub(crate) fn hud_camera(&self) -> Option<(Addrs, u32, u32)> {
		if self.loading.load(Ordering::Acquire) || self.failed.load(Ordering::Acquire) { return None; }
		let (level, core) = self.tried?;
		(level == self.level).then_some((self.addrs?, level, core))
	}

	fn update_camera(&mut self, field: u64, ram: &[u8], sh: &Shared) {
		if let Some(l) = u32_at(ram, NEXT_LEVEL).filter(|&l| l != 0 && l < 64) {
			self.level = l;
		}
		self.camera(field, ram, sh);
		self.read_ahead(field, ram, sh);
		if let Some(far) = self.addrs.as_ref().and_then(|a| u32_at(ram, a.basis - crate::addrs::FAR_BELOW)) {
			rac_engine::gsfull::layer_tris::set_far_word(f32::from_bits(far));
		}
		rac_engine::gsfull::layer_tris::note_camera(field + crate::field_lag::view(), self.addrs.is_some());
	}

	/// `gp`: the game's gp register (the shadow pass keeps its words relative to it).
	fn field(&mut self, field: u64, ram: &[u8], gp: u32, sh: &Arc<Shared>) {
		self.arrived = None;
		let st = &sh.native;
		self.update_camera(field, ram, sh);
		let Some(a) = &self.addrs else { return };
		// Inside a level the front end's next-level word is 0: the running level's own word names it. It is the only source after
		// a quick load and after a trip from level to level [C: run tv1_01, Veldin -> Florana: the next-level word stayed 0 and the
		// world of level 1 was asked for with Florana's core]. The next-level word can also hold a value that is no level
		// (0x80 in the level 12 dump l12_2850; run qs2_02: after a quick load on Florana no level was named, so the native world
		// was never loaded and the window kept the PS2 picture) [C].
		if u32_at(ram, NEXT_LEVEL).is_none_or(|l| l == 0 || l >= 64) {
			if let Some(l) = u32_at(ram, crate::addrs::CUR_LEVEL).filter(|&l| l != 0 && l < 64) {
				if l != self.level {
					eprintln!("rac3: native: running level {l} (was {})", self.level);
				}
				self.level = l;
			}
		}
		let hid = self.tie_hide.read(ram, self.level as i32);
		let occ = self.occ_mask.read(ram, self.level as i32);
		if let Some(m) = occ.as_ref().filter(|_| std::env::var_os("RAC3_OCCLOG").is_some()) {
			crate::tie_hide::occ_log(field, self.tie_hide.records_now(ram), m);
		}
		let tints = crate::tie_tint::read(self.tie_hide.records_now(ram));
		let turns = self.sky_turn.read(ram, self.level);
		let mats =self.tie_mats.read(ram, self.level as i32, self.tie_hide.matrix_globals());
		let floors = self.tie_stand.read(ram, field, self.level as i32, mats.as_ref());
		let lights = self.lights.read(ram, self.level as i32);
		let mut stream = self.weapons.begin(ram, field, self.level as u32);
		let smoke = crate::fx_smoke::enabled();
		let bursts = if crate::fx_lights::burst_enabled() || smoke || crate::fire_puffs::enabled() || stream.is_some() {
			self.particles.read(ram, gp, a.core, field, smoke, stream.as_mut())
		} else {
			Default::default()
		};
		self.weapons.storm_field(ram, gp, stream.as_ref()); // g42
		self.weapons.finish(field, stream);
		if crate::fx_lights::log_on() && (!bursts.lights.is_empty() || !bursts.smoke.is_empty()) {
			eprintln!("rac3: pool {field}: {} burst points, {} smoke slots", bursts.lights.len(), bursts.smoke.len());
		}
		if let Some(mut v) = View::read(ram, a) {
			let mut reach = crate::tie_drop::scripted_near(ram, &v);
			if obstacles::scripted(self.level, &mut v, reach) { reach = 0.; }
			let eye = v.eye;
			if let Ok(mut s) = st.lock() {
				s.push(field, v);
				if s.near.back().is_some_and(|p| p.0 >= field) { s.near.clear(); }
				s.near.push_back((field, self.level as usize, reach));
				while s.near.len() > KEEP { s.near.pop_front(); }
				if s.fog.back().is_some_and(|p| p.0 >= field) { s.fog.clear(); }
				let was = s.fog.back().is_some_and(|p| p.0 < field && p.3);
				let cut = crate::omni_bind::cutscene(ram);
				let film = (cut || crate::live_fog::far_view(ram, field, eye, was)) && rac_engine::devtune::f32("film_air", 1.) > 0.5;
				s.fog.push_back((field, self.level as usize, crate::live_fog::read(ram, self.level, a.basis, film), film, cut));
				while s.fog.len() > KEEP { s.fog.pop_front(); }
				s.live = true;
				s.note_ties(field, hid);
				s.note_occ(field, occ);
				s.tie_history.push(field, self.level as i32, mats);
				s.tie_floors = floors;
				crate::tie_tint::note(&mut s.tie_tints, field, tints, KEEP);
				crate::sky_turn::note(&mut s.sky_turns, field, turns, KEEP);
				s.note_lights_for(self.level as i32, field, lights);
				if s.bursts.back().is_some_and(|(f, _)| *f >= field) { s.bursts.clear(); }
				s.bursts.push_back((field, Arc::new(bursts)));
				if s.bursts.len() > KEEP { s.bursts.pop_front(); }
			}
		}
		let Some(core) = a.core_base(ram).filter(|&c| c != 0) else { return };
		crate::water::lake_gate(self.level, core);
		let key = (self.level, core);
		if self.tried.is_some_and(|old| old != key) {
			if let Ok(mut s) = st.lock() {
				let old = self.invalidate(&mut s);
				drop(s);
				if let Some(old) = old {
					let _ = std::thread::Builder::new().name("rac3-retire".into()).spawn(move ||drop(old));
				}
			}
		}
		self.shadows(field, ram, gp, sh);
		let a = self.addrs.as_ref().unwrap();
		// [R3W6] The camera block changed on travel. Read the mobies in the new core.
		let basis = a.basis;
		self.read_mobies(field, ram, gp, basis, core, key, sh);
        self.request_world(field, ram, sh, core);
    }

	fn read_mobies(&mut self, field: u64, ram: &[u8], gp: u32, basis: u32, core: u32, key: (u32, u32), sh: &Shared) {
		let active = body64::enabled() && !field_owner::ending(sh);
		if active {
			let (generation, changed) = self.mobies.generation(key);
			let epoch = sh.native.lock().ok().and_then(|mut s| {
				if changed { s.bodies.reset(); }
				s.bodies.begin(key, generation)
			});
			self.mobies.producer.begin(epoch);
		} else if self.mobies.producer.started() {
			field_owner::stop(sh, false);
			self.mobies.producer.begin(None);
		}
		if let Some(mut list) = self.mobies.field(ram, basis, core, key) {
				if rac_engine::gsfull::gs::trace32(field) {
					for m in &list {
						let Some(id @ (0x1843 | 0x183a | 0x183c | 0x1195)) = crate::addrs_moby::class_id(ram, m.addr) else { continue };
						eprintln!("E32 moby f={field} rec={:08x} class={id:04x} hdr={:08x} unit={:08x} pos={:?} rows={:?} scale={} alpha={} add={} joints={:?}",
							m.addr,m.hdr,m.class,m.pos,m.rows,m.scale,m.alpha,m.additive,m.pose.as_ref().map(|p|&p[..p.len().min(2)]));
					}
				}
			let view = self.addrs.as_ref().and_then(|a| View::read(ram, a));
			let mut camera = None;
			if let Some(v) = view {
				crate::moby_fade::apply(ram, gp, key, &v, &mut list); // the game's distance fade (moby_fade.rs)
				camera = self.unobstructed(ram, field, &v, &mut list);
			}
			let list = Arc::new(list);
			if self.publish_mobies(field, sh, camera, &list) && active {
				self.mobies.offers(field, &list);
			}
		}
	}

	fn publish_mobies(&mut self, field: u64, sh: &Shared, camera: Option<[f32; 3]>, list: &Arc<Vec<crate::scene::MobyRec>>) -> bool {
		let step = cfg!(panic = "unwind") && rac_engine::devtune::f32("form_step", 0.) > 0.5;
		let mut incoming = Vec::new();
		let mut regular = Vec::new();
		let mut published = false;
		if let Ok(mut s) = sh.native.lock() {
			if let (Some(eye), Some((n, drawn))) = (camera, s.views.back_mut()) {
				if *n == field { drawn.eye = eye; }
			}
			if self.mobies.producer.uncertain() {
				s.bodies.uncertain(field);
			}
			if s.moby_level != self.mobies.level {
				s.mobies.clear();
				s.residual.clear();
				s.moby_level = self.mobies.level;
				s.moby_classes.clear(); // [P89 SWITCH] the old level's guns
				s.moby_before.clear();
			}
			// [R3W7] A re-decoded class (TEX0 words moved) replaces its entry in place: compare the entries, not only the count.
			if s.moby_classes.len() != self.mobies.classes.len() || s.moby_classes.iter().zip(&self.mobies.classes).any(|(a, b)| !Arc::ptr_eq(a, b)) {
				// [P89 SWITCH] Other contents under the same header count from this field on.
				let old: Vec<_> = s.moby_classes.iter().zip(&self.mobies.classes).filter(|(a, b)| a.hdr == b.hdr && a.model != b.model).map(|(a, _)| (field, a.clone())).collect();
				s.moby_before.extend(old);
				let view = s.fog.back().filter(|p| p.0 == field);
				if view.is_some_and(|p| p.3) && shot::on() {
					incoming = crate::first_picture::incoming(&s.moby_classes, &self.mobies.classes);
				} else if view.is_some_and(|p| !p.3 && !p.4) && step {
					regular = visible_models(&s.moby_classes, &self.mobies.classes, list);
				}
				s.moby_classes = self.mobies.classes.clone();
			}
			s.moby_before.retain(|b| field.saturating_sub(b.0) < KEEP as u64);
			s.mobies.push_back((field, list.clone()));
			published = true;
			if !self.mobies.residual.is_empty() {
				s.residual.push_back((field, Arc::new(std::mem::take(&mut self.mobies.residual))));
			}
			while s.residual.front().is_some_and(|(f, _)| field.saturating_sub(*f) >= KEEP as u64) {
				s.residual.pop_front();
			}
			while s.mobies.len() > KEEP {
				s.mobies.pop_front();
			}
		}
		images::offer(&self.mobies.classes, &incoming);
		images::offer(&self.mobies.classes, &regular);
		shot::want(incoming);
		if !regular.is_empty() { shot::want_regular(field, regular); }
		published
	}

    /// A restored save already has a camera. Complete the existing first-upload
    /// handshake before the EE paints field one. Do not advance actors or FX.
    pub(crate) fn prime_hud(&mut self, ram:&[u8], sh:&Arc<Shared>) {
        let Some(level)=u32_at(ram,crate::addrs::CUR_LEVEL).filter(|l| (1..64).contains(l)) else {return};
        if u32_at(ram,NEXT_LEVEL).is_some_and(|l| l>0 && l<64 && l!=level)
            || u32_at(ram,0x1d4b48)!=Some(5) || u32_at(ram,0x1d4b4c)!=Some(0)
            || crate::omni_bind::exit(ram) || crate::omni_bind::cutscene(ram) {return;}
        let Some(camera)=Addrs::find(ram) else {return};
        let Some(core)=camera.core_base(ram).filter(|&v| v!=0) else {return};
        let Some(view)=View::read(ram,&camera) else {return};
        self.level=level;
        self.addrs=Some(camera);
        if let Ok(mut state)=sh.native.lock() {
            state.push(rac_engine::serve::run_base(),view);
            state.live=true;
        }
        let field = rac_engine::serve::run_base();
        if body64::enabled() && !field_owner::ending(sh) {
            let key = (level, core);
            let epoch = sh.native.lock().ok().and_then(|mut s| s.bodies.begin(key, self.mobies.generation(key).0));
            self.mobies.producer.begin(epoch);
            self.mobies.producer.load(ram, camera.basis, key, field);
        }
        self.request_world(field,ram,sh,core);
    }

    fn request_world(&mut self,field:u64,ram:&[u8],sh:&Arc<Shared>,core:u32) {
        let st=&sh.native;
        let key=(self.level,core);
        let Some(a)=self.addrs else {return};
		if self.failed.swap(false, Ordering::Relaxed) {
			// A level whose core is not in RAM waits for another (level, core) key (the invalidate above clears `tried`).
			self.retry_at = if self.stale.swap(false, Ordering::Relaxed) { 0 } else { field + 250 };
		}
		let again = self.tried == Some(key) && self.retry_at != 0 && field >= self.retry_at && !self.loading.load(Ordering::Acquire);
		// [R3W11] The game streamed another terrain chunk over the core's head (chunks.rs): the same level's world is decoded
		// again with that chunk. Asked once per chunk (a chunk that does not decode falls back to chunk 0 and is not retried).
		let sig = crate::chunks::ram_sig(ram, core);
		let want = crate::chunks::index(self.level as usize, sig);
		let moved = self.tried == Some(key) && !again && want.is_some_and(|k| Some(k) != self.asked && k != self.loaded.load(Ordering::Relaxed));
		let moved = moved && settled(&mut self.crossing, self.level as usize, want.unwrap_or(0), field, ram, core);
		// [b73 SH, R3-SHADOW-L9] The installed chunk was decoded while the game had lit only part of it: decoded again (the chunk
		// crossing path) once the game has lit it.
		let moved = moved || (self.tried == Some(key) && !again && self.recolour(field, ram, core));
		if (self.tried != Some(key) || again || moved) && self.level != 0 && !self.loading.load(Ordering::Acquire) {
			self.tried = Some(key);
			self.retry_at = 0;
			if moved { shot::cancel_regular(); }
			self.asked = want;
			self.loading.store(true, Ordering::Relaxed);
			let renderer = if moved {
				eprintln!("rac3: native: level {} terrain chunk {} resident (field {field})", self.level, want.unwrap_or(0));
				None
			} else {
				self.arrived = Some(false);
				st.lock().ok().map(|mut s| {
					if again { s.bodies.reset(); }
					s.resident = Some(key);
					s.world_ok = false;
					s.renderer.clone()
				})
			};
			// Never stall streaming, retries, F1, or paired comparison runs.
			if let Some(r) = renderer.filter(|_| !again && picture() == Picture::Native && !first_upload::cancelled(sh) && View::read(ram, &a).is_some()) {
				let done = r.wait(sh, self.level, field, |ticket| {
					self.spawn(key, ram.to_vec(), sh.clone(), sig, false, Some(ticket));
				});
				self.arrived = Some(done);
			} else {
				self.spawn(key, ram.to_vec(), sh.clone(), sig, moved, None);
			}
		}
	}

	/// [b73 SH, R3-SHADOW-L9] Whether to decode the installed terrain chunk again: it took only part of the game's colours (the
	/// game streams a chunk in and lights it some fields after its head arrives, when the crossing asks for it), and RAM at the core
	/// base `core` holds that block with every fragment lit now, or with more lit than at the load and no change for 120 fields.
	/// Checked every 8th field while such a block is installed; dropped when another block is at the core base or after 1800 fields
	/// without a change. R&C1's formula colours of the rest are dark green on level 9's sand, with the fragments' straight seams.
	fn recolour(&self, field: u64, ram: &[u8], core: u32) -> bool {
		if field % 8 != 0 || self.loading.load(Ordering::Acquire) {
			return false;
		}
		let Ok(mut u) = self.unlit.lock() else { return false };
		let Some(p) = u.as_mut() else { return false };
		let img = ram.get((core & 0x01ff_ffff) as usize..).unwrap_or_default();
		if crate::chunks::ram_sig(ram, core).is_none_or(|s| p.block.get(..0x50).and_then(rac_formats::rc2::level::chunk_sig) != Some(s)) {
			*u = None;
			return false;
		}
		let (lit, total) = rac_formats::terrain::terrain_game_ready(&p.block, img);
		if p.seen.is_none_or(|(n, f)| n != lit || f > field) {
			p.seen = Some((lit, field));
		}
		let still = field - p.seen.map_or(field, |s| s.1);
		let ask = lit > p.lit && (lit == total || still >= 120);
		if ask {
			eprintln!("rac3: native: level {} terrain chunk {}: {lit} of {total} fragments lit by the game now ({} at the load): decoded again (field {field})", self.level, p.chunk, p.lit);
		}
		if ask || still >= 1800 {
			*u = None;
		}
		ask
	}

	/// [R3W16] This field's shadow casters for the window (an empty entry while the game builds none).
	fn shadows(&mut self, field: u64, ram: &[u8], gp: u32, sh: &Shared) {
		if self.shadow.is_some_and(|s| !s.valid(ram)) {
			self.shadow = None;
		}
		if self.shadow.is_none() && field >= self.shadow_at {
			self.shadow = crate::shadows::ShadowAddrs::find(ram);
			self.shadow_at = field + 100;
			if let Some(s) = &self.shadow {
				eprintln!("rac3: native: shadow pass at {:#x}, casters {:#x} (field {field})", s.at, s.list);
			}
		}
		let now = self.shadow.map(|s| s.read(ram, gp)).unwrap_or_default();
		if let Ok(mut s) = sh.native.lock() {
			if now.0.is_empty() && s.shadows.back().is_none_or(|b| b.1 .0.is_empty()) {
				return;
			}
			s.shadows.push_back((field, Arc::new(now)));
			while s.shadows.len() > KEEP {
				s.shadows.pop_front();
			}
		}
	}

	/// A valid camera block this field (game.rs: only then the GS picture may leave the world to the native renderer).
	pub fn live(&self) -> bool {
		self.addrs.is_some()
	}

	pub(crate) fn lash_descriptors(&self, field: u64) -> Option<(u32, u32)> {
		self.weapons.lash_descriptors(field)
	}

	/// `sig`: the terrain chunk resident in `ram`; `moved`: the level is in the renderer already, only its chunk changed.
	fn spawn(&self, (level, core): (u32, u32), ram: Vec<u8>, sh: Arc<Shared>, sig: Option<crate::chunks::Sig>, moved: bool, upload: Option<arrival::Upload>) {
		let (iso, loading, failed, loaded, stale) = (self.iso.clone(), self.loading.clone(), self.failed.clone(), self.loaded.clone(), self.stale.clone());
		let unlit = self.unlit.clone();
		eprintln!("rac3: native: loading level {level} (core {core:#x})");
		let worker = rac_engine::viewer::bgpool::spawn("rac3-world", 64 << 20, move || {
            struct OnUnwind<'a>(&'a AtomicBool, &'a AtomicBool);
            impl Drop for OnUnwind<'_> {
                fn drop(&mut self) {
                    if std::thread::panicking() {
                        self.1.store(true, Ordering::Relaxed);
                        self.0.store(false, Ordering::Release);
                    }
                }
            }
            let _retry = crate::shared::review_waits().then(|| OnUnwind(&loading, &failed));
			let _level = rac_engine::vram_stores::Loading::begin();
			let _names = rac_engine::serve::on().then(rac_engine::serve::names::Load::begin);
			let st = &sh.native;
			let t = std::time::Instant::now();
			match World::load(&iso, level as usize, Some((&ram, core)), sig) {
				Ok(mut w) => {
					if let Ok(mut u) = unlit.lock() {
						*u = w.unlit.take();
					}
					// [b19 V] The tie colours the game holds in RAM now, so the first picture is not lit at full brightness.
					let ties = &mut w.ties;
					let seeded = if crate::scenery::view().is_none(){w.tie_cols.seed(ties, &ram)}else{0};
					eprintln!("rac3: native: level {level}: {seeded} ties take the game's colours from RAM at load");
					eprintln!("rac3: native: level {level} chunk {}: {} terrain meshes, {} shrubs, {} ties, {} textures in {:.2} s", w.chunk, w.terrain.len(), w.shrubs.len(), w.ties.len(), w.textures.len(), t.elapsed().as_secs_f64());
					let Ok(mut ctx) = scene_load::take_context(&sh, (level,core), upload.is_some()) else {
						loading.store(false, Ordering::Release);
						return;
					};
					// [P89] The light data is made in there too: from here on the arrival waits without its 5 s limit, or the game plays on unseen
					// It still ends on a failure, quit and F1.
					if let Some(u) = &upload { u.installing(); }
					let mut ready = scene_load::Ready::prepare(w,ctx.as_mut(),moved,
						|| st.lock().map_or(true,|s|scene_load::wanted(s.resident,(level,core))) && !sh.quit.load(Ordering::Relaxed));
					if let Ok(mut s) = st.lock() {
						// A failed or superseded job must not consume the next upload context.
						if s.scene_ctx.is_none() { s.scene_ctx = ctx; }
						if !scene_load::wanted(s.resident,(level,core)) || sh.quit.load(Ordering::Relaxed) {
							loading.store(false,Ordering::Release);
							return;
						}
						let w = &mut ready.world;
						loaded.store(w.chunk, Ordering::Relaxed);
						// Another chunk of the level in the renderer: the running tie colour capture and its colours stay.
						if moved && s.world_ok && s.world.is_none() {
							s.tie_redo = true;
						} else {
							s.tie_cols = std::mem::take(&mut w.tie_cols);
							s.tie_hide = crate::tie_hide::TieHide::new(s.tie_cols.placed());
							s.tie_start = crate::scenery::view().is_none();
							s.tie_redo = false;
						}
						s.tie_move = std::mem::take(&mut w.tie_move);
						ready.streamed = s.tie_redo;
						s.world = Some(ready);
						s.upload = upload;
					}
				}
				Err(e) => {
					eprintln!("rac3: native: level {level}: {e}");
					// No scene comes: what was begun on the way would wait for one. (The core of the map is not there yet: asked again in a moment.)
					if e.ends_with("is not this level's") { stale.store(true, Ordering::Relaxed); } else { rac_engine::viewer::gpu::studio_ahead::clear(); }
					failed.store(true, Ordering::Relaxed);
				}
			}
			loading.store(false, Ordering::Release);
		});
		if let Err(e) = worker {
			eprintln!("rac3: native: world worker: {e}");
			self.failed.store(true, Ordering::Relaxed);
			self.loading.store(false, Ordering::Relaxed);
		}
	}
}

/// [R3T] The window's side of the tie colours, once per redraw after the world is taken: starts the level's capture when the
/// engine has its ties, then writes the colours the game sent since the last call (`TieCols::apply`). Nothing while a newly
/// loaded world still waits to be taken (its tie indices are not the engine's yet). `field` = the game field the picture shows;
/// `hold` = that picture is a frozen screen (the vendor, the pause menu): the world behind it is the one the game froze, so the
/// ties it hides while the menu is up (level 7's vendor: 996 of 1478) stay as they were [C: state l7_5140, runs b12_7cn / b12_7ct].
pub fn tie_frame(g: &mut rac_engine::viewer::Gpu, sh: &Shared, field: u64, hold: bool, cut: &mut bool) {
	let Ok(mut s) = sh.native.lock() else { return };
	g.tie_near = s.near.iter().rev().find(|p| p.0 <= field)
		.filter(|p| s.live && p.1 == g.level && field - p.0 < KEEP as u64).map_or(0.0, |p| p.2);
	let fog = s.fog.iter().rev().find(|p| p.0 <= field).filter(|p| s.live && p.1 == g.level && field - p.0 < KEEP as u64);
	(g.fog_live, g.fog_film) = fog.map_or((None, false), |p| (p.2, p.3));
	*cut = fog.is_some_and(|p| p.4);
	if s.world.is_some() {
		return;
	}
	if std::mem::take(&mut s.tie_start) {
		s.tie_cols.start();
		eprintln!("rac3: native: tie colour capture on ({} tie records)", s.tie_cols.records());
		// [b24 V3] The colours `seed` wrote into the ties at load reach the drawn vertices only through `set_tie_colours`: the scene
		// build keeps them in its colour table but the tie vertices start from the mesh's own (neutral) colours, and `apply` sends a
		// record only when the capture's words differ from the seed, so every record the game kept lit the same stayed at full
		// texture brightness (level 36: 22 of 37 drawn ties, the brown walls; runs v3d_l36_log2 / red2). Send them all once here.
		s.tie_cols.reapply(g);
	}
	if std::mem::take(&mut s.tie_redo) {
		s.tie_cols.reapply(g);
		s.tie_hide.reset();
	}
	s.tie_cols.apply(g);
	if !hold {
		let mats = s.tie_history.at(field, crate::smooth::fraction());
		s.tie_move.apply(g, mats.as_ref());
		let floors = s.tie_floors.clone();
		s.tie_move.stand(g, &floors);
		crate::sea_air::show(&s, field);
		crate::sky_turn::show(&s.sky_turns, g, field);
		let tints = s.tie_tints.iter().rev().find(|x| x.0 <= field).or(s.tie_tints.front()).map(|x| x.1.clone());
		let s = &mut *s;
		s.tie_tint.apply(g, tints.as_ref(), |rec| s.tie_hide.engine(rec));
	}
	let field = field.saturating_sub(crate::smooth::near_back());
	let (was, hid) = (s.tie_hide.hidden(), s.ties_at(field).filter(|_| !hold));
	s.tie_hide.apply(g, hid.as_ref());
	if !hold {
		// [b74 QA, G1] The game's occlusion mask of the drawn field for the engine's tie test (`set_clip_view` after this takes it
		// as the forced mask; formats `Occlusion::with_retail_mask`). The mask is per 4 m camera cell: while the drawn eye (the last
		// redraw's, `view_cull`) is in another cell than the game's eye of that field (a free / PC camera, a crossing mid
		// smoothing) the hidden-by-design mask stays, which shows every tie the game's could.
		let cell = |e: [f32; 3]| e.map(|v| (v * 0.25).floor() as i32);
		let same = |v: View| rac_engine::view_cull::eye().is_none_or(|e| cell(e) == cell(v.eye));
		let mask = s.occ_at(field).filter(|_| s.view_at(field).is_some_and(same));
		rac_engine::viewer::gpu::prop_clip::OCC_MASK.lock().map(|mut m| *m = mask).ok();
	}
	// [b14 L2] The game's dynamic lights (dynlights.rs) relight the terrain and shrubs as on the PS2 (R&C1's LightTfrags); the ties
	// keep the game's own colours (tiecol.rs), which already hold them. A frozen screen keeps the lights it froze with.
	if !hold {
		// [b15 P] Its own table: `Gpu.table` would also tint every moby / debris piece near a shot (b14 review M1: the Rift Inducer
		// painted Ratchet's head pink, which the PS2 picture does not show) [C: runs t14_riftn / p15_rn13 / t14_riftg, field 107].
		s.world_table = crate::dynlights::serials(&s.world_table, &s.lights_at(field));
		let table = s.world_table;
		g.relight_world_with(&table, None, false);
	}
	if s.tie_hide.hidden() != was && std::env::var_os("RAC3_LOG").is_some() {
		eprintln!("rac3: native: ties hidden by the game: {} (was {was})", s.tie_hide.hidden());
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn travel_does_not_bind_the_next_planet_to_the_previous_core() {
		use crate::addrs::{CAM_BASIS_VELDIN as BASIS, CORE_BASE, HALF_BELOW, PROJ_BELOW};
		let mut ram = vec![0; 0x20_0000];
		let put = |ram: &mut [u8], at: u32, word: u32| ram[at as usize..at as usize + 4].copy_from_slice(&word.to_le_bytes());
		for offset in [0, 0x14, 0x28] {
			put(&mut ram, BASIS + offset, 1f32.to_bits());
		}
		put(&mut ram, BASIS + 0x3c, 1024f32.to_bits());
		put(&mut ram, BASIS - HALF_BELOW, 256f32.to_bits());
		put(&mut ram, BASIS - HALF_BELOW + 4, 224f32.to_bits());
		put(&mut ram, BASIS - PROJ_BELOW, 12f32.to_bits());
		put(&mut ram, BASIS - PROJ_BELOW + 0x14, 12f32.to_bits());
		for (address, value) in [(CORE_BASE - 0x10, 0x522000), (CORE_BASE, 0x922000), (CORE_BASE + 0x54, 0x1f0c000)] {
			put(&mut ram, address, value);
			put(&mut ram, address + 4, value);
		}
		put(&mut ram, CORE_BASE - 4, 0x822000);
		let sh = Shared::default();
		let mut tracker = Tracker::new("");
		tracker.camera(100, &ram, &sh);
		let a = tracker.addrs.unwrap();
		assert_eq!(a.core_base(&ram), Some(0x922000));
		{
			let mut s = sh.native.lock().unwrap();
			s.live = true;
			s.push(100, View::read(&ram, &a).unwrap());
		}
		// The exit flag and destination are already set. The old basis
		// still passes the camera and heap shape checks for several fields.
		put(&mut ram, crate::addrs::CUR_LEVEL, 2);
		put(&mut ram, crate::omni_bind::RAC3.exit_word, 1);
		assert!(a.valid(&ram));
		tracker.camera(101, &ram, &sh);
		tracker.camera(119, &ram, &sh);
		assert!(!tracker.live());
		assert!(!sh.native.lock().unwrap().live);
		assert!(sh.native.lock().unwrap().views.is_empty());
		for offset in [0, 4] {
			put(&mut ram, CORE_BASE + offset, 0x8f3000);
		}
		put(&mut ram, crate::omni_bind::RAC3.exit_word, 0);
		tracker.camera(120, &ram, &sh);
		assert_eq!(tracker.addrs.unwrap().core_base(&ram), Some(0x8f3000));
	}

	#[test]
	fn weapon_swaps_follow_the_actual_sample_including_the_oldest_fallback() {
		use field_owner::cases::class;
		let mut s = NativeState::default();
		let gun = 0x19_1ed0;
		let a = Arc::new(class(gun, 1));
		let b = Arc::new(class(gun, 2));
		let c = Arc::new(class(gun, 3));
		s.moby_before = vec![(9, a.clone()), (12, b.clone())];
		s.moby_classes.push(c.clone());
		for f in [7, 11, 13] { s.mobies.push_back((f, Arc::new(vec![]))); }
		for (wanted, selected) in [(0, a.clone()), (10, a), (12, b), (13, c)] {
			let (_, classes, _) = s.mobies_at(wanted).unwrap();
			assert!(Arc::ptr_eq(&classes[0], &selected));
		}
	}

	#[test]
	fn picture_env_wins_else_the_row() {
		assert_eq!(picture_from(None, true), Picture::Native);
		assert_eq!(picture_from(None, false), Picture::Gs);
		assert_eq!(picture_from(Some("gs"), true), Picture::Gs);
		assert_eq!(picture_from(Some("compare"), false), Picture::Compare);
		assert_eq!(picture_from(Some("native"), false), Picture::Native);
	}

	#[test]
	fn picture_names() {
		assert_eq!(picture_of(None), Picture::Gs);
		assert_eq!(picture_of(Some("Native")), Picture::Native);
		assert_eq!(picture_of(Some("compare")), Picture::Compare);
		assert_eq!(picture_of(Some("x")), Picture::Gs);
	}

	#[test]
	fn the_tie_flags_are_kept_by_the_field_they_changed_in() {
		let mut s = NativeState::default();
		assert!(s.ties_at(5).is_none());
		let (a, b) = (Arc::new(vec![false, false]), Arc::new(vec![true, false]));
		s.note_ties(10, Some(a.clone()));
		s.note_ties(11, Some(a.clone()));
		s.note_ties(12, Some(b.clone()));
		assert_eq!(s.tie_flags.len(), 2);
		assert!(Arc::ptr_eq(&s.ties_at(11).unwrap(), &a));
		assert!(Arc::ptr_eq(&s.ties_at(12).unwrap(), &b));
		assert!(Arc::ptr_eq(&s.ties_at(99).unwrap(), &b));
		// A picture older than the oldest set (a state start): the oldest one.
		assert!(Arc::ptr_eq(&s.ties_at(3).unwrap(), &a));
		s.note_ties(13, None);
		assert!(s.ties_at(13).is_none());
	}

	#[test]
	fn view_at_takes_the_field_or_the_one_before() {
		let v = |x: f32| View { eye: [x, 0.0, 0.0], basis: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], fx: 400.0, fy: 400.0, half: [256.0, 224.0] };
		let mut s = NativeState::default();
		for f in 0..40 {
			s.push(f, v(f as f32));
		}
		assert_eq!(s.views.len(), KEEP);
		assert_eq!(s.view_at(30).unwrap().eye[0], 30.0);
		assert_eq!(s.view_at(100).unwrap().eye[0], 39.0);
		assert!(s.view_at(2).is_none());
	}

	/// [b15 P] The light history belongs to one level: a level change (or the views being dropped) clears it, so the new terrain is
	/// not relit around the old level's last light.
	#[test]
	fn the_light_history_is_cleared_with_the_level() {
		use rac_engine::dynlight::{PointLight, LIGHT_SLOTS};
		let mut t: crate::dynlights::Table = [None; LIGHT_SLOTS];
		t[0] = Some(PointLight { pos: [1.0, 2.0, 3.0], radius: 5.0, rgb: [1.0; 3], intensity: 0.0 });
		let mut s = NativeState::default();
		s.note_lights_for(1, 10, t);
		assert!(s.lights_at(9).iter().all(Option::is_none), "an earlier picture cannot see the next flash");
		assert!(s.lights_at(10)[0].is_some());
		s.note_lights_for(1, 11, t);
		assert_eq!(s.lights.len(), 1);
		// Level 2: the old light is gone before the new level's first table (all free) is seen.
		s.note_lights_for(2, 12, [None; LIGHT_SLOTS]);
		assert!(s.lights.is_empty() && s.lights_at(12)[0].is_none());
		s.note_lights_for(2, 13, t);
		s.clear_lights();
		assert!(s.lights_at(14)[0].is_none());
	}
}

impl Tracker {
	// On X -> Y -> X while X is still loading, the old X must stay invalid
	// until a fresh request is issued. Only the game thread starts a request.
	fn invalidate(&mut self, s: &mut NativeState) -> Option<scene_load::Ready> {
		s.bodies.reset();
		self.tried = None;
		self.asked = None;
		self.retry_at = 0;
		s.resident = None;
		s.shadows.clear();
		crate::scene_draw::retire::history(s);
		self.shadow = None;
		self.shadow_at = 0;
		s.world_ok = false;
		s.upload.take();
		s.world.take()
	}
}
