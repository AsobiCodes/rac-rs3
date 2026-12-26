//! [PC] TEST ONLY: the open window takes over the next run of the test server (rac3/serve.rs). What belongs to one save goes, the renderer stays.
use super::*;
use crate::serve::Next;

/// Once a paint, before it. False: nothing to show, the caller asks again a little later.
pub(super) fn step(app: &mut App) -> bool {
	match crate::serve::take() {
		Some(Next::Shots(s)) => app.shots = Some(s),
		Some(Next::Run { gs, shared, shots, keep, shaders, size }) => {
			// The window takes the order's size like a player's drag of its edge (`Resized`).
			if let (Some((w, h)), Some(g)) = (size, &app.gpu) && g.window.inner_size() != winit::dpi::PhysicalSize::new(w, h) {
				let _ = g.window.request_inner_size(winit::dpi::PhysicalSize::new(w, h));
			}
			if shaders { renderer(app); }
			swap(app, gs, shared, shots, keep)
		}
		None => {}
	}
	if rac_engine::serve::idle() || app.shared.over.load(Ordering::Acquire) {
		std::thread::sleep(std::time::Duration::from_millis(10));
		if let Some(g) = &app.gpu { g.window.request_redraw(); }
		return false;
	}
	true
}

/// Another shader folder: a new renderer on the same device (engine viewer/gpu/again.rs).
fn renderer(app: &mut App) {
	let Some(mut g) = app.gpu.take() else { return };
	app.water.clear(&mut g);
	app.orb = Default::default();
	app.upload = Default::default();
	app.pc = Default::default();
	app.world_on = false;
	crate::serve::kept::gone();
	app.attach(g.again());
}

fn swap(app: &mut App, gs: Arc<GsPipe>, shared: Arc<Shared>, shots: crate::shots::Shots, keep: bool) {
	let Some(g) = app.gpu.as_mut() else { return };
	app.water.clear(g);
	if !keep && (app.world_on || crate::serve::kept::any()) {
		g.leave_level();
		crate::serve::kept::gone();
	}
	app.orb.receive(g, Some((true, false, Vec::new())), None, &shared, 0);
	crate::scene_draw::reset();
	g.hud.clear();
	app.pc.take_hd(g, None, false, true);
	(app.gs, app.shots) = (gs, Some(shots));
	(app.view, app.world_on, app.frame_overlay, app.standalone, app.frozen, app.field) = (None, false, false, false, false, 0);
	app.flight = Default::default();
	app.pause = Default::default();
	app.water = Default::default();
	app.coll = None;
	app.smooth = Default::default();
	app.orb = Default::default();
	app.upload = Default::default();
	app.pc = Default::default();
	let ctx = g.ctx();
	if let Ok(mut s) = shared.native.lock() { s.scene_ctx = Some(ctx); }
	app.shared = shared;
	crate::native::renderer_started(&app.shared);
}
