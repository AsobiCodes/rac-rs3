//! [061 LOADING] What `Bindings::new` puts on the card for a map, read and made ready beside the loader while it still builds the scene: the light
//! volume, the plates with their sprite pages, the lights and the ray geometry (0.3 s one after another on map 2). Started by the winner's own
//! read-ahead once its large files are in, taken by path; what was not taken is dropped at the end of the scene or by the next map.
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::thread::JoinHandle;
#[cfg(test)]
mod handover_tests;

/// A picture file and, where the packet's copy may stand for it, its check number (resources.rs `fetch`).
pub(super) type Atlas = (Vec<u8>, Option<u32>);
type Job<T> = Option<JoinHandle<T>>;
struct Early { dir: PathBuf, volume: Job<Atlas>, plates: Job<Atlas>, lights: Job<Option<Vec<u8>>>, room: Job<Option<(Vec<u8>, usize)>> }
/// `turn` = the read-ahead of the map that is coming (`level`), `open` = its scene is not made yet: only then may its files still be begun.
/// `said` = its scene layers are through: a shape that has not come by then does not come any more.
struct Slot { turn: u64, level: usize, open: bool, said: bool, files: Option<Early> }
static EARLY: Mutex<Slot> = Mutex::new(Slot { turn: 0, level: 0, open: false, said: false, files: None });

thread_local!(static MINE: std::cell::Cell<u64> = const { std::cell::Cell::new(0) });
/// On the thread that reads a packet ahead: does the scene of its map still want it, and can the disc's own shape still come?
pub(super) fn still() -> bool {
	let s = slot();
	MINE.get() == 0 || s.open && !s.said && s.turn == MINE.get()
}
/// This thread reads a packet ahead: a film may play while it waits, `still` ends the wait.
pub(super) fn ahead() -> bool { MINE.get() != 0 }
fn slot() -> std::sync::MutexGuard<'static, Slot> { EARLY.lock().unwrap_or_else(|e| e.into_inner()) }
fn go<T: Send + 'static>(name: &str, f: impl FnOnce() -> T + Send + 'static) -> Job<T> {
	std::thread::Builder::new().name(format!("early-{name}")).spawn(f).ok()
}

/// A new map is coming: what is left of the one before goes. Gives the number `start` has to show.
pub(super) fn turn(level: usize) -> u64 {
	let mut s = slot();
	*s = Slot { turn: s.turn + 1, level, open: true, said: false, files: None };
	s.turn
}
/// The scene layers of this map have decided (own_shape.rs `Decision`), after their word is in.
pub(super) fn said(level: usize) {
	let mut s = slot();
	if s.level == level { s.said = true }
}
pub(super) fn start(d: &wgpu::Device, p: &'static super::Preset, turn: u64) {
	MINE.set(turn);
	if crate::devtune::f32("studio_early", 1.) < 0.5 { return }
	let room = super::trace::enabled(d).then(|| d.clone());
	let mut s = slot();
	// the scene was made meanwhile and has read them itself (a slow drive), or another map is coming: nobody would take them
	if !s.open || s.turn != turn { return }
	s.files = Some(Early {
		dir: p.dir.clone(),
		volume: go("volume", || super::resources::fetch(Some(p), "irradiance.bin", true)),
		plates: super::action::enabled().then(|| go("plates", || super::resources::fetch(Some(p), "plates.bin", false))).flatten(),
		lights: go("lights", || super::resources::lights(Some(p))),
		room: room.and_then(|d| go("room", move || super::trace::read_room(&d, &p.dir.join("room.rt")))),
	});
	// threads of a map that was left end by themselves, their results go with them
}
/// The part `which` of this map, waited for when it is still on its way. None: not begun, read it now.
fn take<T>(dir: &Path, which: impl FnOnce(&mut Early) -> &mut Job<T>) -> Option<T> {
	let job = slot().files.as_mut().filter(|e| e.dir == dir).and_then(|e| which(e).take())?;
	job.join().ok()
}
pub(super) fn atlas(art: Option<&super::Preset>, file: &str) -> Option<Atlas> {
	take(&art?.dir, |e| if file == "plates.bin" { &mut e.plates } else { &mut e.volume })
}
pub(super) fn lights(art: Option<&super::Preset>) -> Option<Option<Vec<u8>>> { take(&art?.dir, |e| &mut e.lights) }
pub(super) fn room(dir: &Path) -> Option<Option<(Vec<u8>, usize)>> { take(dir, |e| &mut e.room) }
/// The map with this number was left before its scene was made.
pub(super) fn left(turn: u64) {
	let mut s = slot();
	if s.turn == turn { (s.open, s.files) = (false, None) }
}
/// The scene has what it needs: nothing that was not taken stays in memory, and nothing is begun any more.
pub(super) fn end() {
	let mut s = slot();
	(s.open, s.files) = (false, None);
}
