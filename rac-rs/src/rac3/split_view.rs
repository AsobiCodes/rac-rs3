//! [PC] F10 split view for R&C3 (engine `splitview.rs`, Debug mode): left the console's own picture (what F1 shows, as finely as its row says)
//! without its HUD, right ours; the HUD is ours, once, over both. The keys, divider and labels are the engine's (`splitview::key`).
//! The game thread asks for the console's picture field by field (`field`; engine gsfull/beside.rs draws it beside the overlay of the same
//! field), the window keeps the last ones with the game's camera of their field (`arrived`) and hands the engine the two the shown picture lies
//! between (`frame`): its split_given.rs brings both to the shown camera, so the two halves show the same moment at the same place.
//! Out while there is no world of ours (films, loading, title), with F1 on, with the free camera while a mod runs and the game is held or where the follow camera does not draw (films, rides), and until the card has its programs (some
//! seconds at the first F10 ever on a PC): the whole window is then the one picture there is. Pause: the last picture stays.
//! `RAC_TUNE split_smooth=0`: no picture between two fields on either side (both at the game's even 50).
use crate::addrs::View;
use crate::native::{Picture, picture};
use crate::shared::Shared;
use rac_engine::gsfine::FinePic;
use rac_engine::gsfull::ovl_pipe::GsPipe;
use rac_engine::splitview;
use rac_engine::viewer::{Camera, Gpu, SplitGiven, SplitSide};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use winit::keyboard::KeyCode;

/// A picture this many fields old still stands for the shown field (a field without a picture of its own).
const LATE: u64 = 2;

struct Kept {
	field: u64,
	view: View,
	pic: FinePic,
	/// Drawn from the free camera.
	air: bool,
}

thread_local! {
	static KEPT: RefCell<VecDeque<Kept>> = const { RefCell::new(VecDeque::new()) };
	/// The last state written on the log.
	static SAID: Cell<&'static str> = const { Cell::new(OFF) };
}

const OFF: &str = "off";

/// One line a change.
fn say(now: &'static str, field: u64) {
	if SAID.replace(now) != now {
		eprintln!("split view: {now} (field {field})");
	}
}

/// Once, before a level is made.
pub fn boot() {
	splitview::handed("PS2", "RAC-RS");
}

/// Debug mode was switched off: the split goes too, F10 no longer answers then. A run that asked for it (RAC_SPLIT) keeps it.
fn follow_debug() {
	static WAS: AtomicBool = AtomicBool::new(false);
	let on = crate::p4::debug_on();
	if WAS.swap(on, Ordering::Relaxed) && !on && std::env::var_os("RAC_SPLIT").is_none() {
		splitview::menu_off();
	}
}

/// Game thread, before anything of picture `pic` is produced (`ps2`: F1 shows the console's picture alone).
pub fn field(gs: &GsPipe, shared: &Shared, pic: u64, ps2: bool) {
	follow_debug();
	let on = splitview::active() && !ps2 && picture() == Picture::Native && shared.native_live.load(Ordering::Acquire);
	gs.beside.want(pic, on, Some(crate::retail_ui::scene_rule(pic)));
}

/// Window: the picture that came with field `field`; its camera is the one our world of that field is drawn with.
pub fn arrived(shared: &Shared, field: u64, pic: FinePic) {
	let at = field.saturating_sub(crate::field_lag::view());
	let Some(view) = shared.native.lock().ok().and_then(|s| s.views.iter().rev().find(|v| v.0 == at).map(|v| v.1)) else { return };
	KEPT.with(|k| {
		let mut k = k.borrow_mut();
		k.retain(|x| x.field < field); // a load begins its fields anew
		k.push_back(Kept { field, view, pic, air: crate::director::handed(view.eye) });
		while k.len() > 2 {
			k.pop_front();
		}
	});
}

/// Smoothing between two fields is wanted while the split is on.
pub fn smooth() -> bool {
	!splitview::active() || rac_engine::devtune::f32("split_smooth", 1.0) > 0.5
}

/// Window, before `Gpu::draw`: the left half of this picture (`cam`: our world is in it, seen from `shown`; `making`: the card's programs are).
pub fn frame(g: &mut Gpu, field: u64, shown: Option<&View>, cam: Option<&Camera>, frozen: bool, making: bool) {
	let given = shown.zip(cam).filter(|_| splitview::active()).and_then(|(v, c)| {
		KEPT.with(|k| {
			let k = k.borrow();
			let new = k.back().filter(|n| frozen || (n.field..=n.field + LATE).contains(&field))?;
			// The free camera: only pictures drawn from it (director.rs `hand`), none of them any more once it is off, and with a mod none while the game is held (held_field.rs).
			let fly = rac_engine::devcam::flying();
			if fly != new.air || fly && rac_engine::devcam::frozen() && crate::held_field::out() { return None; }
			let t = crate::smooth::fraction().filter(|_| new.field == field);
			let old = t.and_then(|_| k.iter().find(|o| o.field + 1 == new.field && o.air == new.air));
			let t = if old.is_some() { t.unwrap_or(1.0) } else { 1.0 };
			Some(SplitGiven { newer: side(new, v), older: old.map(|o| side(o, v)), t, at: field as f64 + t as f64, tan_half: c.tan_half })
		})
	});
	let (state, word) = match given.as_ref() {
		_ if !splitview::active() => (OFF, ""),
		Some(_) => ("PS2 picture left, ours right", ""),
		None if cam.is_none() || shown.is_none() => ("out, no world of ours in the picture", ""),
		None if rac_engine::devcam::flying() && rac_engine::devcam::frozen() && crate::held_field::out() => ("out, free camera with the game held and a mod on", "PS2: NOT WITH A MOD WHILE THE GAME IS HELD"),
		None if rac_engine::devcam::flying() => ("out, free camera without a follow camera", ""),
		None if crate::ps2_view::on() => ("out, F1 shows the PS2 picture alone", ""),
		None if making => ("waits, the graphics card makes its programs", "PS2: ONE MOMENT"),
		None => ("waits for the PS2 picture", ""), // a pause page covers the window, a load takes two or three fields
	};
	splitview::waiting(word, crate::debug_keys::hide_debug_text());
	say(state, field);
	if !splitview::active() {
		KEPT.with(|k| k.borrow_mut().clear());
	}
	g.split_give(given);
}

fn side(k: &Kept, shown: &View) -> SplitSide {
	let mut turn = turn(&k.view, shown);
	// The console's pixel lies around its whole number, ours from it on: half a PS2 pixel to the right and down (2 and 1 at 1080p, measured).
	for j in 0..4 {
		turn[0][j] += turn[2][j] * 0.5 / k.view.fx;
		turn[1][j] += turn[2][j] * 0.5 / k.view.fy;
	}
	SplitSide { pic: k.pic.clone(), turn, tan: [k.view.half[0] / k.view.fx, k.view.half[1] / k.view.fy] }
}

/// Rows that take a point of the camera `shown` (right, down, forward, 1) into the camera `to`.
fn turn(to: &View, shown: &View) -> [[f32; 4]; 3] {
	let col = |v: &View, j: usize| -> [f32; 3] { std::array::from_fn(|i| v.basis[i][j]) };
	let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
	let eye = std::array::from_fn(|i| shown.eye[i] - to.eye[i]);
	std::array::from_fn(|i| {
		let axis = col(to, i);
		[dot(axis, col(shown, 0)), dot(axis, col(shown, 1)), dot(axis, col(shown, 2)), dot(axis, eye)]
	})
}

/// Window thread: a key for the engine's split view (Debug mode). F10 toggles it, Shift + F10 its labels; the divider keys (`[` `]` Home
/// `\`) only while it is on (so the game keeps them otherwise), F11 stays full screen and F12 the timer / free camera. True = taken.
pub fn key(k: KeyCode, pressed: bool, repeat: bool) -> bool {
	let own = matches!(k, KeyCode::ShiftLeft | KeyCode::ShiftRight) || k == KeyCode::F10 || (splitview::active() && matches!(k, KeyCode::BracketLeft | KeyCode::BracketRight | KeyCode::Home | KeyCode::Backslash));
	own && splitview::key(k, pressed, repeat)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_point_goes_from_one_camera_into_the_other() {
		let a = View { eye: [0.0; 3], basis: [[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]], fx: 400.0, fy: 600.0, half: [256.0, 224.0] };
		assert_eq!(turn(&a, &a), [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]]);
		// The shown camera one metre further along the view (world y): what is 5 m ahead of it is 6 m ahead of the other.
		let b = View { eye: [0.0, 1.0, 0.0], ..a };
		let r = turn(&a, &b)[2];
		assert_eq!(r[2] * 5.0 + r[3], 6.0);
	}
}
