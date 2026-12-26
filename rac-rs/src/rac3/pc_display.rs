//! [PC] [b16 O3c] Display mode, Resolution and the picture's shape on the window side (R&C2's `host/display_res.rs` +
//! `host/sys_window.rs display_change`, as free functions: R&C3's host is not R&C2's `App`).
//! - Display mode: `pc_options` `fullscreen` (the Options row and F11 both write it through `options::change`, so the row and the
//!   key agree); borderless fullscreen on the window's monitor, no video mode change.
//! - Resolution (engine viewer/resolution.rs): every frame the engine learns whether the window is fullscreen and lets a row change
//!   come into force (`resolution::settle`); the window's monitor is looked at every 30 frames; windowed, a size in force sets the
//!   window's client area once and centres it on the work area. Desktop leaves the window as it is.
//! - The picture's shape: the shape the game draws for (`View::aspect()` of the newest view, 4:3 or 16:9 from the game's own
//!   projection; also on the vid-comic levels 31..36), else the configured one (RAC3_ASPECT).

use crate::addrs::View;
use winit::event_loop::ActiveEventLoop;
use winit::window::{Fullscreen, Window};

/// Display mode: the `set_fullscreen` argument when the wanted mode (`want`, true = fullscreen) differs from the window's (`is`):
/// borderless fullscreen on the current monitor, or None = back to the window. None = nothing to do.
pub fn display_change(want: bool, is: bool) -> Option<Option<Fullscreen>> {
	(want != is).then(|| want.then_some(Fullscreen::Borderless(None)))
}

/// Every redraw: the window follows the Display mode in force. Returns whether the window is fullscreen afterwards.
pub fn sync_display_mode(w: &Window, test: bool) -> bool {
	let want = crate::options::get().fullscreen_on();
	let is = w.fullscreen().is_some();
	match test_mode_change(display_change(want, is), test) {
		Some(f) => {
			w.set_fullscreen(f);
			want
		}
		None => is,
	}
}

/// `display_change` filtered for a hidden test window: no change there (logged once).
pub fn test_mode_change(change: Option<Option<Fullscreen>>, test: bool) -> Option<Option<Fullscreen>> {
	if test && change.is_some() {
		static ONCE: std::sync::Once = std::sync::Once::new();
		ONCE.call_once(|| eprintln!("rac3: test window: the Display mode is not applied (hidden window)"));
		return None;
	}
	change
}

/// F11 / Alt+Enter: flips the Display mode through the options file (in force at the next redraw by `sync_display_mode`).
/// [b17 F, RV16 B n2] Flips the mode in FORCE (the options), not the window's: two presses before the next redraw flip twice.
pub fn toggle_fullscreen(w: &Window) {
	let full = crate::options::get().fullscreen_on();
	if let Err(e) = crate::options::change(|o| o.fullscreen = Some(!full)) {
		eprintln!("rac3: PC options: cannot save the display mode: {e}");
		// The key still works when the file cannot be written.
		w.set_fullscreen((!full).then_some(Fullscreen::Borderless(None)));
	}
}

pub use rac_engine::display_res::work_area;

pub fn start_size(el: &ActiveEventLoop) -> Option<winit::dpi::PhysicalSize<u32>> {
	rac_engine::display_res::start_size(el, &crate::options::get())
}

pub fn frame(w: &Window, fullscreen: bool, test: bool) {
	rac_engine::display_res::poll_monitor();
	rac_engine::display_res::frame(w, fullscreen, test);
}

/// [b17 F, RV16 B m1] The window areas outside the picture rectangle `rect` (`[x, y, w, h]`) in a `sw` x `sh` window: left / right
/// (pillars) and top / bottom (letterbox) bars, each None when thinner than half a pixel. No allocation.
pub fn bars(sw: f32, sh: f32, rect: [f32; 4]) -> [Option<[f32; 4]>; 4] {
	let [x, y, w, h] = rect;
	let some = |r: [f32; 4]| (r[2] > 0.5 && r[3] > 0.5).then_some(r);
	[some([0.0, 0.0, x, sh]), some([x + w, 0.0, sw - x - w, sh]), some([0.0, 0.0, sw, y]), some([0.0, y + h, sw, sh - y - h])]
}

/// [b17 F, RV16 B m1] Black bars over the native world outside the picture rectangle (a 4:3 vid-comic view in a wider window: the
/// world camera is Hor+ and fills the window, the game frames only the rectangle). Host: after the world camera is known, before
/// the overlay quad. Nothing when the rectangle fills the window.
pub fn push_bars(hud: &mut Vec<rac_engine::overlay::Quad>, sw: f32, sh: f32, rect: [f32; 4]) {
	for r in bars(sw, sh, rect).into_iter().flatten() {
		rac_engine::overlay::rect(hud, r, [0.0, 0.0, 0.0, 1.0]);
	}
}

/// The picture's shape: the newest view's (the game's own projection) else `configured`.
pub fn picture_aspect(view: Option<&View>, configured: f32) -> f32 {
	view.map(View::aspect).filter(|a| a.is_finite() && *a > 0.0).unwrap_or(configured)
}

/// [b22 UW] Does the world fill a window wider than the picture (ultrawide Hor+)? The picture is the widescreen one (the game's 16:9;
/// a 4:3 vid-comic keeps its bars) and the window is more than 1 % wider than it. With an Aspect row shape the Gpu's window is the box
/// (16:9 = no extra width), so a row value keeps today's picture.
pub fn fills(sw: f32, sh: f32, view: Option<&View>, configured: f32) -> bool {
	let a = picture_aspect(view, configured);
	a >= 1.7 && sw > sh * a * 1.01
}

/// The picture rectangle `[x, y, w, h]` in a window `sw` x `sh` for that shape (host.rs `picture_rect`).
pub fn picture_rect(sw: f32, sh: f32, view: Option<&View>, configured: f32) -> [f32; 4] {
	crate::host::picture_rect(sw, sh, picture_aspect(view, configured))
}

#[cfg(test)]
mod tests {
	use super::*;

	/// [b22 UW2] The world fills the sides only for a 16:9 picture in a window more than 1 % wider.
	#[test]
	fn fills_only_for_a_wide_picture_in_a_wider_window() {
		let wide = 16.0 / 9.0;
		assert!(!fills(1920.0, 1080.0, None, wide), "16:9 window: no extra width");
		assert!(!fills(1930.0, 1080.0, None, wide), "within 1 %");
		assert!(fills(2560.0, 1080.0, None, wide), "21:9");
		assert!(fills(3840.0, 1080.0, None, wide), "32:9");
		assert!(!fills(2560.0, 1080.0, None, 4.0 / 3.0), "a 4:3 picture keeps its bars");
		assert!(!fills(1280.0, 1024.0, None, wide), "taller than 16:9");
	}


	/// [b17 F, RV16 B M1] A hidden test window never goes fullscreen; a normal one follows the change.
	#[test]
	fn a_test_window_never_changes_its_display_mode() {
		assert!(test_mode_change(display_change(true, false), true).is_none());
		assert!(test_mode_change(display_change(false, true), true).is_none());
		assert!(matches!(test_mode_change(display_change(true, false), false), Some(Some(_))));
		assert!(test_mode_change(display_change(true, true), false).is_none());
	}

	/// [b17 F, RV16 B m1] Pillars beside a 4:3 picture in 16:9, letterbox bars for a wider picture, none when it fills the window.
	#[test]
	fn bars_cover_only_outside_the_picture() {
		let b = bars(1920.0, 1080.0, [240.0, 0.0, 1440.0, 1080.0]);
		assert_eq!(b[0], Some([0.0, 0.0, 240.0, 1080.0]));
		assert_eq!(b[1], Some([1680.0, 0.0, 240.0, 1080.0]));
		assert!(b[2].is_none() && b[3].is_none());
		let l = bars(1920.0, 1200.0, [0.0, 60.0, 1920.0, 1080.0]);
		assert!(l[0].is_none() && l[1].is_none());
		assert_eq!(l[3], Some([0.0, 1140.0, 1920.0, 60.0]));
		assert!(bars(1920.0, 1080.0, [0.0, 0.25, 1920.0, 1079.5]).iter().all(Option::is_none));
	}

	#[test]
	fn display_mode_changes_only_when_it_differs() {
		assert!(display_change(true, true).is_none());
		assert!(display_change(false, false).is_none());
		assert!(matches!(display_change(true, false), Some(Some(Fullscreen::Borderless(None)))));
		assert!(matches!(display_change(false, true), Some(None)));
	}


	fn view(half: [f32; 2], fx: f32, fy: f32) -> View {
		View { eye: [0.0; 3], basis: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], fx, fy, half }
	}

	#[test]
	fn the_shape_follows_the_newest_view() {
		let cfg = 16.0 / 9.0;
		assert_eq!(picture_aspect(None, cfg), cfg, "no view (front end, vid-comic without a camera): the configured shape");
		// 4:3 projection (a vid-comic level draws 4:3): half 256 x 224 with square focal lengths at 4:3.
		let v = view([256.0, 224.0], 256.0, 256.0 * 224.0 / 192.0);
		assert!((picture_aspect(Some(&v), cfg) - 4.0 / 3.0).abs() < 1e-5);
		let v = view([256.0, 224.0], 256.0, 256.0 * 224.0 / 144.0);
		assert!((picture_aspect(Some(&v), 4.0 / 3.0) - 16.0 / 9.0).abs() < 1e-5);
		let r = picture_rect(1920.0, 1080.0, Some(&view([256.0, 224.0], 256.0, 256.0 * 224.0 / 192.0)), cfg);
		assert_eq!((r[0], r[2]), (240.0, 1440.0));
	}
}
