//! [PC] [b20 C, R3-9] Late mouse look for R&C3 (R&C1's `retail/modcam/late_look.rs`, R&C2's `rac2/late_look.rs`): the drawn camera
//! turns by the mouse turn the drawn picture does not hold yet, so a mouse turn reaches the screen in the redraw it was made instead
//! of fields later. Display only: the game, its RAM and its timing are untouched; a redraw with nothing owed draws exactly what it
//! drew before.
//!
//!
//! What this file does: the game thread publishes before every field what the mouse did to the camera for it (`publish`: the turn it
//! WROTE, after the game's stops, the turn per count, the pitch room left and the pivot). The window's redraw shows the view of label
//! `vfield` blended from `vfield - 1` at place `t`; it misses (1 - t) of the turn that first shows at `vfield`, every turn that shows
//! later, and the counts the game has not taken yet (`mouse_look::pending`, while the last field was a live mouse camera). `turn_view`
//! turns the drawn view by that: yaw about world z, pitch about the view's right axis, the eye orbiting the follow camera's focus (the
//! point on the view ray above / below the focus, `flat` metres out) or turning in place in the first-person look. When the fields
//! land the blend holds the same turn and the missing turn has shrunk by it, so the picture does not jump; a turn the game's stop
//! dropped is never shown. Nothing is turned behind a menu (the host passes `ok` false while frozen), in the PS2 picture, or with the
//! row "Mouse camera response" on "Per game field" (`opt_rows_camera.rs`; `RAC3_LATE_LOOK=0` = off for find-out runs).
//! `RAC3_LATE_LOG=1`: one line per field and per redraw (ms since start, labels, turns) for the delay measurements.
//!
//! [b22 C, R3-13] Build 22..33 also drew the Smooth camera's per-label correction here (`correct`); [b34 CAM3] Smooth turns the
//! camera inside retail's update (`cam3_hand.rs`) and [b35 CAM4] the correction path is removed (no caller). The late-draw log line
//! ends with `drawn <yaw>` (the view shown).

use crate::addrs::View;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

/// The most yaw / pitch the late turn adds (rad, R&C1's 0.6 for the yaw): a longer backlog shows the rest as the fields land.
pub const YAW_MAX: f32 = 0.6;
pub const PITCH_MAX: f32 = 0.4;
/// Fields of turns kept: more than the window ever trails the game.
const KEEP: usize = 16;
/// [C: run c20a_on (our notes "Late look")] Labels from the label `publish` gives the field that took the counts to the view
/// label that holds the turn: 0 (a 0.4 rad flick published for label 101 was 0 % in the blend 100 -> 101 at t 0.001, 77 % at t 0.771,
/// all of it in view 101). Build 1 of this file had 1 here: the flick showed twice (0.8 rad) for one field and fell back.
pub const SHOW: u64 = 0;
/// A published field older than this many labels behind the drawn one is not live any more (the game thread stopped: a movie, a load).
const STALE: u64 = 4;

/// Where the drawn camera turns about.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pivot {
	/// The follow camera: about the focus, `flat` metres (horizontal) ahead of the eye on the view ray.
	Orbit { flat: f32 },
	/// The first-person look: about the eye.
	Eye,
	/// The same for a hero on tilted ground (`mouse_fp.rs`): the yaw goes about his up axis, not about world z.
	EyeUp { up: [f32; 3] },
}

/// What the mouse did to the camera in one field (game thread, after `mouse_turn::Turn::turn`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Field {
	/// The yaw written (rad, + = the view turned left = counter-clockwise about world z) and the pitch (+ = the view down).
	pub yaw: f32,
	pub pitch: f32,
	/// Turn per mouse count this field (yaw + = left per x count, pitch + = down per y count), sensitivity and invert rows included.
	pub k: [f32; 2],
	/// Pitch room left after the field (rad, >= 0): toward the view up (negative pitch) and the view down.
	pub room: [f32; 2],
	pub pivot: Pivot,
}

#[derive(Default)]
struct Ring {
	/// (RAM label, yaw, pitch) of the fields with a turn.
	turns: VecDeque<(u64, f32, f32)>,
	/// The newest published label and, when that field was a live mouse camera, its facts.
	last: Option<(u64, Option<Field>)>,
}

static RING: Mutex<Ring> = Mutex::new(Ring { turns: VecDeque::new(), last: None });
/// The row "Mouse camera response": true = Instant (the late look), false = Per game field.
static ON: AtomicBool = AtomicBool::new(true);

/// Sets the row's value (`opt_rows_camera.rs`).
pub fn set_on(on: bool) {
	ON.store(on, Ordering::Relaxed);
}

fn env_off() -> bool {
	static O: OnceLock<bool> = OnceLock::new();
	*O.get_or_init(|| std::env::var("RAC3_LATE_LOOK").is_ok_and(|v| v.trim() == "0"))
}

/// The row's value alone (true = Instant).
pub fn on_row() -> bool {
	ON.load(Ordering::Relaxed)
}

/// Is the late look on (row and env)?
pub fn on() -> bool {
	ON.load(Ordering::Relaxed) && !env_off()
}

fn log_on() -> bool {
	static L: OnceLock<bool> = OnceLock::new();
	*L.get_or_init(|| std::env::var_os("RAC3_LATE_LOG").is_some())
}

/// Milliseconds since the first call (the log's clock).
fn ms() -> f64 {
	static T0: OnceLock<Instant> = OnceLock::new();
	T0.get_or_init(Instant::now).elapsed().as_secs_f64() * 1000.0
}

/// Game thread, right after the mouse turned the camera, before the field runs: `label` = the RAM label that field will get (game.rs
/// `field + 1`: the counts leave `mouse_look::pending` at the same moment); `f` = the
/// mouse camera of that field (None: no live mouse camera: a menu, a cutscene, a scripted stick, the mouse off).
pub fn sample<T>(label: u64, take: impl FnOnce() -> (T, Option<Field>)) -> T {
	// Keep draining DX/DY and publishing their turn atomic relative to redraw.
	// An unlocked peek followed by a locked history read could count a swipe
	// twice, then take the extra turn back on the very next redraw.
	let mut r = RING.lock().unwrap_or_else(|e| e.into_inner());
	let (result, f) = take();
	if log_on() {
		if let Some(x) = f {
			eprintln!("late-field: {:.1} ms label {label} yaw {:.5} pitch {:.5}", ms(), x.yaw, x.pitch);
		}
	}
	if f.is_none() { r.turns.clear(); }
	if let Some(x) = f.filter(|x| x.yaw != 0.0 || x.pitch != 0.0) {
		r.turns.push_back((label, x.yaw, x.pitch));
		while r.turns.len() > KEEP {
			r.turns.pop_front();
		}
	}
	r.last = Some((label, f));
	result
}

/// The turn the view of label `vfield` blended from `vfield - 1` at `t` (None = no blend: the view of `vfield` as is) misses
/// (module doc), with `pending` = the counts the game has not taken yet. None = nothing to add.
fn missing(r: &Ring, vfield: u64, t: Option<f32>, pending: (f32, f32)) -> Option<(f32, f32, Pivot)> {
	let (last, f) = r.last?;
	let f = f?;
	if last + STALE < vfield {
		return None;
	}
	let held = t.map_or(1.0, |t| t.clamp(0.0, 1.0));
	let (mut yaw, mut pitch) = (0.0f32, 0.0f32);
	for &(l, y, p) in &r.turns {
		let v = l + SHOW;
		let share = if v > vfield { 1.0 } else if v == vfield { 1.0 - held } else { 0.0 };
		yaw += y * share;
		pitch += p * share;
	}
	// The counts not taken yet: inside the pitch room the newest field left.
	yaw += pending.0 * f.k[0];
	pitch += (pending.1 * f.k[1]).clamp(-f.room[0], f.room[1]);
	let yaw = yaw.clamp(-YAW_MAX, YAW_MAX);
	let pitch = pitch.clamp(-PITCH_MAX, PITCH_MAX);
	(yaw.is_finite() && pitch.is_finite() && (yaw != 0.0 || pitch != 0.0)).then_some((yaw, pitch, f.pivot))
}

/// The window's redraw: `v` (the drawn view of label `vfield`, blended at `t`) turned by the mouse turn it misses; `ok` = a live
/// world picture, not frozen. Returns `v` itself when nothing is owed.
pub fn turn_view(v: View, vfield: u64, t: Option<f32>, ok: bool) -> View {
	let on = ok && on();
	// The same lock guards draining counts and taking this redraw snapshot.
	let guard = if on { RING.lock().ok() } else { None };
	let m = guard.as_ref().and_then(|r| missing(r, vfield, t, crate::mouse_look::pending()));
	let shown = if on && crate::opt_rows_cam_mode::pc_follow() && guard.as_ref().is_some_and(|r| matches!(r.last, Some((_, None)))) {
		crate::cam3_hand::preview(v, vfield, t.unwrap_or(1.0)).unwrap_or(v)
	} else {
		m.map_or(v, |(y, p, pv)| turned(&v, y, p, pv))
	};
	drop(guard);
	// Logged also with the late look off (the drawn view's own yaw = the old feel, for the delay comparison).
	if log_on() && ok {
		let yaw = |v: &View| v.basis[1][2].atan2(v.basis[0][2]);
		eprintln!("late-draw: {:.1} ms vfield {vfield} t {:.3} yaw {:.5} late {:?} drawn {:.5}", ms(), t.unwrap_or(1.0), yaw(&v), m.map(|x| (x.0, x.1)), yaw(&shown));
	}
	shown
}

type V3 = [f32; 3];

fn dot(a: V3, b: V3) -> f32 {
	a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn add(a: V3, b: V3) -> V3 {
	[a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub(a: V3, b: V3) -> V3 {
	[a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn scale(a: V3, k: f32) -> V3 {
	[a[0] * k, a[1] * k, a[2] * k]
}

/// `v` turned by `a` radians counter-clockwise about world z.
fn about_z(v: V3, a: f32) -> V3 {
	let (s, c) = a.sin_cos();
	[v[0] * c - v[1] * s, v[0] * s + v[1] * c, v[2]]
}

/// `v` turned by `a` radians counter-clockwise about the unit axis `k`.
fn about(v: V3, k: V3, a: f32) -> V3 {
	let (s, c) = a.sin_cos();
	let kv = [k[1] * v[2] - k[2] * v[1], k[2] * v[0] - k[0] * v[2], k[0] * v[1] - k[1] * v[0]];
	add(add(scale(v, c), scale(kv, s)), scale(k, dot(k, v) * (1.0 - c)))
}

/// The view turned by `yaw` (+ = left, about world z; `EyeUp`: about the hero's up axis) after `pitch` (+ = down, about its own right axis), the eye orbiting the pivot.
pub fn turned(v: &View, yaw: f32, pitch: f32, pivot: Pivot) -> View {
	let col = |j: usize| -> V3 { [v.basis[0][j], v.basis[1][j], v.basis[2][j]] };
	let (r, d, f) = (col(0), col(1), col(2));
	let p = match pivot {
		Pivot::Eye | Pivot::EyeUp { .. } => v.eye,
		Pivot::Orbit { flat } => {
			let ff = f[0].hypot(f[1]);
			if ff < 0.05 || !(flat > 0.0 && flat.is_finite()) { v.eye } else { add(v.eye, scale(f, flat / ff)) }
		}
	};
	// Pitch in the forward / down plane: f' = c f + s d, d' = c d - s f (a proper rotation for any handedness of the basis), so
	// x = a r + b d + k f goes to a r + (b c + k s) d + (k c - b s) f.
	let (s, c) = pitch.sin_cos();
	let tilt = |x: V3| -> V3 {
		let (a, b, k) = (dot(x, r), dot(x, d), dot(x, f));
		add(add(scale(r, a), scale(d, b * c + k * s)), scale(f, k * c - b * s))
	};
	let swing = |x: V3| match pivot {
		Pivot::EyeUp { up } => about(x, up, yaw),
		_ => about_z(x, yaw),
	};
	let eye = add(p, swing(tilt(sub(v.eye, p))));
	let (d2, f2) = (sub(scale(d, c), scale(f, s)), add(scale(f, c), scale(d, s)));
	let cols = [swing(r), swing(d2), swing(f2)];
	let mut basis = v.basis;
	for (j, cv) in cols.iter().enumerate() {
		for i in 0..3 {
			basis[i][j] = cv[i];
		}
	}
	View { eye, basis, ..*v }
}

#[cfg(test)]
mod tests {
	use super::*;

	/// A camera 4.64 m behind a hero at the origin (south of it), looking north, slightly down; right = +x, down, forward.
	fn view() -> View {
		// An exactly orthonormal basis (the eye's rebuild from its components needs one: 0.995 / 0.0998 were 1e-5 off).
		let (s, c) = 0.1f32.sin_cos();
		let f = [0.0, c, -s];
		let d = [0.0, -s, -c];
		let r = [1.0, 0.0, 0.0];
		View { eye: [0.0, -4.64, 0.463], basis: [[r[0], d[0], f[0]], [r[1], d[1], f[1]], [r[2], d[2], f[2]]], fx: 500.0, fy: 500.0, half: [320.0, 224.0] }
	}

	fn field(k: f32) -> Field {
		Field { yaw: 0.0, pitch: 0.0, k: [k, k], room: [1.0, 1.0], pivot: Pivot::Orbit { flat: 4.64 } }
	}

	#[test]
	fn nothing_owed_draws_the_view_unchanged() {
		let v = view();
		let t = turned(&v, 0.0, 0.0, Pivot::Orbit { flat: 4.64 });
		assert!((0..3).all(|i| (t.eye[i] - v.eye[i]).abs() < 1e-5));
		assert_eq!(t.basis, v.basis);
		let r = Ring::default();
		assert_eq!(missing(&r, 10, Some(0.5), (3.0, 3.0)), None);
	}

	#[test]
	fn an_orbit_keeps_the_focus_on_the_view_ray_and_turns_left_counter_clockwise() {
		let v = view();
		let t = turned(&v, 0.5, 0.0, Pivot::Orbit { flat: 4.64 });
		// The focus (origin xy) stays on the view ray, the distance kept.
		let f = [t.basis[0][2], t.basis[1][2], t.basis[2][2]];
		let to = sub([0.0, 0.0, 0.0], t.eye);
		let flat_cross = to[0] * f[1] - to[1] * f[0];
		assert!(flat_cross.abs() < 1e-3, "{t:?}");
		assert!((t.eye[0].hypot(t.eye[1]) - 4.64).abs() < 1e-3);
		// Left = counter-clockwise: north turns toward west (-x).
		assert!(f[0] < -0.4, "{f:?}");
		assert!((t.eye[2] - v.eye[2]).abs() < 1e-5);
	}

	#[test]
	fn a_pitch_down_raises_an_orbiting_eye_and_turns_in_place_in_first_person() {
		let v = view();
		let t = turned(&v, 0.0, 0.3, Pivot::Orbit { flat: 4.64 });
		assert!(t.eye[2] > v.eye[2] + 1.0, "{t:?}");
		assert!(t.basis[2][2] < v.basis[2][2] - 0.2, "the view looks further down");
		let e = turned(&v, 0.3, 0.3, Pivot::Eye);
		assert_eq!(e.eye, v.eye);
		// The basis stays orthonormal.
		let c = |j: usize| [e.basis[0][j], e.basis[1][j], e.basis[2][j]];
		for (a, b) in [(0, 1), (0, 2), (1, 2)] {
			assert!(dot(c(a), c(b)).abs() < 1e-5);
		}
		for j in 0..3 {
			assert!((dot(c(j), c(j)) - 1.0).abs() < 1e-5);
		}
	}

	#[test]
	fn the_missing_turn_is_what_the_blend_does_not_hold_yet() {
		let mut r = Ring::default();
		r.turns.push_back((10, 0.1, 0.0));
		r.turns.push_back((11, 0.2, -0.05));
		r.last = Some((11, Some(field(0.002))));
		// Label 10's turn shows at 10 + SHOW, label 11's at 11 + SHOW.
		let a = 10 + SHOW;
		// Drawn: blend (a - 1 -> a) at 0.25: misses 0.75 of label 10's turn and all of label 11's.
		let m = missing(&r, a, Some(0.25), (0.0, 0.0)).unwrap();
		assert!((m.0 - (0.075 + 0.2)).abs() < 1e-6 && (m.1 + 0.05).abs() < 1e-6, "{m:?}");
		// The blend done (no smoothing): only the later label's turn.
		let m = missing(&r, a, None, (0.0, 0.0)).unwrap();
		assert!((m.0 - 0.2).abs() < 1e-6);
		// Both drawn: nothing but the counts not taken yet (50 counts x 0.002).
		assert_eq!(missing(&r, a + 1, None, (0.0, 0.0)), None);
		let m = missing(&r, a + 1, None, (50.0, 0.0)).unwrap();
		assert!((m.0 - 0.1).abs() < 1e-6);
	}

	#[test]
	fn the_late_turn_is_capped_kept_in_the_pitch_room_and_dropped_when_stale_or_off_camera() {
		let mut r = Ring::default();
		let mut f = field(0.002);
		f.room = [0.01, 0.2];
		r.last = Some((20, Some(f)));
		let m = missing(&r, 20, None, (1000.0, -1000.0)).unwrap();
		assert_eq!(m.0, YAW_MAX);
		assert!((m.1 + 0.01).abs() < 1e-6, "pitch up stops at the room: {m:?}");
		// The game thread stopped publishing (a movie): nothing.
		assert_eq!(missing(&r, 20 + STALE + 1, None, (1000.0, 0.0)), None);
		// The last field had no live mouse camera (a menu, a cutscene): nothing, also for waiting counts.
		r.last = Some((20, None));
		assert_eq!(missing(&r, 20, None, (1000.0, 0.0)), None);
	}

	#[test]
	fn publishing_keeps_only_the_newest_turns() {
		let mut r = Ring::default();
		for l in 0..40u64 {
			r.turns.push_back((l, 0.01, 0.0));
			while r.turns.len() > KEEP {
				r.turns.pop_front();
			}
		}
		assert_eq!(r.turns.len(), KEEP);
		assert_eq!(r.turns.front().unwrap().0, 40 - KEEP as u64);
	}
}
