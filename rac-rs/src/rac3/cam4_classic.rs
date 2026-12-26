//! [PC] [b35 CAM4] The Classic camera's mouse turn INSIDE retail's follow update (the hand of `cam3_hand.rs`), no write from outside.
//!
//! Classic = retail's own follow camera (its spring, turn limit, drag and collision all run); the mouse only adds turn input. Build 20..34
//! turned the follow block from OUTSIDE before every field (`mouse_turn::Turn::turn`); now the game thread only queues the field's
//! counts (`queue`, read-only: it returns the late look's facts) and the hand applies them in `before`, i.e. inside class 0's update,
//! right before retail's own code runs on the block: the target (+0x180) and current (+0x190) offsets and the block's position (+0x0,
//! copy +0x230) turned about z by the yaw and raised by the pitch about the focus, the same turn the build 20 path made [C: notes in
//! `mouse_turn.rs`: the update eases the target from the position, so the position turns too]. The mouse's elevation is held (re-put on
//! the target and its ease rate +0x1a4 zeroed each field) until the follow camera stops (the hand not run for `RECENT` fields) or the
//! player lets go of the right stick's y (`release`); a held field whose heading retail's collision slid adopts retail's elevation.
//! [061 XH2] While he strafes (`strafing`) the mouse is the right stick: its tilt is added and retail eases it back, nothing is held,
//! a tilt held from before goes with the first strafe field, and the height stays inside `STRAFE`. `RAC_TUNE classic_strafe=0` = as up to S38.
//! Fields without a turn and without a hold: the hand declines and retail's update runs untouched (Classic without the mouse =
//! retail).
use crate::mouse_turn::{CURRENT, ELEV, FOCUS, OUT, OUT_COPY, PITCH_RATE, SLID, TARGET, elevated, elevation, turned, vec3, wv3};
use ee_oracle::mem::Mem;
use std::sync::Mutex;

/// Fields a queued turn waits for the hand; a hold outlives this gap of the follow update.
const RECENT: u64 = 2;

/// [C: run XI_i, save d0174] The heights the mouse may set while he strafes (radians) = where the game stops its own right stick held
/// for 70 and 100 fields: -15.0 and +53.3 degrees.
const STRAFE: (f32, f32) = (-0.262, 0.930);

/// The strafe buttons (L2 / R2) are down this field. [C: run XI_g] The game's word 0x1a6014 stays set after they are let go: not used.
static STRAFES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Before each Classic field: are the strafe buttons down?
pub fn strafe(down: bool) {
	STRAFES.store(down, std::sync::atomic::Ordering::Relaxed);
}

/// Does the mouse act as the right stick this field (he strafes, switch on)?
fn strafing() -> bool {
	rac_engine::devtune::f32("classic_strafe", 1.0) != 0.0 && STRAFES.load(std::sync::atomic::Ordering::Relaxed)
}

/// The heights the mouse may set this field.
fn range(strafes: bool) -> (f32, f32) {
	if strafes { STRAFE } else { (*ELEV.start(), *ELEV.end()) }
}

struct Classic {
	/// The elevation the mouse set (rad), held while the follow update runs.
	hold: Option<f32>,
	/// The target's heading the last run left (a held field that finds it changed: retail's collision slid the camera).
	heading: Option<f32>,
	/// The turn queued (yaw + = the view right, pitch + = the camera up / the view down) and the field it was last queued in.
	pend: (f32, f32),
	pend_field: u64,
	/// The field of the hand's last run.
	ran: Option<u64>,
	logged: bool,
}

static ST: Mutex<Classic> = Mutex::new(Classic { hold: None, heading: None, pend: (0.0, 0.0), pend_field: 0, ran: None, logged: false });

fn lock() -> std::sync::MutexGuard<'static, Classic> {
	ST.lock().unwrap_or_else(|e| e.into_inner())
}

fn wrap(a: f32) -> f32 {
	let pi = std::f32::consts::PI;
	(a + pi).rem_euclid(2.0 * pi) - pi
}

/// The elevation a pitch asks from `base` (kept in `ELEV`; a camera retail holds outside it is never pushed further out).
fn wanted(base: f32, pitch: f32, (lo, hi): (f32, f32)) -> f32 {
	if pitch != 0.0 { (base + pitch).clamp(lo.min(base), hi.max(base)) } else { base }
}

/// Classic, the follow camera's mouse: the held elevation goes (no mouse look, the pad's right stick y, the follow camera gone).
pub fn release() {
	let mut s = lock();
	(s.hold, s.heading) = (None, None);
}

/// Game thread, Classic, before the field: queues this field's turn for the hand (nothing written) and returns what it does to the
/// drawn view for the late look (`late_look::Field`), read from block `b` as it stands.
pub fn queue(ram: &[u8], b: usize, yaw: f32, pitch: f32, field: u64) -> Option<crate::late_look::Field> {
	let yaw = if yaw.is_finite() { yaw } else { 0.0 };
	let pitch = if pitch.is_finite() { pitch } else { 0.0 };
	let mut s = lock();
	if field.wrapping_sub(s.pend_field) > RECENT {
		s.pend = (0.0, 0.0);
	}
	s.pend = (s.pend.0 + yaw, s.pend.1 + pitch);
	s.pend_field = field;
	let (t, c) = (vec3(ram, b + TARGET)?, vec3(ram, b + CURRENT)?);
	let strafes = strafing();
	let (lo, hi) = range(strafes);
	let base = s.hold.filter(|_| !strafes).unwrap_or(elevation(t));
	let want = wanted(base, pitch, (lo, hi));
	let room = [(want - lo).max(0.0), (hi - want).max(0.0)];
	Some(crate::late_look::Field { yaw: -yaw, pitch: want - base, k: crate::mouse_look::per_count(), room, pivot: crate::late_look::Pivot::Orbit { flat: c[0].hypot(c[1]) } })
}

/// The hand (Classic, class 0, follow mode), before retail's update of block `b`: the queued turn and the held elevation put on the
/// block. False = nothing to do (nothing written: retail's update runs untouched).
pub(crate) fn before(m: &mut Mem, b: usize, field: u64) -> bool {
	let mut s = lock();
	if s.ran.is_some_and(|r| field.wrapping_sub(r) > RECENT) {
		(s.hold, s.heading) = (None, None);
	}
	s.ran = Some(field);
	let (yaw, pitch) = if field.wrapping_sub(s.pend_field) <= RECENT { std::mem::take(&mut s.pend) } else { (0.0, 0.0) };
	s.pend = (0.0, 0.0);
	let strafes = strafing();
	if strafes {
		(s.hold, s.heading) = (None, None);
	}
	if crate::smooth_cam::log_on() {
		let e = |o: usize| vec3(&m.ram, b + o).map_or(f32::NAN, |v| elevation(v).to_degrees());
		eprintln!("cam4: game field {field} strafes {strafes} target {:.2} current {:.2}", e(TARGET), e(CURRENT));
	}
	if yaw == 0.0 && pitch == 0.0 && s.hold.is_none() {
		s.heading = None;
		return false;
	}
	let (Some(f), Some(t)) = (vec3(&m.ram, b + FOCUS), vec3(&m.ram, b + TARGET)) else { return false };
	// [C: runs c2_pd41..60] Retail eases a raised target back (~4 % a field + the rate +0x1a4): the mouse's elevation is held.
	let e = elevation(t);
	let h = t[1].atan2(t[0]);
	// [C: run c2h_d200] A camera held into the floor is slid sideways by retail's collision: that held field adopts retail's elevation.
	let slid = s.heading.is_some_and(|w| wrap(w - h).abs() > SLID);
	if let (true, Some(hd)) = (yaw == 0.0 && slid, s.hold) {
		if (e - hd).abs() > 0.1 * hd.abs() + 0.01 {
			s.hold = Some(e);
		}
	}
	let base = s.hold.unwrap_or(e);
	let want = wanted(base, pitch, range(strafes));
	s.hold = (!strafes && (pitch != 0.0 || s.hold.is_some())).then_some(want);
	let d = want - e;
	// [061 XH2] The current offset takes only the tilt asked this field: with `d` it also took what retail had eased off the target, field
	// after field while the mouse turned, and Ratchet sank out of the picture.
	let dc = if rac_engine::devtune::f32("classic_strafe", 1.0) != 0.0 { want - base } else { d };
	let mv = |v: [f32; 3]| elevated(turned(v, -yaw), d);
	for o in [TARGET, CURRENT] {
		// The current offset only follows a field's own mouse motion (it answers at once); held fields leave it to retail's ease.
		if o == CURRENT && yaw == 0.0 && pitch == 0.0 {
			continue;
		}
		let Some(v) = vec3(&m.ram, b + o) else { return true };
		wv3(m, b + o, if o == CURRENT { elevated(turned(v, -yaw), dc) } else { mv(v) });
	}
	s.heading = vec3(&m.ram, b + TARGET).map(|v| v[1].atan2(v[0]));
	if s.hold.is_some() && m.rd32((b + PITCH_RATE) as u32) != 0 {
		m.wr32((b + PITCH_RATE) as u32, 0);
	}
	// [C: runs c13_one_40..42] Retail eases the target from the block's position: the position (and its copy) turns about the focus.
	for o in [OUT, OUT_COPY] {
		let Some(p) = vec3(&m.ram, b + o) else { return true };
		let r = mv([p[0] - f[0], p[1] - f[1], p[2] - f[2]]);
		wv3(m, b + o, [f[0] + r[0], f[1] + r[1], f[2] + r[2]]);
	}
	if !s.logged {
		s.logged = true;
		eprintln!("rac3: camera: Classic mouse turn inside the follow update (block {b:#x})");
	}
	if crate::smooth_cam::log_on() {
		eprintln!("cam4: classic field {field} yaw {:.4} pitch {:.4} heading {:.3} elev {:.2} hold {:?}", yaw, pitch, s.heading.unwrap_or(f32::NAN).to_degrees(), want.to_degrees(), s.hold.map(f32::to_degrees));
	}
	true
}

#[cfg(test)]
mod tests {
	use super::*;

	fn block(m: &mut Mem, b: usize, f: [f32; 3], off: [f32; 3]) {
		wv3(m, b + FOCUS, f);
		wv3(m, b + TARGET, off);
		wv3(m, b + CURRENT, off);
		let p = [f[0] + off[0], f[1] + off[1], f[2] + off[2]];
		wv3(m, b + OUT, p);
		wv3(m, b + OUT_COPY, p);
	}

	fn reset() {
		let mut s = lock();
		*s = Classic { hold: None, heading: None, pend: (0.0, 0.0), pend_field: 0, ran: None, logged: true };
	}

	/// One test (the state is one static): queue + the hand's run, the hold, the decline, the slide and the gap.
	#[test]
	fn the_hand_turns_the_block_by_the_queued_mouse_and_holds_the_elevation() {
		reset();
		let b = 0x1e_5510usize;
		let mut m = Mem::new();
		let f = [365.32, 103.21, 80.59];
		block(&mut m, b, f, [0.0, -4.64, 0.0]);
		// Nothing queued, no hold: declined, nothing written.
		let before_ram = m.ram[b..b + 0x240].to_vec();
		assert!(!super::before(&mut m, b, 10));
		assert_eq!(&m.ram[b..b + 0x240], &before_ram[..]);
		// A 0.3 rad flick right + far past the top: the camera turns clockwise, the elevation stops at the top; the late field says so.
		let late = queue(&m.ram, b, 0.3, 5.0, 11).unwrap();
		assert!((late.yaw + 0.3).abs() < 1e-6 && (late.pitch - ELEV.end()).abs() < 1e-5, "{late:?}");
		assert!(super::before(&mut m, b, 11));
		let t = vec3(&m.ram, b + TARGET).unwrap();
		assert!((elevation(t) - ELEV.end()).abs() < 1e-4 && (t[1].atan2(t[0]) - (-std::f32::consts::FRAC_PI_2 - 0.3)).abs() < 1e-4, "{t:?}");
		assert_eq!(vec3(&m.ram, b + CURRENT), Some(t));
		let out = vec3(&m.ram, b + OUT).unwrap();
		assert!((out[2] - f[2] - t[2]).abs() < 1e-3);
		// Retail pulls the target down and runs a rate: the next field (no mouse) puts the held elevation back, the rate 0, current left alone.
		let held = elevation(t);
		wv3(&mut m, b + TARGET, elevated(t, -0.1));
		m.wr32((b + PITCH_RATE) as u32, (-0.01f32).to_bits());
		let cur = vec3(&m.ram, b + CURRENT);
		assert!(super::before(&mut m, b, 12));
		assert!((elevation(vec3(&m.ram, b + TARGET).unwrap()) - held).abs() < 1e-4);
		assert_eq!((vec3(&m.ram, b + CURRENT), m.rd32((b + PITCH_RATE) as u32)), (cur, 0));
		// Held below the focus, retail's collision lifts and slides it: the hold takes retail's elevation.
		queue(&m.ram, b, 0.0, -1.5, 13);
		assert!(super::before(&mut m, b, 13));
		let tg = vec3(&m.ram, b + TARGET).unwrap();
		wv3(&mut m, b + TARGET, elevated(turned(tg, 0.05), 0.2));
		let lifted = elevation(vec3(&m.ram, b + TARGET).unwrap());
		assert!(super::before(&mut m, b, 14));
		assert!((lock().hold.unwrap() - lifted).abs() < 1e-5);
		// The follow update did not run for a while (a cutscene): the hold is gone, the hand declines.
		assert!(!super::before(&mut m, b, 40));
		// The player let go (release): declined too.
		queue(&m.ram, b, 0.0, 0.1, 41);
		assert!(super::before(&mut m, b, 41));
		release();
		assert!(!super::before(&mut m, b, 42));
		// He strafes: the mouse tilts inside the strafe's heights, nothing is held, and a hold from before is gone.
		block(&mut m, b, f, [0.0, -4.64, 0.0]);
		queue(&m.ram, b, 0.0, 0.1, 43);
		assert!(super::before(&mut m, b, 43) && lock().hold.is_some());
		strafe(true);
		assert!(!super::before(&mut m, b, 44) && lock().hold.is_none());
		queue(&m.ram, b, 0.1, -3.0, 45);
		assert!(super::before(&mut m, b, 45) && lock().hold.is_none());
		assert!((elevation(vec3(&m.ram, b + TARGET).unwrap()) - STRAFE.0).abs() < 1e-4);
		assert!(!super::before(&mut m, b, 46));
		strafe(false);
	}
}
