//! [PC] R&C3's free camera and Debug mode tools: the glue onto the engine's `devcam` / `devcam_draw` ([b73 D]; until build 72 a
//! camera of its own here). Game facts only: the keys, the drawn camera as a `devcam::Pose`, the planet names, the readout's facts.
//! Keys (Debug mode On; R&C1's keys where R&C3's own do not clash: F1 = the PS2 picture, F2 = mouse look, F12 = the speedrun timer):
//! Shift+F2 / Shift+F12 / L3 + R3 free camera on / off (Esc off); while flying WASD / numpad move, Space / C (R1 / L1) up / down,
//! mouse / arrows / IJKL / right stick look, Shift (R2) fast, L2 slow, wheel or [ ] speed, P (Start) freeze, R (Triangle) reset.
//! Pause freezes the game at any time, . (Select) steps one field while frozen. Shift+F1 the planet list (Enter warps, p4.rs).
//! The game is never written: the view the engine draws is replaced (`Flight::view`); while flying the game gets a neutral pad
//! (`poll`, input.rs) and every mobile the game culled only for its own camera is drawn for the free one (uw_cull.rs).
//! Test hook (hidden runs, no input): `RAC3_FREECAM` = `devcam::Feed` (`FIELD:x,y,z,yaw,pitch;FIELD:gDX,DY,DZ,yaw,pitch;FIELD:off`):
//! the free camera at that pose from that field on, nothing drawn over the picture; it also switches the engine tools on without the
//! Debug mode row.
use crate::addrs::View;
use rac_engine::devcam::{self, Act, Bind, Pose};
use rac_engine::input::pad::PadState;
use std::collections::{HashSet, VecDeque};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;
use winit::keyboard::KeyCode as K;

const fn b(key: K, shift: bool, flying: bool, act: Act) -> Bind {
	Bind { key, shift, flying, act }
}

/// R&C3's keys (`devcam::key`): first match wins.
pub const BINDS: &[Bind] = &[
	b(K::F12, true, false, Act::Fly),
	b(K::F2, true, false, Act::Fly),
	b(K::F1, true, false, Act::List),
	b(K::Escape, false, true, Act::Exit),
	b(K::KeyP, false, true, Act::Freeze),
	b(K::Pause, false, false, Act::Freeze),
	b(K::Period, false, false, Act::Step),
	b(K::NumpadDecimal, false, false, Act::Step),
	b(K::KeyR, false, true, Act::Reset),
	b(K::BracketLeft, false, true, Act::Slower),
	b(K::BracketRight, false, true, Act::Faster),
];

/// The notice when Debug mode goes On (the overlay font has capitals only; the last two lines are the warning).
pub const NOTICE: [&str; 10] = [
	"DEBUG MODE ON",
	"SHIFT+F2 / SHIFT+F12 / L3+R3  FREE CAMERA (WASD, MOUSE, SPACE/C, SHIFT FAST, WHEEL SPEED, ESC EXIT)",
	"PAUSE  FREEZE THE GAME - .  ONE FIELD WHILE FROZEN (P / START WHILE FLYING)",
	"SHIFT+F1  PLANET LIST / WARP (ENTER GOES, ESC CLOSES)",
	"PAGE UP / PAGE DOWN  WARP TO THE NEXT / PREVIOUS PLANET",
	"F3  +10000 BOLTS",
	"F4  HIDE HUD ON / OFF (CLEAN RECORDINGS)",
	"F10 SPLIT VIEW PS2 | RAC-RS ([ ] MOVE, HOME CENTRE, SHIFT+F10 LABELS)",
	"WARNING: WARPING CAN SKIP STORY PROGRESS.",
	"SAVE YOUR GAME FIRST. OFF: OPTIONS > DEBUG MODE.",
];

pub const HELP: &str = "WASD MOVE - SPACE/C UP/DOWN - MOUSE/ARROWS LOOK - SHIFT FAST - WHEEL OR [ ] SPEED - P FREEZE - . STEP - R RESET - ESC EXIT";

/// The level in the window (the list opens at its row).
static LEVEL: AtomicU32 = AtomicU32::new(0);

fn feed_list() -> &'static devcam::Feed {
	static F: rac_engine::serve::PerOrder<devcam::Feed> = rac_engine::serve::PerOrder::new();
	F.get_or_init(|| {
		let f = devcam::Feed::parse(&std::env::var("RAC3_FREECAM").unwrap_or_default());
		if !f.is_empty() {
			eprintln!("rac3-freecam: {} feed entries", f.0.len());
		}
		f
	})
}

/// The engine tools are on: the Debug mode row (or RAC3_DEBUG) or a test feed.
fn tools_on() -> bool {
	crate::p4::debug_on() || !feed_list().is_empty()
}

pub fn flying() -> bool {
	devcam::flying()
}

/// The game's own pose of the field whose camera was replaced, and the eyes handed to it lately.
static GAME: Mutex<Option<(u64, Pose)>> = Mutex::new(None);
static HANDED: Mutex<VecDeque<(u64, [f32; 3])>> = Mutex::new(VecDeque::new());

/// A PS2-only run never builds a native world or publishes native Views.
/// Its live follow callback supplies the same camera directly to devcam.
pub(crate) fn console_only() -> bool {
	devcam::on() && crate::native::picture() == crate::native::Picture::Gs
		&& rac_engine::devtune::f32("classic_fly", 0.) > 0.5
		&& rac_engine::devtune::f32("fly_ps2", 1.) >= 0.5
}

pub(crate) fn console_pose() -> Option<Pose> {
	if !console_only() || crate::movie::playing() { return None; }
	let now = crate::cam3_hand::field();
	crate::cam3_hand::seen_block(now)?;
	let (field, pose) = (*GAME.lock().unwrap_or_else(|e| e.into_inner()))?;
	(now.wrapping_sub(field) <= 2).then_some(pose)
}

/// Game thread, at the end of the follow camera's update: while the free camera flies and the PS2 picture is asked for (F10 split, F1), the game
/// draws its picture from there. Its rows (forward, left, up) and eye in place of `own`'s; the follow camera keeps its state and goes on by itself.
pub fn hand(eye: [f32; 3], own: [[f32; 3]; 3], ps2: bool) -> Option<([[f32; 3]; 3], [f32; 3])> {
	let only = console_only();
	if !(ps2 || rac_engine::splitview::active() || only) || rac_engine::devtune::f32("fly_ps2", 1.0) < 0.5 {
		return None;
	}
	let pose = devcam::pose();
	if !only && pose.is_none() { return None; }
	// In PS2-only mode remember the unmodified pose even before takeoff.
	// Returning None below leaves the game's camera untouched until then.
	let game = Pose::from_axes(eye, own[1].map(|x| -x), own[0]);
	*GAME.lock().unwrap_or_else(|e| e.into_inner()) = Some((crate::cam3_hand::field(), game));
	let p = pose?;
	let mut h = HANDED.lock().unwrap_or_else(|e| e.into_inner());
	h.push_back((crate::cam3_hand::field(), p.eye));
	if h.len() > 12 {
		h.pop_front();
	}
	let [right, down, fwd] = p.axes();
	Some(([fwd, right.map(|x| -x), down.map(|x| -x)], p.eye))
}

/// The game's picture with this eye was drawn from the free camera, in a field not long ago.
pub fn handed(eye: [f32; 3]) -> bool {
	let now = crate::cam3_hand::field();
	HANDED.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|(n, h)| now.abs_diff(*n) <= 12 && (0..3).all(|i| (h[i] - eye[i]).abs() < 0.02))
}

/// Game thread, before a field: hold the field loop (frozen, no step asked).
pub fn wait() -> bool {
	devcam::wait()
}

fn here() -> usize {
	let l = LEVEL.load(Relaxed);
	crate::planets::PLANETS.iter().position(|p| p.level == l).unwrap_or(0)
}

/// The engine pose of a game view: its right and forward columns.
fn pose_of(v: &View) -> Pose {
	let col = |j: usize| [v.basis[0][j], v.basis[1][j], v.basis[2][j]];
	Pose::from_axes(v.eye, col(0), col(2))
}

/// The game view moved to a pose: each basis column keeps its length (the game's scale), fx / fy / half stay the game's.
fn view_at(v: &View, p: &Pose) -> View {
	let mut out = *v;
	out.eye = p.eye;
	for (j, a) in p.axes().iter().enumerate() {
		let len = (0..3).map(|i| v.basis[i][j] * v.basis[i][j]).sum::<f32>().sqrt();
		let len = if len.is_finite() && len > 1e-6 { len } else { 1.0 };
		for i in 0..3 {
			out.basis[i][j] = a[i] * len;
		}
	}
	out
}

#[derive(Default)]
pub struct Flight {
	last: Option<Instant>,
	pad: Option<PadState>,
	was_on: bool,
}

impl Flight {
	pub fn blur(&mut self) {
		self.pad = None;
	}

	pub fn motion(&mut self, dx: f64, dy: f64) {
		devcam::mouse(dx as f32, dy as f32);
	}

	pub fn speed(&mut self, lines: f32) {
		devcam::wheel(lines);
	}

	/// Window thread, a key press: true = the tools took it. `available` = the free camera may start (a world drawn, no menu).
	pub fn press(&mut self, k: K, shift: bool, repeat: bool, available: bool) -> bool {
		if rac_engine::splitview::active() && matches!(k, K::BracketLeft | K::BracketRight) {
			return false; // they move the divider of the split view (F10); the wheel still sets the flying speed
		}
		devcam::key(BINDS, k, shift, repeat, available, here(), crate::planets::PLANETS.len())
	}

	/// Once per redraw: the Debug mode switch, the gamepad (L3 + R3, Start / Select / Triangle while flying) and the pad the game
	/// gets (neutral while flying). `available` = a world is drawn (a fed camera also in a hidden window), `menu` = a menu is up.
	pub fn poll(&mut self, held: &mut HashSet<K>, mouse: &mut [bool; 5], available: bool, focused: bool, menu: bool) -> (u16, [u8; 4]) {
		devcam::follow(tools_on());
		let raw = rac_engine::input::pad::read();
		let pad = raw.map_or(PadState::IDLE, |(p, _)| p);
		let free = !menu && !rac_engine::ui::is_open() && !crate::modern_open::door_up() && !crate::host::owner::current().captures_pointer();
		if devcam::flying() && !(available && (devcam::scripted() || free)) {
			devcam::set_fly(false);
		}
		let hide = devcam::pad(if focused { pad.buttons } else { 0 }, available && focused && free);
		let on = devcam::flying();
		self.pad = (on && focused).then_some(pad);
		if self.was_on != on {
			self.was_on = on;
			if !on {
				held.clear();
			}
			*mouse = [false; 5];
			crate::mouse_look::clear_motion();
			crate::input::clear_taps();
		}
		if on {
			return (0, PadState::IDLE.sticks);
		}
		let pad = raw.filter(|_| hide == 0);
		crate::input::poll_with_pad(held, *mouse, None, menu, pad)
	}

	/// Once per redraw, after the shown view is final: the test feed, then the free camera's view (the shown one while it is off).
	pub fn view(&mut self, shown: Option<View>, held: &HashSet<K>, field: u64) -> Option<View> {
		// With the free camera's pose in the game's hands the drawn view is not where the game's own camera stands (R goes back to that one).
		let game = shown.as_ref().map(|v| GAME.lock().unwrap_or_else(|e| e.into_inner())
			.filter(|_| handed(v.eye)).map(|(_, p)| p).unwrap_or_else(|| pose_of(v))).or_else(console_pose);
		if !feed_list().is_empty() {
			devcam::feed(feed_list(), rac_engine::serve::rel(field), game, crate::ground::hero());
		}
		let now = Instant::now();
		let dt = self.last.replace(now).map_or(0.0, |t| (now - t).as_secs_f32()).min(0.06);
		if !devcam::flying() {
			return shown;
		}
		if game.is_none() {
			// No game view (a load, the front end): a player's free camera leaves; a fed one waits for the next view.
			if !devcam::scripted() {
				devcam::set_fly(false);
			}
			return None;
		};
		let [hx, hy] = crate::mouse_look::per_count().map(f32::abs);
		let rate = [if hx > 0.0 { hx } else { devcam::MOUSE_RATE }, if hy > 0.0 { hy } else { devcam::MOUSE_RATE }];
		let pad = self.pad.map_or(devcam::Pad::IDLE, |p| devcam::Pad { buttons: p.buttons, sticks: p.sticks });
		let p = devcam::view(game, dt, &|k| held.contains(&k), pad, rate)?;
		// Only the native renderer consumes a View. The PS2 renderer
		// receives the updated pose at the next follow callback.
		shown.map(|v| view_at(&v, &p))
	}
}

/// Render thread, in the HUD pass: the readout, help line, notice and planet list (nothing with Debug mode off or under the feed).
pub fn draw(out: &mut Vec<rac_engine::overlay::Quad>, w: f32, h: f32, level: u32, field: u64) {
	LEVEL.store(level, Relaxed);
	if !devcam::on() || (crate::debug_keys::hide_debug_text() && !devcam::list_open()) {
		return;
	}
	static ROWS: OnceLock<Vec<String>> = OnceLock::new();
	let rows = ROWS.get_or_init(|| crate::planets::PLANETS.iter().map(|p| format!("{:02} {}", p.level, p.name)).collect());
	let facts = devcam::Facts { level, name: crate::planets::name(level).unwrap_or("?"), field, hero: crate::ground::hero() };
	let page = rac_engine::devcam_draw::Page {
		notice: &NOTICE,
		help: HELP,
		list_title: "WARP TO PLANET (RETAIL LEVEL LOAD)",
		list_help: rac_engine::devcam_draw::LIST_HELP,
		rows,
		here: crate::planets::PLANETS.iter().position(|p| p.level == level),
	};
	rac_engine::devcam_draw::draw(out, w, h, &facts, &page);
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_view_moved_to_its_own_pose_is_the_same_view() {
		// Rows = world axes; columns right, down, forward (scaled by 2 to prove the scale is kept). Yaw 90: forward +y.
		let v = View { eye: [1.0, 2.0, 3.0], basis: [[2.0, 0.0, 0.0], [0.0, 0.0, 2.0], [0.0, -2.0, 0.0]], fx: 500.0, fy: 500.0, half: [320.0, 224.0] };
		let p = pose_of(&v);
		assert!((p.yaw - std::f32::consts::FRAC_PI_2).abs() < 1e-5 && p.pitch.abs() < 1e-5);
		let w = view_at(&v, &p);
		for i in 0..3 {
			for j in 0..3 {
				assert!((w.basis[i][j] - v.basis[i][j]).abs() < 1e-5, "{:?}", w.basis);
			}
		}
	}

	#[test]
	fn the_game_gets_the_free_camera_s_rows() {
		// Looking along +x, level: left is +y, up is +z, as in the follow camera's record.
		let [right, down, fwd] = Pose { eye: [0.0; 3], yaw: 0.0, pitch: 0.0, hand: 1.0 }.axes();
		assert_eq!((fwd, right.map(|x| 0.0 - x), down.map(|x| 0.0 - x)), ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]));
	}

	#[test]
	fn the_binds_keep_r_and_c3_s_own_keys() {
		// F1 / F2 / F12 without Shift stay the PS2 picture, mouse look and the timer.
		for k in [K::F1, K::F2, K::F12] {
			assert!(BINDS.iter().filter(|b| b.key == k).all(|b| b.shift));
		}
	}
}
