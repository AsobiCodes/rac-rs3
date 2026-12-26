//! [PC] TEST ONLY: the same map again without loading it. The scene and its light data that stand in the renderer stay for the next save when that
//! save lies on the same map, holds the same terrain (chunk and the game's own light in it) and no `RAC_TUNE` name read during a load changed.
//! The level file is decoded all the same (0.6 s): the comparison is made with what this save really holds. Nothing here runs without the server.
use crate::world::World;
use rac_engine::viewer::Gpu;
use std::hash::Hasher;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Key {
	level: usize,
	chunk: usize,
	hash: u64,
}

/// What stands in the renderer and the `RAC_TUNE` it was loaded with.
static STANDS: Mutex<Option<(Key, String)>> = Mutex::new(None);
/// The run that begins may take it over.
static MAY: AtomicBool = AtomicBool::new(false);
/// The loader found another content: the window lets the old level go first (both together do not fit beside the player's game).
static LEAVE: AtomicBool = AtomicBool::new(false);

fn stands() -> std::sync::MutexGuard<'static, Option<(Key, String)>> {
	STANDS.lock().unwrap_or_else(|e| e.into_inner())
}

fn tune() -> String {
	std::env::var("RAC_TUNE").unwrap_or_default()
}

/// The options the standing scene was loaded with, and whether the order wants the packet's geometry kept (RAC_PICK): both need a load.
static LOADED: Mutex<String> = Mutex::new(String::new());
pub(super) fn other_load(o: &rac_engine::serve::Order) -> bool {
	let now = format!("{:?}{}", o.options, o.switch("RAC_PICK").unwrap_or(""));
	let mut was = LOADED.lock().unwrap_or_else(|e| e.into_inner());
	let other = *was != now || o.switch("RAC_PICK").is_some();
	*was = now;
	other
}

/// Before a run of a save on `level` (its switches are set). True: the window keeps the level for now.
pub(super) fn offer(level: Option<usize>) -> bool {
	let may = stands().as_ref().is_some_and(|(k, t)| {
		let other = rac_engine::serve::names::load_differs(t, &tune());
		if Some(k.level) == level && !other.is_empty() { eprintln!("serve: the level is loaded again: RAC_TUNE {} is read during a load", other.join(",")); }
		Some(k.level) == level && other.is_empty()
	});
	LEAVE.store(false, Ordering::Release);
	MAY.store(may, Ordering::Release);
	may
}

/// The renderer is made again: nothing can stay.
pub(super) fn no() {
	MAY.store(false, Ordering::Release);
}

pub(crate) fn key(w: &World) -> Option<Key> {
	if !rac_engine::serve::on() { return None; }
	let mut h = std::collections::hash_map::DefaultHasher::new();
	let mut floats = |v: &[f32]| for x in v { h.write_u32(x.to_bits()) };
	for m in &w.terrain {
		m.positions.iter().for_each(|p| floats(p));
		m.colours.iter().for_each(|c| floats(c));
		if let Some(l) = &m.lit { l.raw.iter().for_each(|c| floats(c)); }
	}
	h.write_usize(w.terrain.len());
	h.write_usize(w.ties.len());
	h.write_usize(w.shrubs.len());
	Some(Key { level: w.level, chunk: w.chunk, hash: h.finish() })
}

/// On the loader: does the standing scene hold just this? If not, the old level is off the card when this returns.
pub(crate) fn same(k: Option<&Key>) -> bool {
	let Some(k) = k else { return false };
	if !MAY.swap(false, Ordering::AcqRel) { return false; }
	let old = stands().as_ref().map(|s| s.0.clone());
	if old.as_ref() == Some(k) {
		eprintln!("serve: level {} stays in the renderer (chunk {}, same terrain)", k.level, k.chunk);
		return true;
	}
	eprintln!("serve: level {} is built again: {old:?} stands, the save holds {k:?}", k.level);
	LEAVE.store(true, Ordering::Release);
	let t = Instant::now();
	while LEAVE.load(Ordering::Acquire) && t.elapsed() < Duration::from_secs(10) { std::thread::sleep(Duration::from_millis(5)); }
	false
}

/// The window, once a redraw before it takes a new world.
pub(crate) fn step(g: &mut Gpu) {
	if LEAVE.load(Ordering::Acquire) {
		g.leave_level();
		gone();
		LEAVE.store(false, Ordering::Release);
	}
}

pub(crate) fn gone() {
	*stands() = None;
}

pub(crate) fn any() -> bool {
	stands().is_some()
}

pub(crate) fn installed(k: Option<Key>) {
	if let Some(k) = k { *stands() = Some((k, tune())); }
}

/// The standing scene as a freshly built one: every tie shown, at its file place, in the colours this save holds.
pub(crate) fn as_built(g: &mut Gpu, w: &World) {
	g.forget_run_textures(crate::scene_draw::RAM_GROUP << 16); // GS textures, wardrobes, bodies' own pages: numbered anew by each run
	for (at, t) in w.ties.iter().enumerate() {
		g.hide_tie(at, false);
		g.move_tie(at, None);
		g.set_tie_colours(at, &t.cols);
	}
}
