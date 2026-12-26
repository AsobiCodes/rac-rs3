//! [PC] [062 TRAVEL] The light data of a map made while the game still travels to it (3 to 4 s that began only when it had arrived). It needs neither
//! the scene nor the game's memory, only the card: the old map leaves it first (`STUDIO_IN` = 0). One map at a time. A map that is not wanted any
//! more ends its thread at the next look and nothing of it stays; `clear` waits for that, so two of them are never on the card together.
//! `RAC_TUNE travel_ahead=0` = the light data is made after the scene, as before.
use super::scene_ctx::{ReadyStudio, STUDIO_IN};
use super::SceneCtx;
use crate::viewer::own_shape::travel as shape;
use std::cell::Cell;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

struct Job {
	turn: u64,
	level: usize,
	chunk: usize,
	thread: JoinHandle<Option<ReadyStudio>>,
}
static JOB: Mutex<Option<Job>> = Mutex::new(None);
/// The job that is wanted; one with another number stops.
static TURN: AtomicU64 = AtomicU64::new(0);
/// The job whose scene is on the card already.
static SCENE: Mutex<u64> = Mutex::new(0);
static SCENE_IN: Condvar = Condvar::new();
thread_local!(static MINE: Cell<u64> = const { Cell::new(0) });

fn job() -> MutexGuard<'static, Option<Job>> {
	JOB.lock().unwrap_or_else(|e| e.into_inner())
}
pub fn on() -> bool {
	crate::devtune::f32("travel_ahead", 1.) > 0.5
}
fn stale(turn: u64) -> bool {
	TURN.load(Ordering::Acquire) != turn
}
/// On a thread of this file whose map is not wanted any more.
pub(in crate::viewer) fn gone() -> bool {
	let m = MINE.get();
	m != 0 && stale(m)
}

/// The turn of this thread, for a helper of it (`wait_for_shape`); 0 = no thread of this file.
pub(in crate::viewer) fn mine() -> u64 { MINE.get() }
/// The light data of a map with the disc's own shape is at the first place that needs it.
pub(in crate::viewer) fn wait_for_shape(turn: u64, level: usize) {
	if turn == 0 { return; }
	shape::wait(level, || stale(turn) || *SCENE.lock().unwrap_or_else(|e| e.into_inner()) == turn);
}

/// The level whose own file was read on the way (+ 1).
static READ: AtomicU64 = AtomicU64::new(0);
/// The game's thread for the level file holds this: dropped = what the packet needs of that file is there, or never will be.
pub struct Read(pub usize);
impl Drop for Read {
	fn drop(&mut self) {
		READ.store(self.0 as u64 + 1, Ordering::Release);
	}
}
/// On a thread of this file: the packet is there; waits (a moment, seldom) for what the game reads of the level's own file.
pub(in crate::viewer) fn wait_for_file(level: usize) {
	let (turn, t) = (MINE.get(), Instant::now());
	while turn != 0 && !stale(turn) && READ.load(Ordering::Acquire) != level as u64 + 1 && t.elapsed() < Duration::from_secs(3) {
		std::thread::sleep(Duration::from_millis(2));
	}
}

impl SceneCtx {
	/// The game is on its way to `level`: begins its light data on a thread of its own. The host has to let the old map go (`Gpu::leave_level`).
	/// `chunk`: the terrain chunk the game will have there; a wrong one costs the work, the loader then makes the right one.
	pub fn studio_ahead(&self, level: usize, chunk: usize) {
		// The disc's own shape comes from the scene, which is not there yet: own_shape/travel.rs.
		let shape = crate::viewer::own_shape::area(level).is_none() || crate::devtune::f32("travel_shape", 1.) > 0.5;
		if !on() || !shape || !crate::viewer::studio::active(level) {
			// Whatever is under way is for another map: it stops, the loader waits for its end (`keep`).
			TURN.fetch_add(1, Ordering::AcqRel);
			wake();
			return;
		}
		let mut slot = job();
		if slot.as_ref().is_some_and(|j| j.level == level && !stale(j.turn)) { return; }
		let old = slot.take();
		let turn = TURN.fetch_add(1, Ordering::AcqRel) + 1;
		READ.store(0, Ordering::Release);
		wake();
		let mark = shape::mark();
		let (d, q, charts) = (self.device.clone(), self.queue.sync().clone(), self.charts.clone());
		let run = move || {
			MINE.set(turn);
			if let Some(o) = old { drop(o.thread.join()); }
			if stale(turn) { return None; }
			shape::begin(level, chunk, mark);
			make(&d, &q, level, chunk, charts, turn)
		};
		*slot = crate::viewer::bgpool::spawn("studio-ahead", 64 << 20, run).ok().map(|thread| Job { turn, level, chunk, thread });
	}
}

fn make(d: &wgpu::Device, q: &wgpu::Queue, level: usize, chunk: usize, charts: Option<(wgpu::TextureView, wgpu::Sampler)>, turn: u64) -> Option<ReadyStudio> {
	let t = Instant::now();
	if stale(turn) { return None; }
	crate::viewer::studio::read_ahead(d, level, chunk);
	// The window lets the old map go in its next picture; a window that draws none (minimised) keeps it: then as before.
	while STUDIO_IN.load(Ordering::Acquire) != 0 {
		if stale(turn) || t.elapsed() > Duration::from_secs(3) { return None; }
		std::thread::sleep(Duration::from_millis(2));
	}
	let waited = t.elapsed();
	let _level = crate::vram_stores::Loading::begin(); // of this level: into its own blocks on the card
	let preset = crate::viewer::studio::preset_of(level)?;
	let charts = charts.as_ref().map(|(v, s)| (v, s));
	let data = crate::viewer::metalpipe::with_stand_ins(|| crate::viewer::studio::Bindings::safe(d, q, Some(preset), chunk, charts));
	if stale(turn) {
		drop(data);
		let _ = crate::viewer::gpu_lost::poll(&d, wgpu::PollType::wait_indefinitely());
		eprintln!("studio: level {level} was made ahead for nothing, dropped");
		return None;
	}
	eprintln!("studio: level {level} chunk {chunk} made ahead in {} ms (the old map left after {} ms)", t.elapsed().as_millis(), waited.as_millis());
	Some(ReadyStudio { level, chunk, data })
}

fn wake() {
	drop(SCENE.lock().unwrap_or_else(|e| e.into_inner()));
	SCENE_IN.notify_all();
}

/// Before the size of the pages is chosen: the scene is not on the card yet and is not counted in what is used. With `room` for it the choice is
/// the same as after it; without, a thread of this file waits until it is there. True: it waited, look at the card again.
pub(in crate::viewer) fn wait_for_scene(room: bool) -> bool {
	let turn = MINE.get();
	if turn == 0 || room { return false; }
	let t = Instant::now();
	let mut s = SCENE.lock().unwrap_or_else(|e| e.into_inner());
	while *s != turn && !stale(turn) {
		s = SCENE_IN.wait_timeout(s, Duration::from_millis(500)).unwrap_or_else(|e| e.into_inner()).0;
	}
	eprintln!("memory: little room, the light data waited {} ms for the scene", t.elapsed().as_millis());
	true
}

/// The loader begins with a map: is just this one under way? If not, what is under way goes, and is off the card when this returns.
pub fn keep(level: usize, chunk: usize) -> bool {
	if job().as_ref().is_some_and(|j| j.level == level && j.chunk == chunk && !stale(j.turn)) { return true; }
	clear();
	false
}

/// Nothing made ahead is wanted any more.
pub fn clear() {
	TURN.fetch_add(1, Ordering::AcqRel);
	wake();
	let Some(j) = job().take() else { return };
	crate::viewer::studio::read_left(j.level);
	drop(j.thread.join());
	shape::end(false);
}

/// The scene of this map is on the card: its light data, waited for when it is still on its way. None: nothing was made ahead.
pub(super) fn take(d: &wgpu::Device, level: usize, chunk: usize, same: bool) -> Option<ReadyStudio> {
	if !same || !keep(level, chunk) {
		clear();
		return None;
	}
	let j = job().take()?;
	*SCENE.lock().unwrap_or_else(|e| e.into_inner()) = j.turn;
	SCENE_IN.notify_all();
	let t = Instant::now();
	let r = j.thread.join().ok().flatten();
	eprintln!("studio: level {level} waited {} ms for the light data made ahead, taken: {}", t.elapsed().as_millis(), r.is_some());
	let r = r.filter(|_| shape::good(level));
	if r.is_none() { let _ = crate::viewer::gpu_lost::poll(&d, wgpu::PollType::wait_indefinitely()); }
	shape::end(r.is_some());
	r
}
