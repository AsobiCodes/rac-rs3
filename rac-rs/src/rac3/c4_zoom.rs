//! [PC] [b29 C4] Mouse wheel zoom of the follow camera (R&C1's `modcam::ui_zoom`). Facts: the block's boom length
//! is the camera distance the game keeps; the zoom factor `Z` (kept for the session) scales the
//! target and the current offset and the block's position about the focus point so the distance is `boom x Z`, re-applied every field
//! (the game eases it back otherwise). [b35 CAM4] Set INSIDE retail's follow update (`apply`, called by the hand of `cam3_hand.rs`),
//! never from outside; the game thread only takes the notches (`input`). The current offset glides (`EASE`), the target and position jump. Limits: `Z` in `MIN..=MAX`
//! and the distance in `DIST`. A notch is taken from the window only while the follow camera draws (`PLAY`), else the wheel keeps its
//! other meaning (menus step, weapon cycling). Row off = nothing is read, taken or written.
use crate::mouse_turn::{vec3, wv3, CURRENT, FOCUS, OUT, OUT_COPY, TARGET};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};
use std::sync::OnceLock;

/// The boom length word of the block [C].
const BOOM: usize = 0x1ac;
/// Distance factor per notch, the factor's range and the distance's range (metres).
pub const STEP: f32 = 0.9;
pub const MIN: f32 = 0.4;
pub const MAX: f32 = 2.5;
const DIST: std::ops::RangeInclusive<f32> = 1.5..=14.0;
/// The share of the way the current offset goes towards the wanted distance each field.
const EASE: f32 = 0.5;

static Z: AtomicU32 = AtomicU32::new(0x3f80_0000); // 1.0
static NOTCH: AtomicI32 = AtomicI32::new(0);
static PLAY: AtomicBool = AtomicBool::new(false);

/// The zoom factor now (1 = the game's own distance).
pub fn factor() -> f32 {
	f32::from_bits(Z.load(Ordering::Relaxed))
}

/// `z` after `n` notches (+ = in = closer), kept in range.
pub fn stepped(z: f32, n: i32) -> f32 {
	(z * STEP.powi(n)).clamp(MIN, MAX)
}

/// Window thread: a wheel notch (`lines` > 0 = up). True = taken (the follow camera is drawing and the row is on).
pub fn wheel(lines: f32) -> bool {
	if lines == 0.0 || !PLAY.load(Ordering::Relaxed) || !crate::c4_rows::zoom_on() {
		return false;
	}
	NOTCH.fetch_add(if lines > 0.0 { 1 } else { -1 }, Ordering::Relaxed);
	true
}

/// `RAC3_ZOOM_FEED="from-to:notches;.."`: scripted notches per field (+ = in) for hidden test runs.
fn fed(field: u64) -> i32 {
	static F: OnceLock<Vec<(u64, u64, i32)>> = OnceLock::new();
	let f = F.get_or_init(|| {
		let sp = |s: &str| {
			let (r, n) = s.trim().split_once(':')?;
			let (a, b) = r.split_once('-').unwrap_or((r, r));
			Some((a.trim().parse().ok()?, b.trim().parse().ok()?, n.trim().parse().ok()?))
		};
		std::env::var("RAC3_ZOOM_FEED").map(|v| v.split(';').filter_map(sp).collect()).unwrap_or_default()
	});
	f.iter().filter(|s| (s.0..=s.1).contains(&field)).map(|s| s.2).sum()
}

fn len(v: [f32; 3]) -> f32 {
	(v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

fn scaled(v: [f32; 3], k: f32) -> [f32; 3] {
	[v[0] * k, v[1] * k, v[2] * k]
}

/// Game thread, before a field: `play` = the follow camera draws the picture (`mouse_turn::Turn::follow_block`). Takes the window's
/// notches into the factor; writes NO RAM ([b35 CAM4]: the lengths are set inside retail's follow update, `apply`).
pub fn input(play: bool, frozen: bool, field: u64, pc_orbit: bool) {
	if !crate::c4_rows::zoom_on() {
		PLAY.store(false, Ordering::Relaxed);
		return;
	}
	let play = play && !frozen;
	PLAY.store(play, Ordering::Relaxed);
	let n = NOTCH.swap(0, Ordering::Relaxed) + fed(field);
	if n != 0 && play {
		if pc_orbit {
			crate::cam3_hand::wheel(field, n);
			return;
		}
		let z = stepped(factor(), n);
		Z.store(z.to_bits(), Ordering::Relaxed);
		if crate::smooth_cam::log_on() || std::env::var_os("RAC3_ZOOM_FEED").is_some() {
			eprintln!("cam4: zoom field {field} notches {n} factor {z:.3}");
		}
	}
}

/// [b35 CAM4] The hand inside retail's follow update (`cam3_hand.rs`, Smooth and Classic), before retail's code runs on block `b`: the
/// target and the block's position at `boom x Z` from the focus, the current offset `EASE` of the way there (retail then eases, collides
/// and builds the camera from them). False = nothing written (row off, factor 1, lengths already there or not sane).
pub(crate) fn apply(mem: &mut ee_oracle::mem::Mem, b: usize) -> bool {
	let z = factor();
	if !crate::c4_rows::zoom_on() || (z - 1.0).abs() <= 1e-3 {
		return false;
	}
	let base = mem.ram.get(b + BOOM..b + BOOM + 4).map(|w| f32::from_le_bytes(w.try_into().unwrap())).filter(|x| x.is_finite() && (0.5..=30.0).contains(x));
	let (Some(base), Some(f), Some(t), Some(c)) = (base, vec3(&mem.ram, b + FOCUS), vec3(&mem.ram, b + TARGET), vec3(&mem.ram, b + CURRENT)) else { return false };
	let want = (base * z).clamp(*DIST.start(), *DIST.end());
	let (lt, lc) = (len(t), len(c));
	if lt < 0.1 || lc < 0.1 {
		return false;
	}
	let mut wrote = false;
	if (lt - want).abs() > 0.005 {
		let k = want / lt;
		wv3(mem, b + TARGET, scaled(t, k));
		for o in [OUT, OUT_COPY] {
			if let Some(p) = vec3(&mem.ram, b + o) {
				let q = scaled([p[0] - f[0], p[1] - f[1], p[2] - f[2]], k);
				wv3(mem, b + o, [f[0] + q[0], f[1] + q[1], f[2] + q[2]]);
			}
		}
		wrote = true;
	}
	if (lc - want).abs() > 0.005 {
		let lc2 = lc + (want - lc) * EASE;
		wv3(mem, b + CURRENT, scaled(c, lc2 / lc));
		wrote = true;
	}
	wrote
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn notches_step_the_factor_inside_its_range() {
		assert!((stepped(1.0, 1) - 0.9).abs() < 1e-6 && (stepped(1.0, -1) - 1.0 / 0.9 * 1.0).abs() < 0.12);
		assert_eq!(stepped(1.0, 100), MIN);
		assert_eq!(stepped(1.0, -100), MAX);
		assert_eq!(stepped(1.0, 0), 1.0);
	}

	#[test]
	fn the_wheel_is_not_taken_while_no_follow_camera_draws_or_the_row_is_off() {
		assert!(!wheel(0.0) && !wheel(1.0));
	}
}
