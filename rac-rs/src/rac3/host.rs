//! The window: shows the emulated PS2 picture of the game (the GS threads' frame as the engine's retail overlay plane, in the
//! middle of the window at the game's picture shape), reads keys and the controller, ends when the game thread ends.

use crate::shared::Shared;
use crate::scene_draw::body64::{self, field_owner};
use rac_engine::gsfull::ovl_pipe::{GsPipe, PriorLayers};
use rac_engine::viewer::pace::Pace;
use rac_engine::viewer::{Camera, Gpu};
use rac_formats::occlusion::Occlusion;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use winit::application::ApplicationHandler;
use winit::event::{DeviceEvent, DeviceId, ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

mod pause_hold;
#[cfg(windows)]
mod responsive;
pub(crate) mod owner;
mod redraw;
mod serving;
mod overlay_upload;
use rac_engine::viewer::profile::{self, Phase};

const IDLE: Camera = Camera { pos: [0.0; 3], yaw: 0.0, pitch: 0.0, tan_half: 0.5, up: [0.0, 0.0, 1.0] };

/// The rectangle of the picture in a window `sw` x `sh` at `aspect` (centred, black bars around it).
pub fn picture_rect(sw: f32, sh: f32, aspect: f32) -> [f32; 4] {
	let (w, h) = if sw >= sh * aspect { (sh * aspect, sh) } else { (sw, sw / aspect) };
	[(sw - w) * 0.5, (sh - h) * 0.5, w, h]
}

/// `RAC3_ASPECT` = `4:3` or `16:9` (default: the 16:9 the cold boot reports to the game).
pub fn aspect_of(v: Option<&str>) -> f32 {
	match v.map(str::trim) {
		Some("4:3") => 4.0 / 3.0,
		_ => 16.0 / 9.0,
	}
}

/// The window title names the picture the run shows.
fn title(pic: crate::native::Picture) -> String {
	let t = crate::build_info::titled(match pic {
		crate::native::Picture::Gs => "Ratchet & Clank 3 (RAC-RS, PS2 picture)",
		crate::native::Picture::Native => "Ratchet & Clank 3 (RAC-RS, native picture; F1 = PS2 picture)",
		crate::native::Picture::Compare => "Ratchet & Clank 3 (RAC-RS, native world alone)",
	});
	if cfg!(feature = "split") { return t; } // [P84 INSTALL]
	t + &crate::debug_keys::title_suffix() // [b29 D]
}

struct Incoming {
	previous: u64,
	mode: crate::native::Picture,
	pic: crate::native::Picture,
	saved: Option<u64>,
	standalone: bool,
	layers: Option<(bool, bool, Vec<rac_engine::gsfull::layer_tris::LayerTri>)>,
	prior: Option<PriorLayers>,
}

struct App {
	gpu: Option<Gpu>,
	gs: Arc<GsPipe>,
	upload: overlay_upload::Upload,
	shared: Arc<Shared>,
	held: HashSet<KeyCode>,
	mouse: [bool; 5],
	pace: Pace,
	redraw: redraw::Redraw,
	mod_art: crate::omni_art::Upload,
	aspect: f32,
	shots: Option<crate::shots::Shots>,
	hidden: bool,
	/// RAC3_PICTURE native / compare: the view of the last GS frame's field and whether a level world is in the renderer.
	view: Option<crate::addrs::View>,
	world_on: bool,
	/// The last GS frame came without the world (the native renderer draws it under the frame).
	frame_overlay: bool,
	/// A model or minigame drawn over the standalone clear. Hold this
	/// decision on all redraws until a new GS picture is available.
	standalone: bool,
	/// The newest emulated picture is a frozen screen (`Frame::frozen`: the vendor, the pause menu).
	frozen: bool,
	flight: crate::director::Flight,
	pause: pause_hold::Hold,
	/// [PC] The window has the focus; the cursor grab of the mouse look (mouse_look.rs).
	focused: bool,
	grab: crate::mouse_look::Grab,
	/// [R3] The level's water (water.rs) and the field of the last GS frame (the scene its water belongs to).
	water: crate::water::Water,
	/// [b17 A] The level's collision (World::coll): the plants follow it every field (veg.rs).
	coll: Option<Arc<rac_formats::physics::World>>,
	field: u64,
	/// The disc image (movies stream from it) and the window's movie side (host_movie.rs).
	iso: String,
	movies: crate::host_movie::MovieHost,
	/// [b16 Q2] When the quit started (quit.rs) and the quick-save notice shown in the title (states.rs `notice`).
	quitting: Option<std::time::Instant>,
	/// [b17 F] quit_app ran once (later events must not run it again).
	quit_done: bool,
	note: Option<String>,
	/// [b16 W] The PC side of a redraw (pc_frame.rs: options poll, display mode, sharp HUD), frame smoothing (smooth.rs) and the
	/// last cursor position for the PC Options page (host/screens.rs).
	pc: crate::pc_frame::PcFrame,
	smooth: crate::smooth::Smooth,
	ui_pos: Option<(f32, f32)>,
	/// [b22 X2] R3-17: the GS world layers drawn natively (orb_layers.rs).
	orb: crate::orb_layers::Layers,
}

/// [b16 M2] The mouse look holds the cursor: not while the PC Options page or the retail Options page is up (the entry and the page
/// are clicked), so the cursor is free there.
fn grab_want(focused: bool, hidden: bool) -> bool {
	if rac_engine::level_gate::shown() || crate::level_gate::asking() { return false; } // [P84 GATE]
	if crate::director::flying() && !rac_engine::devcam::scripted() { return focused && !hidden; } // [b73 D] the free camera looks by mouse
	if !rac_engine::ui::is_open() && rac_engine::omni::input::capture_wanted() { return focused && !hidden && !crate::mod_page::up(); }
	!crate::retail_ui::screens::shown() && !rac_engine::omni::input::mouse_owned() && crate::mouse_look::wanted(focused, hidden) && !rac_engine::ui::is_open() && !owner::current().captures_pointer() && !crate::modern_open::door_up() // [b20 U] the pause root too (its tabs are clicked)
}

/// A level world the game thread loaded (native.rs) goes into the renderer (synchronously: this first stage has no off-thread
/// build, R&C2's is `rac2/host/frame/world_build.rs`).
fn take_world(g: &mut Gpu, shared: &Shared, on: &mut bool, water: &mut crate::water::Water, coll: &mut Option<Arc<rac_formats::physics::World>>, view: &mut Option<crate::addrs::View>) {
	// [P88 MEMORY] A load of another level has begun: the old one goes off the card before the loader fills it again.
	crate::serve::kept::step(g);
	if *on && shared.native.lock().is_ok_and(|s| !s.world_ok && s.world.is_none()) {
		*on = false;
		field_owner::pin(None);
		g.leave_level();
		crate::serve::kept::gone();
	}
	let Some((ready, upload, models)) = shared.native.lock().ok().and_then(|mut s| {
		// The level in the renderer is not the tracker's any more (a new load started): no native world until the new one is in.
		if !s.world_ok && s.world.is_none() {
			*on = false;
		}
		let w = s.world.take()?;
		let (key, reader) = (s.resident, s.moby_level);
		s.bodies.install(key, reader);
		s.world_ok = true;
		let upload = s.upload.take();
		// The first GS frame may not exist yet, especially on a direct restore.
		// Seed its camera here, independently of the field queue.
		if upload.is_some() && s.live { *view = s.views.back().map(|(_, v)| *v); }
		Some((w, upload, s.moby_level))
	}) else {
		// The map stays. Only then: a fault of a map that goes now must not end the game (`missing`).
		if *on { g.shrink_level(); }
		return;
	};
	field_owner::pin(None);
	if let Some(u) = &upload { u.installing(); } // [b159 P11a-1] the game waits for this install, however long it takes
	let t = std::time::Instant::now();
	let streamed = ready.streamed;
	rac_engine::serve::names::taking(true);
	rac_engine::vram_stores::taking(true);
	let mut w = ready.install(g);
	// The loader's scratch bindings belong to the previous upload.
	if crate::shared::review_waits() {
            let ctx = g.ctx();
            if let Ok(mut s) = shared.native.lock() { s.scene_ctx = Some(ctx); }
        } else if let Ok(mut s) = shared.native.lock() { s.scene_ctx = Some(g.ctx()); }
	g.lighting = Some(w.lighting);
	g.level = w.level; // [b18 S2] the engine asks every Looks fn (sun, world shadows, rays, fog, water) with this; it stayed usize::MAX = sunless everywhere
	crate::memory_note::want(); // [P88 MEMORY]
	g.studio_select(w.level,&w.textures);
	g.set_retail_glow(&w.glow); // [R3] the lamps' glow (glow.rs)
	g.set_glow_sky(&crate::glow::sky::of(w.level)); // [b75 FX2] the sky shells' glow (glow_sky.rs, G12)
	if !streamed || !crate::scene_draw::rebind(models) {
		crate::first_picture::level_in(); // [P89]
		crate::scene_draw::reset();
		if crate::native::picture() == crate::native::Picture::Native && crate::scenery::view().is_none() {
			crate::scene_draw::prepare_models(g, shared);
		}
	}
	water.clear(g); // [R3] the old level's water textures
	crate::water_looks::set_level(w.level); // [b17 W] which levels get the enhanced water
	// [b17 A] The plants of this level, planned on a worker thread (veg.rs; none without collision).
	*coll = w.coll.take();
	crate::cam3_hand::terrain(w.level, coll.clone());
	rac_engine::solid::live::here(w.level, w.chunk);
	crate::veg::plan(g, coll.as_ref(), w.terrain, w.shrubs, w.textures, w.ties, w.level);
	if crate::native::picture() != crate::native::Picture::Gs {
		let aspect = g.config.width as f32 / g.config.height.max(1) as f32;
		g.prepare_native_level(view.map(|v| v.camera(aspect)).as_ref());
	}
	*on = true;
	if let Some(ticket) = upload.filter(|_| view.is_some()) {
		shared.native_live.store(true, Ordering::Release);
		ticket.ready();
	}
	rac_engine::serve::names::taking(false);
	rac_engine::vram_stores::taking(false);
	eprintln!("rac3-play: native: level {} in the renderer ({:.2} ms)", w.level, t.elapsed().as_secs_f64() * 1000.);
}

fn arriving(g: &mut Gpu, w: f32, h: f32, black: bool) {
	static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
	let time = START.get_or_init(std::time::Instant::now).elapsed().as_secs_f32();
    if black {
        g.hud.clear();
        rac_engine::overlay::rect(&mut g.hud, [0., 0., w, h], [0., 0., 0., 1.]);
    }
    let art = black || g.has_retail_overlay();
	rac_engine::viewer::gpu::arrival::draw(&mut g.hud, w, h, art, time);
}

fn movie_frame(g: &mut Gpu, movies: &mut crate::host_movie::MovieHost, iso: &str, shared: &Shared, shots: Option<&crate::shots::Shots>, flat: bool, slots: [Option<usize>; 4]) -> bool {
	let (playing, shot) = movies.step(g, iso, crate::host_movie::pad_now(shared));
	if playing { movie_ui(g, slots); }
	if rac_engine::viewer::pace::presentation_fixes() {
		rac_engine::viewer::fgen_follow::set_flat_picture(flat || playing || rac_engine::splitview::active()); // [FG] a made-up frame would hold the split's left half still
	}
	if let (Some(shots), Some((i, n))) = (shots, shot.filter(|_| playing)) {
		if let Some(img) = g.draw(&IDLE, true) { shots.save_movie(i, n, &img); }
	}
	playing
}

impl App {
	/// [b16 Q2] quit.rs: the game thread finishes its card save first; the window keeps drawing meanwhile.
	fn begin_quit(&mut self) {
		if self.quitting.is_none() {
			field_owner::stop(&self.shared, true);
			field_owner::pin(None);
			crate::movie::abort();
			self.shared.quit_req.store(true, Ordering::Relaxed);
			self.quitting = Some(std::time::Instant::now());
		}
	}

	/// [b16 Q2] A quit asked by a menu row; then the end once the game thread is over or `quit::HOST_WAIT` passed. True: ended.
	fn quit_step(&mut self, el: &ActiveEventLoop) -> bool {
		if rac_engine::quit::take() {
			self.begin_quit();
		}
		if self.quit_done {
			return true;
		}
		let Some(t) = self.quitting else { return false };
		if !crate::quit::host_done(self.shared.over.load(Ordering::Relaxed), t.elapsed()) {
			return false;
		}
		self.shared.quit.store(true, Ordering::Relaxed);
		rac_engine::quit::quit_app(|| el.exit());
		self.quit_done = true;
		true
	}

	fn redraw(&mut self, el: &ActiveEventLoop) {
		if self.quit_step(el) {
			return;
		}
		if self.shared.over.load(Ordering::Relaxed) || self.gs.dead.load(Ordering::Relaxed) {
			el.exit();
			return;
		}
		self.paint();
	}

	fn incoming(&mut self) -> Option<Incoming> {
		let g = self.gpu.as_mut()?;
		// [b16 W] Options file poll (once per redraw, inside `begin`), Display mode, Resolution, the sharp HUD's target; then the
		// Controls / mouse / glyph rows' changes into the file.
		profile::frame_start();
		let previous = self.field;
		self.pc.begin(g, self.view.as_ref(), self.aspect, self.hidden, self.shared.emu.load(Ordering::Relaxed)); // [b18 F3] F1 flip
		crate::options::write_extras(crate::pc_controls::tick());
		// [b16 M2] The cursor is free while the PC page or the retail Options page is up (the entry and the page are clicked).
		self.grab.update(&g.window, grab_want(self.focused, self.hidden));
		rac_engine::omni::input::note_captured(self.grab.active());
		let available = (self.world_on && self.view.is_some() || crate::director::console_pose().is_some()) && (!self.hidden || rac_engine::devcam::scripted()); // [b73 D] a fed free camera flies in a hidden run; with F1 the game draws the PS2 picture from it
		let (b, s) = self.flight.poll(&mut self.held, &mut self.mouse, available, self.focused,
			self.frozen || crate::host_screens_sub3::shown()); // [b17 F] menus read the standard layout
		self.shared.pad.store(crate::input::pack(crate::upgrade::big::buttons(crate::upgrade::big::From::Window, b), s), Ordering::Relaxed);
		rac_engine::gscap_guard::frame();
		let mode = crate::native::picture(); // RAC3_PICTURE
		refresh_title(g, mode, &mut self.note);
		profile::lap(Phase::Input);
		let mut saved = None;
		let mut standalone = self.standalone;
		let mut layers = None;
		let mut prior = None;
		let carry = mode == crate::native::Picture::Native && self.world_on && self.frame_overlay
			&& !self.frozen && crate::orb_layers::want_prior();
		if let Some((mut f, skipped)) = self.gs.take_with_prior(carry) {
			prior = skipped;
			layers = Some((f.overlay, f.frozen, std::mem::take(&mut f.layers))); // [b22 X2]
			self.upload.put(g, &f, &mut self.smooth);
			if let Some(p) = f.beside.take() { crate::split_view::arrived(&self.shared, f.field, p); } // F10
			let glow = rac_engine::gsfull::gs_bloom::take_glow(f.field); g.set_retail_overlay_glow(f.w, f.h, glow.as_ref().filter(|p| f.overlay && p.0 == f.w && p.1 == f.h).map(|p| &p.2[..])); // [b75 GL] the overlay's glow sources (engine gs_bloom.rs `ovl_glow`)
			// A field the game draws no level in (the vendor, a minigame: `Frame::no_world`) is the emulated picture over black.
			self.frame_overlay = f.overlay && !f.no_world;
            if !self.frame_overlay {self.shared.first_world.skip(f.field);}
			self.frozen = f.frozen;
			self.shared.frozen.store(f.frozen, Ordering::Relaxed);
			self.field = f.field;
			self.pc.sight.receive(&self.shared.aim, f.field);
			standalone = f.no_world;
			self.standalone = standalone;
			self.smooth.arrived(f.field);
			// [b16 O3c] The sharp HUD picture (kept while no new GS picture comes; cleared with HUD Original).
			self.pc.take_hd(g, f.hd.take(), f.frozen, f.no_world);
			if let Some(sh) = self.shots.as_mut() {
				if sh.maybe_save(f.field, f.w, f.h, &f.rgba, self.gs.capture.get()) {
					saved = Some(f.field);
				}
				sh.arrived(f.field, saved.is_some()); // [b72 W2] RAC3_CAPTURE_REDRAWS
			}
			if mode != crate::native::Picture::Gs {
				// No camera block (front end, flight, unknown level): no view, the whole emulated picture shows.
				self.view = self.shared.native.lock().ok().and_then(|s| if s.live { s.view_at(f.field.saturating_sub(crate::field_lag::view())).or(self.view) } else { None });
				crate::scene_draw::note_field(f.field, self.frame_overlay && mode == crate::native::Picture::Native); // [R3W6], field_lag.rs
			}
		}
		if mode != crate::native::Picture::Gs {
			let _world = profile::span("r3_world");
			take_world(g, &self.shared, &mut self.world_on, &mut self.water, &mut self.coll, &mut self.view);
			// [R3] the game's water surfaces (VU1 program 10's input): [b73 F] taken below, once the shown view is known
		}
		// What this frame shows: F1 flips with the picture that arrived (ps2_view.rs), never over a picture made for the other side.
		let pic = match crate::ps2_view::shown(self.field) {
			true if crate::ps2_view::beside() => crate::native::Picture::Compare,
			true => crate::native::Picture::Gs,
			false => mode,
		};
		if body64::enabled() {
			if field_owner::ending(&self.shared) {
				field_owner::stop(&self.shared, true);
				field_owner::pin(None);
			} else if layers.is_some() {
				let overlay = self.frame_overlay && mode == crate::native::Picture::Native;
				let supported = self.world_on && self.view.is_some() && !standalone && !self.frozen
					&& crate::scenery::view().is_none() && pic != crate::native::Picture::Gs
					&& (overlay || pic == crate::native::Picture::Compare);
				field_owner::arrive(&self.shared, self.field, supported, overlay);
			}
		}
		Some(Incoming { previous, mode, pic, saved, standalone, layers, prior })
	}

	fn paint(&mut self) {
		if rac_engine::serve::on() && !serving::step(self) { return; }
		let Some(Incoming { previous, mode, pic, saved, standalone, layers, prior }) = self.incoming() else { return };
		let Some(g) = self.gpu.as_mut() else { return };
		if crate::level_gate::paint(g, &self.shared) { self.redraw.frame(&g.window, self.field); return; } // [P84 GATE]
		let fixes = rac_engine::viewer::pace::presentation_fixes();
		let strict = crate::retail_ui::locked(self.field);
        if fixes || strict { g.ui_gpu.discard_pending_page(); }
		let shop = (pic == crate::native::Picture::Native).then(|| crate::modern2_vendor::picture(self.field)).flatten();
        let pending_offer = shop.is_none() && self.frozen && crate::pause_root::draw::restored_offer(self.field);
		// Select the picture source before pushing either retail plane or its promoted effects.
		let native = shop.is_none() && pic == crate::native::Picture::Native && self.world_on && self.view.is_some();
		let replace = self.pause.reserve(self.field, native);
		let scenery = crate::scenery::view().is_some();
		let show_layers = !scenery && !replace && native && self.frame_overlay;
		g.adapt_dlss_input(show_layers && !self.frozen);
		let packets = profile::span("r3_packets");
		// [b73 M3] Under the modern pause the world's layers (level 7 lava, glass) stay as they were: feeding the opener's unfrozen fields with
		// no view cleared them (`Stream::update` -> Clear), and the frozen fields after only hold.
		let layers = layers.filter(|_| !replace);
		let gap = previous.checked_add(2) == Some(self.field) && show_layers && !self.frozen
			&& self.orb.can_recover(previous, g.level);
		self.orb.receive(g, layers, self.view.as_ref().filter(|_| show_layers), &self.shared, self.field);
		// [b16 O3b] Frame smoothing (smooth.rs): the camera between the field before the newest and the newest; the GS overlay follows it.
		// `native` runs every redraw (with `on` false it resets the mobies' blend before scene_draw::frame).
		drop(packets);
		if fixes { rac_engine::viewer::frame_clock::frame_started(); }
		let smooth_on = crate::options::smoothing() && !self.frozen && crate::split_view::smooth();
		let vfield = self.field.saturating_sub(crate::field_lag::view());
		let display_step=if self.hidden {self.shots.as_ref().and_then(|sh|sh.display_step(self.field,saved.is_some()))}else{None};
        let (shown, warp) = if pic == crate::native::Picture::Gs {
			(self.view, self.smooth.ps2(&self.shared, vfield, smooth_on))
		} else {
			self.smooth.native(&self.shared, vfield, self.view, smooth_on && self.world_on && self.frame_overlay, !self.frozen && self.world_on && self.frame_overlay,display_step.map(|i|i as f32/3.)) // [b20 C] late look
		};
		let mut cut = false;
		if !scenery && mode != crate::native::Picture::Gs {
			crate::native::tie_frame(g, &self.shared, vfield, self.frozen, &mut cut);
			g.reserved_lights = crate::dynlights::reserved_now(g.level as i32); // [b76 GX, G11] code-set light slots 12..15 (gold bolts)
		}
		if gap {
			self.orb.recover(&self.shared, g.level, self.field, prior, self.view.filter(|_| smooth_on && !cut));
		}
		g.set_retail_overlay_warp(warp);
		self.shared.native_live.store(self.world_on && self.view.is_some(), Ordering::Release);
		// [b18 R2 / b19 F] Water / Waves / World shadows greyed where they do nothing on the level in the window; no level world (title,
		// a load, the PS2 picture) = none greyed (review 18 B M1). Writes the dims only when the answer changes.
		crate::opt_rows_water::follow((self.world_on && self.view.is_some()).then_some(g.level));
		let (sw, sh) = (g.config.width as f32, g.config.height as f32);
		self.mod_art.frame(g);
		profile::lap(Phase::Post);
		crate::nm1_slots::offer(0);
		g.hud.clear();
		g.ui_gpu.clear_world_hud(); // A missed present or a reveal can bypass ui_pass.
		// Native mode draws the world only under a world-less GS frame (a full frame covers the window anyway).
		let shown = self.flight.view(shown, &self.held, self.field); // [b73 D] free camera (engine devcam) + the RAC3_FREECAM feed
		if !scenery && mode != crate::native::Picture::Gs {
			// [R3] the game's water surfaces; [b73 F] R3-LIQUID-FLICKER: the ones the game cut to its camera re-cut for the shown view
			self.water.field(g, self.field, shown.as_ref().map(crate::water::cam_of));
		}
		let cam = shown.filter(|_| self.world_on && pic != crate::native::Picture::Gs && (self.frame_overlay || replace || (strict && native && !standalone) || pic == crate::native::Picture::Compare)).map(|v| v.camera(sw / sh.max(1.0)));
        let cam=cam.map(|c|rac_engine::viewer::studio::snapshot::compare_camera(c,self.field));
		if rac_engine::gsfull::gs::trace32(self.field) && let Some(c) = cam.as_ref() {
			static DISPLAY: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
			let index = DISPLAY.fetch_add(1, Ordering::Relaxed);
			eprintln!("E32 display={index} f={} view={vfield} prev={} alpha={:?} eye={:?} yaw={} pitch={} up={:?} tan_half={} aspect={}",
				self.field,vfield.saturating_sub(1),crate::smooth::fraction(),c.pos,c.yaw,c.pitch,c.up,c.tan_half,sw/sh);
		}
        // The camera decision is final. Issue the one pending request before
        // overlay preparation, so HUD and poses can both overlap acquisition.
        if !scenery && cam.is_some() { g.prepare_window_image(); }
		let rect = crate::pc_display::picture_rect(sw, sh, self.view.as_ref(), self.aspect);
		let wide = cam.is_some() && crate::pc_display::fills(sw, sh, self.view.as_ref(), self.aspect);
		crate::uw_cull::set_window(wide.then(|| sw / sh.max(1.0)));
		if cam.is_none() {
			rac_engine::overlay::rect(&mut g.hud, [0.0, 0.0, sw, sh], [0.0, 0.0, 0.0, 1.0]);
		} else if !wide {
			crate::pc_display::push_bars(&mut g.hud, sw, sh, rect);
		}
		if !scenery && shop.is_none() && !(replace && cam.is_some()) && g.has_retail_overlay() && (pic != crate::native::Picture::Compare || cam.is_none()) {
			self.pc.push_retail(g, sw, sh, rect, wide);
			g.set_glow_overlay_rect([rect[0] / sw.max(1.0), rect[1] / sh.max(1.0), (rect[0] + rect[2]) / sw.max(1.0), (rect[1] + rect[3]) / sh.max(1.0)]); // [b75 GL] where the overlay's glow sources lie
		}
		let first_sight = g.hud.len();
		if let Some(c) = cam.as_ref().filter(|_| show_layers && !self.frozen) {
			self.pc.sight.draw(g, rect, c);
		}
		let sight_slots: [Option<usize>; 4] = std::array::from_fn(|i| g.hud.get(first_sight+i).filter(|q| q.corners.is_some()).map(|q| q.tex));
		if pic == crate::native::Picture::Native && cam.is_none() && (self.shared.arriving.load(Ordering::Acquire) || (native && !g.has_retail_overlay())) { arriving(g, sw, sh, strict); }
		let movie_up = movie_frame(g, &mut self.movies, &self.iso, &self.shared, self.shots.as_ref(),
			pic != crate::native::Picture::Native || cam.is_none(), sight_slots);
		// Compare / native: the window picture (native world, in native mode with the GS overlay) of the field whose GS picture was just saved.
		// Hidden audits also need the world-less menu presentations.
        let audit_all = self.hidden && self.shots.is_some()
            && std::env::var_os("RAC_E41_ALL_VIEWS").is_some();
        let shot_capture = saved.is_some() && pic != crate::native::Picture::Gs && (audit_all || cam.is_some() || standalone || crate::modern2_title::picture(self.field) || crate::modern2_save::picture(self.field) || shop.is_some()); // [b73 C] + the world-less Challenge Save page
		let qshot = crate::quick_keep::take_shot(); // [b22] the screenshot of a quick save (quick_keep.rs)
		let mark = rac_engine::diag::shot_due();
		// [b72 W2] RAC3_CAPTURE_REDRAWS: the in-between redraws of a saved field (frame smoothing's place > 0), native world only.
		let redraw_shot = if saved.is_none() && (audit_all || cam.is_some()) && pic != crate::native::Picture::Gs { self.shots.as_mut().and_then(|s| s.redraw_due()) } else { None };
		let capture = shot_capture || qshot.is_some() || mark || redraw_shot.is_some() || crate::upgrade::big::filming();
		profile::lap(Phase::Hud);
		rac_engine::viewer::set_complete_polys(rac_engine::devtune::f32("whole_polys", 1.) > 0.5); // our camera comes nearer to glass than the game's: whole clipped polygons, no wedge left out (as R&C1 / R&C2)
		g.set_clip_view(cam.as_ref().map(|c| (c, sw / sh.max(1.0)))); // before the props: the shadow volumes are cut for this view
		let mut shot = crate::first_picture::Draw::new(self.field, cut, cam.is_some() && !movie_up && !self.frozen);
		if !scenery && let Some(c) = cam.as_ref() {
			crate::scene_draw::frame(g, &self.shared, self.coll.as_deref(), &mut shot);
			profile::lap(Phase::Props); // [R3W6] this field's mobies as props, [b17 A] plants
			let smoke = self.orb.prepare(g, shown.as_ref(), &self.shared);
			crate::fx_lights::frame(g, &self.shared, self.field, c, self.coll.as_deref(), &smoke);
			self.orb.apply(g, &smoke);
		}
		// [b18 S2] The Enhanced passes (Lighting Enhanced: sun shadows, AO, GI, fog, rays) run only over the world the engine draws (as
		// R&C2's host/frame.rs); never set before, so `post_on` was false and no Enhanced pass ever ran on R&C3.
		profile::lap(Phase::Upload);
		g.modern_ok = cam.is_some();
		hud_overlays(g, sw, sh, rect[1], cam.is_some() && shop.is_none() && !movie_up, self.field);
		profile::meter_draw(&mut g.hud, sw, sh);
		crate::memory_note::draw(&mut g.hud, sw, sh);
		crate::mods_note::draw(&mut g.hud, sw, sh);
		draw_pages(g, shop, &mut self.pause, self.field, cam.is_some(), movie_up, &self.iso);
		// The modern UI pass draws last. A script that actively owns this
		// modal frame already rendered its grid above the world.
		if crate::omni_pc::modal() && !crate::mod_page::draw(g, &self.iso) { g.ui_gpu.set_scene(Vec::new()); }
		finish_sights(g, sight_slots, movie_up || self.pause.display_only(), show_layers && !self.frozen && self.pc.sight.opening());
		let words = rac_engine::achievements::toast_words();
		if !words.is_empty() { g.ui_gpu.append_world_hud(words); }
		crate::save_note::draw(g, cam.is_some() && !movie_up && !self.pause.display_only());
		if show_layers && !self.frozen && self.gs.boundary_hud(self.field) { boundary_hud(g, self.field); }
        let page = Presentation {
            field: self.field, strict, movie: movie_up, frozen: self.frozen, held: self.pause.display_only(),
            overlay: self.frame_overlay, show_layers, world: cam.is_some(), standalone: standalone && native,
        };
        page.finish(g, cam.as_ref(), &self.iso, capture && self.hidden, redraw_shot.map_or(0,|(_,i)|i), vfield);
		let img = self.present(page, shot, pic, pending_offer, shown.as_ref(), cam.as_ref(), capture);
		if let (Some(p), Some(i)) = (qshot, img.as_ref()) { crate::quick_keep::save_png(p, i); }
		if let (Some(field), Some(img), Some(shots)) = (saved.filter(|_| shot_capture), img.as_ref(), self.shots.as_ref()) {
			shots.save_native(field, img);
		}
		if let (Some((field, i)), Some(img), Some(shots)) = (redraw_shot, img.as_ref(), self.shots.as_ref()) {
			shots.save_redraw(field, i, crate::smooth::fraction(), img);
		}
		crate::upgrade::big::film(img.as_ref());
		if mark { rac_engine::diag::shot(img); }
		self.end_picture(page, previous, display_step, saved);
	}

	fn present(&mut self, page: Presentation, shot: crate::first_picture::Draw, pic: crate::native::Picture,
		pending_offer: bool, shown: Option<&crate::addrs::View>, cam: Option<&Camera>, capture: bool) -> Option<rac_engine::render::Image> {
		let g = self.gpu.as_mut()?;
        let gate=&self.shared.first_world;
        let before=(gate.candidate(self.field, cam.is_some(), self.frame_overlay)).then(||g.settled_presents());
        let incomplete = page.incomplete(g, pic, pending_offer, self.pc.sight.opening())
            || shot.holds();
        // [P91] The overwrite question of the slot page counts as seen only once its picture was really presented, in a window in use.
        let asked = Some(crate::nm1_slots::offered()).filter(|&q| q != 0 && !incomplete && (self.hidden || g.window.has_focus()) && !crate::omni_pc::modal())
            .map(|q| (q, g.settled_presents()));
        crate::split_view::frame(g, self.field, shown, cam.filter(|_| !page.movie), self.frozen, self.gs.beside.making()); // F10
        let img = if incomplete {
            if rac_engine::draw_gate::diagnostic() { eprintln!("handoff42 pending field={}", self.field); }
            gate.skip(self.field);
            None
        } else { rac_engine::viewer::filmstrip::note(cam, self.field, crate::smooth::fraction()); g.draw(cam.unwrap_or(&IDLE), capture) };
        if before.is_some_and(|n|g.settled_presents()!=n) {gate.presented(self.field);}
        gate.drew(self.field);
        if let Some((q, _)) = asked.filter(|&(_, n)| g.settled_presents() != n) { crate::nm1_slots::presented(q); }
		img
	}

	fn end_picture(&mut self, page: Presentation, previous: u64, display_step: Option<u32>, saved: Option<u64>) {
		let Some(g) = self.gpu.as_ref() else { return };
		let movie_up = page.movie;
		rac_engine::viewer::build_gate::frame(page.world && !self.frozen && !movie_up, self.field); // [P89]
		let after = crate::frame_metrics::finish(previous, self.field, self.world_on.then_some(g.level), self.frozen, movie_up);
		let done=match display_step {
            Some(0|1) if page.world=>None,
            Some(2)=>Some(self.field),
            _=>saved,
        };
        if let (Some(field), Some(c)) = (done, self.gs.capture.get()) { c.finish(field); }
		if !page.world && !movie_up { rac_engine::viewer::pace::page_rate(&g.window); } // [P89]
		if !self.hidden { self.pace.wait(&g.window, g.config.present_mode == wgpu::PresentMode::Fifo, false); }
		self.redraw.frame(&g.window, self.field);
		crate::frame_metrics::mark_tail(after);
	}
}

// Attaching the sharp texture and using it are separate decisions. Keep
// its upload and content sequence valid even on an excluded presentation.
fn boundary_hud(g: &mut Gpu, field: u64) {
    let ready = g.ui_gpu.world_plates_ready();
    // This exact field already passed the producer's live panel membership test.
    // A modal redisplay must never uncover the excluded copy beneath it.
    g.hud.retain(|q| q.tex != rac_engine::viewer::targets::RETAIL_HD_TEX);
    if rac_engine::draw_gate::diagnostic() {
        eprintln!("boundary39 present={field} ready={ready}");
    }
}

fn movie_ui(g: &mut Gpu, slots: [Option<usize>; 4]) {
	g.ui_gpu.clear_world_hud();
	finish_sights(g, slots, true, false);
	if crate::pause_root::draw::enabled() && !rac_engine::ui::is_open() {
		g.ui_gpu.orbit.close();
		g.ui_gpu.set_scene(Vec::new());
	}
}

#[derive(Clone, Copy)]
struct Presentation {
    field: u64,
    strict: bool,
    movie: bool,
    frozen: bool,
    held: bool,
    overlay: bool,
    show_layers: bool,
    world: bool,
    standalone: bool,
}

impl Presentation {
    fn finish(self, g: &mut Gpu, cam: Option<&Camera>, iso: &str, trace: bool, redraw: u32, vfield: u64) {
        let Self { field, strict, movie: movie_up, frozen, held, overlay, .. } = self;
        let (sw, sh) = (g.config.width as f32, g.config.height as f32);
		if strict && (cam.is_some() || self.standalone) && !movie_up && !g.ui_gpu.orbit.scheduled()
            && !rac_engine::ui::is_open() && !rac_engine::achievements::is_open() && !crate::omni_pc::modal()
            && (!frozen || held || crate::pause_root::paused())
            && !crate::orbit_passage::loading(field) {
            crate::retail_ui::world_hud(g,field);
        }
        crate::orbit_passage::bridge(g, field, movie_up);
        if !movie_up { crate::pc_save::draw(g,field); }
        profile::lap(Phase::Hud);
        crate::director::draw(&mut g.hud, sw, sh, g.level as u32, field); // [b73 D] Debug mode: readout, help, notice, planet list
		crate::upgrade::frame(g, iso, field, !overlay); // [b71 A] weapon upgrade reveal (drawn first in the HUD pass)
		if trace && std::env::var_os("RAC_E30_DISPLAY").is_some() && let Some(c)=cam{
            let i=redraw;
            eprintln!("E30 display field={} redraw={} view={} prev={} alpha={:?} eye={:?} yaw={} pitch={} up={:?} tan_half={} aspect={}",
                field,i,vfield,vfield.saturating_sub(1),crate::smooth::fraction(),c.pos,c.yaw,c.pitch,c.up,c.tan_half,sw/sh);
        }
    }

    fn incomplete(self, g: &Gpu, pic: crate::native::Picture, pending_offer: bool, opening: bool) -> bool {
        let Self { field, strict, movie: movie_up, frozen, held, overlay, show_layers, world, .. } = self;
        if rac_engine::draw_gate::diagnostic(){
            use rac_engine::viewer::targets::{RETAIL_HD_TEX, RETAIL_OV_TEX};
            eprintln!("panel38 planes={} hd={} ov={} layers={show_layers}",field,
                g.hud.iter().filter(|q|q.tex==RETAIL_HD_TEX).count(),g.hud.iter().filter(|q|q.tex==RETAIL_OV_TEX).count());
            eprintln!("panel38 present={} overlay={} cam={} paused={} scheduled={} frozen={}",field,overlay,world,crate::pause_root::paused(),g.ui_gpu.orbit.scheduled(),frozen);}
        // Advance producer and capture acknowledgements on a transition
        // without presenting an empty shell. The next redraw can already
        // have a complete page for this same field.
        !strict && pic == crate::native::Picture::Native && crate::pause_root::draw::enabled()
            && crate::modern2_style::orbit() && !movie_up && !rac_engine::ui::is_open()
            && !rac_engine::achievements::is_open() && !crate::omni_pc::modal()
            && !g.ui_gpu.orbit.scheduled() && !g.ui_gpu.scene().is_some_and(|s| !s.is_empty())
            && (pending_offer || held
                || (world && crate::pause_root::paused() && !opening
                    && !frozen && !owner::current().captures_pointer())
                || crate::upgrade::awaiting_model(field))
    }
}

fn draw_pages(g: &mut Gpu, shop: Option<std::sync::Arc<rac_engine::vendor_page::Facts>>,
	pause: &mut pause_hold::Hold, field: u64, world: bool, movie: bool, iso: &str) {
	if movie && crate::pause_root::draw::enabled() && !rac_engine::ui::is_open() {
		// Invalidate the mouse targets even on the first repeated movie field.
		owner::Owner::Vendor.draw(|| crate::host_screens_sub3::page(g, None, iso));
		return;
	}
	if !owner::Owner::Vendor.draw(|| crate::host_screens_sub3::page(g, shop, iso)) {
		crate::host_screens::step(g, world, field);
	}
	if crate::retail_ui::locked(field) {
        crate::retail_ui::validate_page(g, field);
        crate::retail_ui::pages::handoff(g,field);
    }
    pause.finish(field, world, &mut g.ui_gpu);
    crate::orbit::finish(g, world && !movie, iso, pause.display_only(), field);
	crate::orbit_passage::draw(g, field, movie, pause.display_only());
	crate::orbit_c11::draw(g, field, movie);
	crate::orbit_c13::draw(g, field, movie);
    if crate::retail_ui::locked(field) { crate::retail_ui::validate_page(g, field); }
    crate::retail_ui::draw(g,field,movie);
	crate::level_gate::question(g); // [P84 GATE]
}

fn hud_overlays(g: &mut Gpu, sw: f32, sh: f32, bar: f32, world: bool, field: u64) {
	let start = g.hud.len();
	let opts = crate::hud_layout::Opts::of(&crate::options::get());
	rac_engine::ui::popup::configure(opts.corners, opts.scale);
	rac_engine::achievements::toast_slant((world && crate::native_hud::enabled() && crate::modern2_style::orbit()).then(|| crate::l10n::word(&[
		"ACHIEVEMENT", "SUCC\u{c8}S", "ERFOLG", "LOGRO", "OBIETTIVO"])));
	crate::ach::draw(&mut g.hud, sw, sh, world, field);
	let timer = g.hud.len();
	crate::ls_timer::draw(&mut g.hud, sw, sh);
	if !crate::native_hud::enabled() || !world || sh <= 0. { return; }
	// The upgrade card also comes from ach::draw, but lives below the centre.
	let toast = g.hud[start.min(timer)..timer].iter().filter(|q| q.rect[1] < sh * 0.5)
		.map(|q| q.rect[1]+q.rect[3]).fold(0., f32::max);
	let splits = g.hud[timer..].iter().map(|q| sh-q.rect[1]).fold(0., f32::max);
	g.ui_gpu.hud_clearance([toast/sh, splits/sh, bar/sh]);
}

fn finish_sights(g: &mut Gpu, slots: [Option<usize>; 4], covered: bool, opening: bool) {
	if !crate::native_hud::enabled() || !crate::modern2_style::orbit() { return; }
	if covered || g.ui_gpu.orbit.scheduled() || crate::omni_pc::modal()
		|| (!opening && crate::pause_root::paused()) || rac_engine::ui::is_open()
		|| rac_engine::achievements::is_open() || owner::current().captures_pointer() {
		g.ui_gpu.clear_world_hud();
		if rac_engine::draw_gate::diagnostic(){eprintln!("panel38 cleared covered={covered}");}
        g.hud.retain(|q| !slots.contains(&Some(q.tex)));
	}
}

impl App {
	fn open_window(&self, el: &ActiveEventLoop, visible: bool) -> Arc<Window> {
		let mut attrs = Window::default_attributes().with_title(title(crate::native::picture())).with_inner_size(winit::dpi::LogicalSize::new(1280, 720));
		// [b16 O3c] The Resolution row's window size (a hidden test window takes RAC_TEST_SIZE below).
		if let Some(s) = crate::pc_display::start_size(el) {
			attrs = attrs.with_inner_size(s);
		}
		if self.hidden {
			attrs = attrs.with_active(false).with_position(winit::dpi::PhysicalPosition::new(-32000, -32000));
			if let Some((w, h)) = std::env::var("RAC_TEST_SIZE").ok().and_then(|v| v.split_once('x').and_then(|(a, b)| Some((a.trim().parse::<u32>().ok()?, b.trim().parse::<u32>().ok()?)))) {
				attrs = attrs.with_inner_size(winit::dpi::PhysicalSize::new(w, h));
			}
			#[cfg(windows)]
			{
				use winit::platform::windows::WindowAttributesExtWindows;
				attrs = attrs.with_skip_taskbar(true);
			}
		}
		let window = Arc::new(el.create_window(attrs.with_visible(visible)).expect("window"));
		rac_engine::runlog::set_window(&window);
		rac_engine::ui::kit::skin2::set_box16(true); // [b30 PF] modern pages: frame in a centred 16:9 box on wide windows
		window
	}

	fn attach(&mut self, mut g: Gpu) {
		let window = g.window.clone();
		rac_engine::viewer::gpu::renderer::start_done();
		if crate::native::picture() != crate::native::Picture::Gs { g.prewarm_level_pipelines(); }
		g.load_scene(&[], &[], &[], &HashMap::new(), None, None, None, usize::MAX, &[], &HashMap::new(), &HashMap::new(), Occlusion::new(None, None), Vec::new(), 0.0, &[], &[], &[]);
		if crate::shared::review_waits() {
            let ctx = g.ctx();
            if let Ok(mut s) = self.shared.native.lock() { s.scene_ctx = Some(ctx); }
        } else if let Ok(mut s) = self.shared.native.lock() { s.scene_ctx = Some(g.ctx()); }
		self.mod_art = Default::default();
		self.gpu = Some(g);
		// On the thread that gets the window's events: the hold belongs to it.
		rac_engine::awake::focus(window.has_focus());
		rac_engine::awake::minimise(window.inner_size().width == 0 || window.inner_size().height == 0);
		if crate::native_hud::enabled() || crate::retail_ui::requested(){crate::modern2_style::sync();}
        crate::native::renderer_started(&self.shared);
		window.request_redraw();
	}

	fn dispatch(&mut self, el: Option<&ActiveEventLoop>, mut event: WindowEvent) {
		// [P83] Counted before anybody takes it (vendor_net.rs).
		if matches!(&event, WindowEvent::KeyboardInput { event: k, .. } if k.state == ElementState::Pressed && !k.repeat)
			|| matches!(&event, WindowEvent::MouseInput { state: ElementState::Pressed, .. }) {
			crate::vendor_net::pressed();
		}
		let win = self.gpu.as_ref().map_or((1, 1), |g| g.win_size());
		if !self.hidden {
			use rac_engine::omni::input as script;
			script::note_window_event(&event, win);
			if !rac_engine::ui::is_open() && !crate::vendor_net::free() {
				if script::swallows(&event) { return; }
				if let WindowEvent::KeyboardInput { event: k, .. } = &event {
					if k.state == ElementState::Pressed && (crate::omni_pc::modal() || script::keyboard_taken()) {
						return;
					}
				}
			}
		}
		if let WindowEvent::KeyboardInput { event, .. } = &event {
			if let PhysicalKey::Code(k) = event.physical_key {
				let shift = self.held.contains(&KeyCode::ShiftLeft) || self.held.contains(&KeyCode::ShiftRight);
				if event.state == ElementState::Pressed && self.flight.press(k, shift, event.repeat,
					self.focused && (self.world_on && self.view.is_some() || crate::director::console_pose().is_some()) && !self.frozen && !self.hidden
					&& !rac_engine::ui::is_open()
					&& !owner::current().captures_pointer() && !crate::modern_open::door_up()) { return; }
			}
		}
		crate::kbm_prompts::note_window_event(&event); // [b22 K] keys / mouse buttons / wheel: the prompts name the keys
		// [b16 M2] The PC Options page (and a Controls-tab capture) takes its events first.
		if let Some(g)=self.gpu.as_mut() {
			if matches!(event,WindowEvent::MouseInput{..}) && g.ui_gpu.orbit.active(){
				if let Some((x,y))=g.ui_gpu.orbit.pointer(){self.ui_pos=Some(g.ui_gpu.orbit.remap(win,x,y));}
			}
			if crate::orbit::events::route(&mut g.ui_gpu.orbit,win,&mut event){return;}
		}
		crate::kbm_hover::note_event(&event, win); // [b22 K2] the pointer / left button for the pause rows
		if crate::host_screens::menu_event(&mut self.ui_pos, win, !grab_want(self.focused, self.hidden), &event) {
			return;
		}
		match event {
			// [b16 Q2] The close waits for a card save in flight (quit.rs; ends in `quit_step`).
			WindowEvent::CloseRequested => self.begin_quit(),
			WindowEvent::Resized(s) => {
				if let Some(g) = &mut self.gpu {
					g.resize(s.width, s.height);
					if s.width != 0 && s.height != 0 {
						if let Some(event_loop) = el { self.redraw.restore(event_loop, &g.window); } else { g.window.request_redraw(); }
					}
				}
				if s.width == 0 || s.height == 0 { crate::nm1_slots::away(); } // [P91]
				rac_engine::awake::minimise(s.width == 0 || s.height == 0); // [b70 K] keep-awake follows minimise, as R&C1 / R&C2
			}
			WindowEvent::Occluded(true) => crate::nm1_slots::away(), // [P91]
			WindowEvent::Occluded(false) => {
				if let Some(g) = &self.gpu { if let Some(event_loop) = el { self.redraw.restore(event_loop, &g.window); } else { g.window.request_redraw(); } }
			}
			WindowEvent::Focused(on) => {
				if let (true, Some(g)) = (on, &self.gpu) { if let Some(event_loop) = el { self.redraw.restore(event_loop, &g.window); } else { g.window.request_redraw(); } }
				self.focused = on;
				rac_engine::awake::focus(on); // a gamepad does not count as activity for Windows: held while focused
				if !on {
					crate::nm1_slots::away(); // [P91] a Yes needs the question to be shown again
					self.flight.blur();
					self.held.clear();
					crate::input::clear_taps(); // [b159 CONTROLS2] toggles and the steering ramp too
					self.mouse = [false; 5];
				}
			}
			WindowEvent::KeyboardInput { event, .. } => {
				if let PhysicalKey::Code(k) = event.physical_key {
					rac_engine::diag::key(k, event.state == ElementState::Pressed, event.repeat);
					if event.state == ElementState::Pressed && crate::upgrade::big::key(k) { return; } // [061] skip
					if crate::split_view::key(k, event.state == ElementState::Pressed, event.repeat) { return; } // [b72 K] F10 split view (Debug mode)
					if event.state == ElementState::Pressed {
						if k == KeyCode::F1 && !event.repeat && crate::native::picture() == crate::native::Picture::Native {
							self.shared.emu.fetch_xor(true, Ordering::Relaxed);
						}
						// F11 or Alt+Enter: borderless full screen and back (the Enter of Alt+Enter is not the game's Start).
						let alt = self.held.contains(&KeyCode::AltLeft) || self.held.contains(&KeyCode::AltRight);
						if (k == KeyCode::F11 || (k == KeyCode::Enter && alt)) && !self.hidden {
							// [b16 O3c] Through the Display mode row (saved; `PcFrame::begin` sets the window at the next redraw).
							if let (false, Some(g)) = (event.repeat, self.gpu.as_ref()) {
								crate::pc_display::toggle_fullscreen(&g.window);
							}
							return;
						}
						if crate::ach::key(k, event.repeat) || crate::ls_timer::key(k, event.repeat) { // [b30 LS] F12 timer reset; [b25 A] F6 achievements list
							return;
						}
						if k == KeyCode::F12 && (!self.world_on || self.view.is_none() || self.frozen
							|| self.shared.emu.load(Ordering::Relaxed) || owner::current().captures_pointer()
							|| crate::modern_open::door_up()) { return; }
						if !event.repeat && crate::p4::key(k, self.held.contains(&KeyCode::ShiftLeft) || self.held.contains(&KeyCode::ShiftRight)) { // [b24 P4] debug warp key
							return;
						}
						if k == KeyCode::F2 && !event.repeat {
							eprintln!("rac3-play: mouse look {}", if crate::mouse_look::toggle() { "on" } else { "off" });
						}
						// [R3Q] F5 quick save, F9 quick load (states.rs: a restart from quick.r3s; this window then ends).
						// [b17 F] no quick save / load while the quit waits for the card.
						if (k == KeyCode::F5 || k == KeyCode::F9) && self.quitting.is_some() {
							return;
						}
						if k == KeyCode::F5 && !event.repeat {
							crate::states::mark_pending();
							self.shared.save_req.store(true, Ordering::Relaxed);
						}
						if k == KeyCode::F9 && !event.repeat && crate::states::interactive_load_ready()
                && field_owner::restart(&self.shared) {
							field_owner::pin(None);
							crate::movie::abort();
							self.shared.quit.store(true, Ordering::Relaxed);
							if let Some(event_loop) = el { event_loop.exit(); }
							return;
						}
						// A menu may have consumed the original press. A repeat can
						// never become a new press when that menu closes.
						if !event.repeat { self.held.insert(k); crate::input::press(Some(k), None); }
					} else {
						self.held.remove(&k);
					}
				}
			}
			WindowEvent::MouseInput { state, button, .. } => {
				let i = match button {
					MouseButton::Left => 0,
					MouseButton::Middle => 1,
					MouseButton::Right => 2,
					MouseButton::Back => 3,
					MouseButton::Forward => 4,
					MouseButton::Other(_) => return,
				};
				self.mouse[i] = state == ElementState::Pressed;
				if self.mouse[i] { crate::input::press(None, Some(i)); }
			}
			// [b16 K] A wheel notch is a tap of the action it is bound to (pc_controls.rs; input.rs reads it).
			WindowEvent::MouseWheel { delta, .. } => {
				let lines = match delta {
					MouseScrollDelta::LineDelta(_, y) => y,
					MouseScrollDelta::PixelDelta(p) => p.y as f32 / crate::pc_controls::WHEEL_PX,
				};
				if crate::director::flying() { self.flight.speed(lines); } else { crate::pc_controls::note_wheel(lines); }
			}
			WindowEvent::RedrawRequested => self.paint(),
			_ => {}
		}
	}

	fn device_input(&mut self, event: DeviceEvent) {
		if let DeviceEvent::MouseMotion { delta } = event {
			if crate::director::flying() {
				if self.focused && self.grab.active() { self.flight.motion(delta.0, delta.1); }
				return;
			}
			if !self.hidden && self.focused {
				rac_engine::omni::input::note_mouse_motion(delta.0, delta.1);
			}
			if rac_engine::omni::input::mouse_owned() { return; }
			crate::mouse_look::motion(delta.0, delta.1);
			crate::kbm_prompts::note_motion(delta.0, delta.1); // [b22 K]
		}
	}
}

impl ApplicationHandler for App {
	fn resumed(&mut self, el: &ActiveEventLoop) {
		if let Some(g) = &self.gpu {
			self.redraw.restore(el, &g.window);
			return;
		}
		let window = self.open_window(el, true);
		self.attach(Gpu::new(window));
	}


	fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, mut event: WindowEvent) {
		rac_engine::display_res::window_event(&mut event);
		if self.quit_step(el) || self.pause.blocks_press(&event) {
			return;
		}
		if matches!(event, WindowEvent::RedrawRequested) {
			self.redraw(el);
		} else {
			self.dispatch(Some(el), event);
		}
	}

	fn about_to_wait(&mut self, el: &ActiveEventLoop) {
		if self.quitting.is_some() && self.quit_step(el) { return; }
		if let Some(g) = &self.gpu { self.redraw.idle(el, &g.window); }
	}

	/// [PC] Raw mouse motion: the mouse look's counts (mouse_look.rs; nothing while the cursor is not held).
	fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, event: DeviceEvent) {
		self.device_input(event);
	}
}

/// Runs the window until the game thread ends or the window closes.
pub fn run(gs: Arc<GsPipe>, shared: Arc<Shared>, shots: Option<crate::shots::Shots>, iso: String) -> Result<(), String> {
	let el = EventLoop::new().map_err(|e| e.to_string())?;
	el.set_control_flow(ControlFlow::Poll);
	#[cfg(target_os = "linux")]
	rac_engine::input::pad::set_hid_reader(rac_engine::input::lxpad::state, rac_engine::input::lxpad::connected);
	rac_engine::input::pad::set_left_stick(crate::opt_rows_stick::left_stick); // [b23 P5] Stick dead zone row
	crate::tie_drop::apply(&crate::options::get()); // [b75 TD] the PS2 tie triangle drop (opt-in)
	let hidden = std::env::var_os("RAC_TEST_WINDOW").is_some_and(|v| v == "hidden");
	let aspect = aspect_of(std::env::var("RAC3_ASPECT").ok().as_deref());
	shared.pad.store(crate::input::pack(0, [0x80; 4]), Ordering::Relaxed);
	rac_engine::viewer::profile::init_from_env();
	let window_shared = shared.clone();
	let _bodies = field_owner::Run(&window_shared);
	let mut app = App { gpu: None, gs, upload: Default::default(), shared, held: HashSet::new(), mouse: [false; 5], pace: Pace::new(), redraw: redraw::Redraw::new(hidden), mod_art: Default::default(), aspect, shots, hidden, view: None, world_on: false, frame_overlay: false, standalone: false, frozen: false, flight: Default::default(), pause: Default::default(), focused: false, grab: Default::default(), water: Default::default(), coll: None, field: 0, iso, movies: Default::default(), quitting: None, quit_done: false, note: None, pc: Default::default(), smooth: Default::default(), ui_pos: None, orb: Default::default() };
	// The window plays the game's movies from here on (RAC3_MOVIES=0: never, movie.rs).
	crate::movie::set_serviced(true);
	#[cfg(windows)]
	let r = if rac_engine::viewer::registry::enabled() || std::env::var_os("RAC_P5_SCENES").is_some() {
		responsive::run(el, app)
	} else {
		el.run_app(&mut app).map_err(|e| e.to_string())
	};
	#[cfg(not(windows))]
	let r = el.run_app(&mut app).map_err(|e| e.to_string());
	field_owner::pin(None);
	rac_engine::viewer::framecsv::flush();
	crate::movie::abort();
	r
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn picture_is_centred_with_bars() {
		let r = picture_rect(1920.0, 1080.0, 4.0 / 3.0);
		assert_eq!((r[2], r[3], r[0], r[1]), (1440.0, 1080.0, 240.0, 0.0));
		let r = picture_rect(1000.0, 1000.0, 16.0 / 9.0);
		assert!((r[3] - 562.5).abs() < 0.01 && (r[1] - 218.75).abs() < 0.01);
	}

	#[test]
	fn aspect_names() {
		assert!((aspect_of(Some("4:3")) - 4.0 / 3.0).abs() < 1e-6);
		assert!((aspect_of(None) - 16.0 / 9.0).abs() < 1e-6);
	}
}

fn refresh_title(g: &Gpu, mode: crate::native::Picture, current: &mut Option<String>) {
	let note = crate::states::notice();
	if &note != current {
		g.window.set_title(&note.as_deref().map_or_else(|| title(mode), |n| format!("{} - {n}", title(mode))));
		*current = note;
	}
}
