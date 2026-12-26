//! The GS threads of a game whose world the engine draws: like `pipe::start` (a VIF1 + VU1
//! stage, then the software GS and the CRTC read), with the HUD overlay mode per field (overlay.rs): an overlay field runs
//! only the effect programs and the HUD, and hands out the see-through HUD picture and the effects' depth, which the host lays
//! over the engine's world picture.
use crate::gscap::{self, Hd};
use crate::gsfull::crtc::{Crtc, present, present_overlay};
use crate::gsfull::grab::Grab;
use crate::gsfull::gs::Gs;
use crate::gsfull::overlay::{OvlField, raster};
use crate::gsfull::pipe::{Pipe, threads};
use ee_oracle::gs::Job;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};

/// One EE field: its number (the host's count, for `GsPipe::done`), its graphics jobs, the CRTC registers at its end, and
/// whether the GS draws it as a HUD overlay.
pub struct FieldIn {
	pub field: u64,
	pub jobs: Vec<Job>,
	pub crtc: Crtc,
	pub overlay: bool,
	/// The grabbed-backdrop area of this field (grab.rs): the pack sets it while the window shows the native picture; None = off.
	pub grab: Option<Grab>,
	/// [b46 U4] The game is in R&C2's ship flight between planets (mode 6): the field's EE-side draws of the cosmos count as overlay
	/// pixels (`OvlField::space_from`). False for every other field and game.
	pub space: bool,
}

/// One presented picture: the shown buffer, or (overlay) the premultiplied HUD and per pixel the effects' view depth in
/// metres (0 = always in front; empty = none).
pub struct Frame {
	/// The EE field this picture was drawn for (`FieldIn::field`; the host keeps the camera of each field by this number).
	pub field: u64,
	pub w: u32,
	pub h: u32,
	pub rgba: Vec<u8>,
	pub overlay: bool,
	pub depth: Vec<f32>,
	/// [b86 X] Per pixel the share of the picture below that the overlay brightens by (`Gs::overlay_boost`; [b87 R1] (T - 1) / 2 in 1/255,
	/// up to 3 x; empty = none).
	pub boost: Vec<u8>,
	/// [b14 S] RGBA8 (alpha 255) per pixel: the colour the overlay takes OFF the picture below (R&C3's subtracting blends; `Gs::overlay_sub`);
	/// empty = none.
	pub sub: Vec<u8>,
	/// The HUD again at the window's resolution (the GPU capture, gscap/rc2.rs; RGBA8, alpha = how much of the picture below shows
	/// through): `rgba` then holds the effects only. None: `rgba` has the HUD too.
	pub hd: Option<Hd>,
	/// The field is a frozen-screen one (grab.rs: a pause or title menu over the picture the game froze): the effects plane `rgba` is
	/// empty then (the menu is the HUD), so the host keeps the last live plane under it (rac2/host/frame.rs `Held`).
	pub frozen: bool,
	/// The field runs none of the VU1 programs that draw the level (`viewer::no_world::field_draws_world`) and is not a frozen menu: the game draws
	/// no world in it (a minigame over a black clear), so the native picture must not show the level either.
	pub no_world: bool,
	/// The world layers of the field that the engine draws itself (`layer_tris.rs`; empty unless enabled).
	pub layers: Vec<crate::gsfull::layer_tris::LayerTri>,
	/// The effects in front of the field's mobies, a picture of their own with its own depth (`gs_front.rs`; None: none, or the
	/// pack has the layer off).
	pub front: Option<crate::gsfull::gs_front::FrontPic>,
	/// A flash over the whole screen (`gs_fill.rs`): rgb the window adds to the picture under the overlay, 0 = none.
	pub fill: [f32; 3],
	/// [PC] An overlay field in which nothing at all shows (gs_lean.rs): every texel see-through black, no depth, no other plane.
	pub empty: bool,
	/// [PC] The console's whole picture drawn finer on the card (crate::gsfine); `rgba` is then black, or the software GS's with ps2_cpu=1.
	pub fine: Option<crate::gsfine::FinePic>,
	/// [PC] An overlay field: the console's whole picture of the same field and moment, on the card (beside.rs; None unless asked for).
	pub beside: Option<crate::gsfine::FinePic>,
}

#[derive(Default)]
pub struct GsPipe {
	/// Exclusive end of a game-requested run of software HUD fields.
	/// Zero for callers that always want normal capture.
	software_end: AtomicU64,
	// Exact picture numbers, independent of the two one-slot queues and redraw count.
	native_hud: [AtomicU64; 8],
	omitted_restore: [AtomicU64; 8],
	native_grab: [AtomicU64; 8],
	hold_picture: [AtomicU64; 8],
	/// Set by a hidden test host before the field producer starts.
	pub capture: std::sync::OnceLock<super::capture_fields::CaptureFields>,
	slot: Mutex<Option<Frame>>,
	/// The number of the newest field both stages are through (its picture, if it drew one, is in the slot or was taken).
	pub done: AtomicU64,
	/// A thread ended (a panic or the channel closed).
	pub dead: AtomicBool,
	/// The first field of the frozen-screen run the GS is in (grab.rs: overlay fields that upload into the grabbed area), 0 = none.
	pub frozen_from: AtomicU64,
	/// The quick save's share of the pipe (ovl_snap.rs).
	pub snap: crate::gsfull::ovl_snap::Snap,
	/// The whole picture beside the overlay (beside.rs).
	pub beside: super::beside::Beside,
}

impl Frame {
    fn valid_planes(&self) -> bool {
        let n = (self.w as usize).checked_mul(self.h as usize);
        self.w != 0 && self.h != 0 && n.and_then(|s| s.checked_mul(4)) == Some(self.rgba.len())
            && self.hd.as_ref().is_none_or(|h| h.w != 0 && h.rows != 0
                && (h.w as usize).checked_mul(h.rows as usize) == Some(h.rgba.len()))
    }

    fn trace_planes(&self) {
        // Count colour and short-range variation independently of final composition.
        let Some(h) = self.hd.as_ref() else { return };
        let mut coloured = 0;
        let mut jumps = 0;
        for pair in h.rgba.windows(2).step_by(101) {
            coloured += usize::from(pair[0][..3] != [0; 3]);
            jumps += usize::from((0..3).any(|i| pair[0][i].abs_diff(pair[1][i]) > 48));
        }
        eprintln!("boundary39 planes={} hd_samples={} coloured={coloured} jumps={jumps} ov_rgb={}",
            self.field, h.rgba.len().div_ceil(101), self.rgba.chunks_exact(4).filter(|p| p[..3] != [0;3]).count());
    }
}

impl GsPipe {
	/// Call before queuing the field. The producer may run ahead by a
	/// few frames. It is safe to start software drawing that much early,
	/// but no queued field in the requested run can end it early.
	pub fn software_hud_through(&self, field: u64) {
		self.software_end.fetch_max(field.saturating_add(1), Ordering::Release);
	}

	fn software_hud(&self, field: u64) -> bool {
		field < self.software_end.load(Ordering::Acquire)
	}

	/// The pack has a complete native replacement for this boundary picture.
	/// Feed both GS paths normally for subsequent uploads. Omit only the HUD,
	/// leaving the software effect/depth path (ozfx) and world layers intact.
	pub fn replace_boundary_hud(&self, field: u64) {
		self.native_hud[field as usize % 8].store(field, Ordering::Release);
	}

	pub fn hold_picture(&self, field: u64) {
        self.hold_picture[field as usize % 8].store(field, Ordering::Release);
    }

    /// The pack suppressed the backdrop producer for this numbered GS submission.
    pub fn omit_restore(&self, field: u64) {
        self.omitted_restore[field as usize % 8].store(field, Ordering::Release);
    }

    pub fn native_grab(&self, field: u64) {
        self.native_grab[field as usize % 8].store(field, Ordering::Release);
    }

    pub fn boundary_hud(&self, field: u64) -> bool {
		field != 0 && self.native_hud[field as usize % 8].load(Ordering::Acquire) == field
	}

	/// The newest finished picture (each is handed out once).
	pub fn take(&self) -> Option<Frame> {
		self.slot.lock().ok()?.take()
	}
}

/// Every byte is 0.
fn no_bits(b: &[u8]) -> bool {
	b.chunks(4096).all(|c| c.iter().fold(0, |a, &x| a | x) == 0)
}

/// Marks the shared state dead when a stage's thread ends.
struct Flag(Arc<GsPipe>);
impl Drop for Flag {
	fn drop(&mut self) {
		self.0.dead.store(true, Ordering::SeqCst);
	}
}

/// Starts the two stages (cold boot: blank GS local memory). The sender takes one `FieldIn` per EE field; one with no jobs
/// draws nothing. `sharp`: the GPU capture draws the HUD of overlay fields again at the window's resolution (`Frame::hd`; the
/// caller has called `gscap::gpu_expect_window` before, and `gscap::set_hd_target` follows the window every redraw).
pub fn start(sharp: bool) -> Option<(SyncSender<FieldIn>, Arc<GsPipe>)> {
	start_from(sharp, "")
}

/// The last: whom the GS stage owes its local memory as it is before this field (beside.rs).
type OverlayJob = (Option<OvlField>, bool, u64, Option<Grab>, Option<SyncSender<Vec<u8>>>);

fn start_vu1(mut pipe: Pipe, rx: Receiver<FieldIn>, ftx: SyncSender<OverlayJob>, sh: Arc<GsPipe>) -> Option<()> {
	std::thread::Builder::new()
		.name("gsfull-vu1".into())
		.stack_size(64 << 20)
		.spawn(move || {
			let _flag = Flag(sh);
			let tm = crate::gsfull::gstime::on();
			let mut beside = super::beside::Feeder::default();
			let mut tw = std::time::Instant::now();
			while let Ok(inp) = rx.recv() {
				if tm {
					crate::gsfull::gstime::add(crate::gsfull::gstime::VU1_RECV, tw.elapsed().as_nanos() as u64);
				}
				let owed = beside.feed(&_flag.0, &pipe.vu, &inp);
				// A field with no jobs draws nothing; it still passes the GS stage for `done`.
				let mut f = (!inp.jobs.is_empty()).then(|| pipe.process_rc2(inp.jobs, inp.crtc, inp.overlay, inp.grab, inp.field));
				super::orphan::end_field(inp.field);
				// [b46 U4] The flight's cosmos: from the first 8-bit (PSM 19) texture upload of the field on, the draws are overlay pixels.
				if let Some(o) = f.as_mut().filter(|o| inp.space && inp.overlay && !crate::viewer::no_world::field_draws_world(&o.f.segs)) {
					o.space_from = o.images.iter().find(|i| i.1 == 19).map(|i| i.2);
				}
				if _flag.0.snap.wants(inp.field) {
					_flag.0.snap.put_vu1(&pipe.vu);
				}
				let ts = std::time::Instant::now();
				if ftx.send((f, inp.overlay, inp.field, inp.grab, owed)).is_err() {
					break;
				}
				if tm {
					crate::gsfull::gstime::add(crate::gsfull::gstime::VU1_SEND, ts.elapsed().as_nanos() as u64);
				}
				tw = std::time::Instant::now();
			}
		})
		.ok()?;
	Some(())
}

// GS worker lifecycle. The capture twin follows local memory on each field.
// Its single worker spans the pipe lifetime [b104 RV3-F4]. Submit before
// software raster so the GPU round trip overlaps the software passes. A
// failed worker hands the HUD back to software on the next field. Drop the
// worker and recycle its GPU before the pipe-dead flag [b104 review B-m1].
//
// The last overlay scissor provides the scale for a 512-wide sharp buffer.
// Frozen-screen uploads mark the HUD boundary, even when their data is
// dropped. Standalone models and effects share depth without a stale camera.
// Texture requests use the field clock so changed words take effect in order.
/// `start` for a machine resumed from a savestate dir (rac2/states.rs): GS local memory from its GS.bin, VU1 from its vu1 files. "" = cold boot.
pub fn start_from(sharp: bool, state: &str) -> Option<(SyncSender<FieldIn>, Arc<GsPipe>)> {
	let vram = if state.is_empty() { vec![0u8; crate::gsfull::gs_mem::VRAM_SIZE] } else { Gs::load_vram(&format!("{state}/GS.bin"))? };
	let pipe = Pipe::new(state)?;
	let shared = Arc::new(GsPipe::default());
	let (tx, rx) = sync_channel::<FieldIn>(1);
	let (ftx, frx) = sync_channel::<OverlayJob>(1);
	start_vu1(pipe, rx, ftx, shared.clone())?;
	let sh = shared.clone();
	std::thread::Builder::new()
		.name("gsfull-gs".into())
		.stack_size(64 << 20)
		.spawn(move || {
			let _flag = Flag(sh.clone());
			let mut g = Gs::new(vram.clone(), threads());
			let cap = Arc::new(Mutex::new(sharp.then(|| gscap::Gs::new(vram))));
			let worker = if sharp { cap_worker(cap.clone()) } else { None };
			let mut suspended = false;
			let mut fine = crate::gsfine::Glue::default();
			let mut rows = 448;
			if sharp {
				gscap::hd_expect_rows(rows);
			}
			let tm = crate::gsfull::gstime::on();
			let mut tw = std::time::Instant::now();
			let lap = |t: &mut std::time::Instant, slot: usize| {
				if tm {
					crate::gsfull::gstime::add(slot, t.elapsed().as_nanos() as u64);
					*t = std::time::Instant::now();
				}
			};
			while let Ok((f, overlay, field, grab, owed)) = frx.recv() {
				lap(&mut tw, crate::gsfull::gstime::RECV);
				if let Some(o) = owed { let _ = o.send(g.vram_effective()); }
				let Some(mut f) = f else {
					if sh.snap.wants(field) {
						fine.save(&mut g);
						sh.snap.put_vram(g.vram_effective());
					}
					sh.done.store(field, Ordering::SeqCst);
					if let Some(c) = sh.capture.get() { c.finish(field); } // no picture to acknowledge
					continue;
				};
				capture_mode(&cap, &mut g, sh.software_hud(field), &mut suspended, field);
				g.set_grab(grab);
                f.retail_layer = (crate::pack::get().retail_layer)(field);
                g.retail_layer = f.retail_layer;
				f.hud_from = grab.and_then(|gr| gr.hud_from(&f.images));
				let frozen = f.hud_from.is_some();
                // Do not infer this from no_world or from a missing page. A real IMAGE
                // still wins, and an omitted restore must not freeze gameplay input.
                f.omitted_restore = overlay && grab.is_some() && !frozen && field > 0
                    && sh.omitted_restore[field as usize % 8].load(Ordering::Acquire) == field;
                f.native_grab = grab.filter(|_| overlay && frozen && field > 0
                    && sh.native_grab[field as usize % 8].load(Ordering::Acquire) == field);
				let no_world = overlay && !frozen && !crate::viewer::no_world::field_draws_world(&f.f.segs);
				let standalone = f.standalone_model(no_world);
				let camera = crate::gsfull::layer_tris::has_camera(field);
				g.set_layers_frozen(frozen || standalone || !camera);
				g.begin_layer_routes(field, frozen, standalone, camera);
				if f.hud_from.is_none() {
					sh.frozen_from.store(0, Ordering::SeqCst);
				} else if sh.frozen_from.load(Ordering::SeqCst) == 0 {
					sh.frozen_from.store(field, Ordering::SeqCst);
				}
				let fxw = std::mem::take(&mut f.fxw);
				crate::gsfull::texreq::gs_field(field);
				let sharp = f.retail_layer.is_none() && overlay && !standalone && cap_lock(&cap).as_ref().is_some_and(|c| c.rc2_hd_ready(rows));
				let boundary = overlay && !frozen && !no_world && sh.boundary_hud(field);
				g.set_hud_skip(sharp || (boundary && f.retail_layer.is_none()));
				let f = Arc::new(f);
				let sent = cap_lock(&cap).is_some() && worker.as_ref().is_some_and(|w| w.tx.send((f.clone(), overlay, rows, sharp)).is_ok());
				let mut t = std::time::Instant::now();
				crate::gsfull::cut::apply(field); // [b32 TB]
				let fined = fine.begin(&mut g, field, !overlay, f.f.crtc.shown().is_some());
				lap(&mut tw, crate::gsfull::gstime::BEFORE);
				raster(&mut g, &f, overlay, standalone, fxw);
				lap(&mut t, crate::gsfull::gstime::RASTER);
				crate::gsfull::texreq::serve(&mut g);
				lap(&mut t, crate::gsfull::gstime::SERVE);
				let hd = if sent {
					worker.as_ref().and_then(|w| w.rx.recv().ok()).flatten()
				} else {
					cap_lock(&cap).as_mut().and_then(|c| c.rc2_field(&f, overlay, rows, sharp))
				};
				let hd = hd.filter(|_| f.retail_layer.is_none());
                lap(&mut t, crate::gsfull::gstime::HD);
				if boundary && crate::draw_gate::diagnostic() {
					eprintln!("boundary39 gs={field} sharp={sharp} hd={:?} target={:?} clip={:?}",
						hd.as_ref().map(|h| (h.w,h.rows,h.seq)), g.overlay_target(), g.overlay_clip());
				}
				let crtc = f.f.crtc;
				let frame = if overlay {
					let (mut p, mut depth) = present_overlay(&mut g, &crtc);
					lap(&mut t, crate::gsfull::gstime::PRESENT);
					let mut no_world = no_world;
					g.overlay_dim((&mut p.w, &mut p.h), &mut p.rgba, &mut depth, &mut no_world); // [R3] a held, fading picture (gs_dim.rs)
					if standalone && no_world { depth.clear(); }
					lap(&mut t, crate::gsfull::gstime::DIM);
					let (cw, ch) = g.overlay_clip();
					if cw > 0 && ch > 0 {
						rows = if cw == 512 { ch.clamp(64, 512) } else { 0 };
						if rows != 0 {
							gscap::hd_expect_rows(rows);
						}
					}
					let untouched = g.overlay_untouched();
					let boost = if depth.is_empty() || untouched { Vec::new() } else { g.overlay_boost(p.w, p.h) };
					lap(&mut t, crate::gsfull::gstime::BOOST);
					let sub = if depth.is_empty() || untouched { Vec::new() } else { g.overlay_sub(p.w, p.h) };
					let front = g.overlay_front(p.w, p.h);
					let glow = g.take_overlay_glow(p.w, p.h); // [b75 GL] the overlay's glow sources for the native glow (gs_bloom.rs `ovl_glow`)
					if !glow.is_empty() {
						crate::gsfull::gs_bloom::hand_glow(field, p.w, p.h, glow);
					}
					lap(&mut t, crate::gsfull::gstime::FRONT);
					if tm {
						crate::gsfull::gstime::field_end(field, g.raster_stats());
					}
					if tm {
						let d: &[u8] = unsafe { std::slice::from_raw_parts(depth.as_ptr() as *const u8, depth.len() * 4) };
						let fr = front.as_ref().map(|f| (&f.rgba[..], unsafe { std::slice::from_raw_parts(f.depth.as_ptr() as *const u8, f.depth.len() * 4) }, &f.boost[..]));
						let (a, b, c) = fr.unwrap_or((&[], &[], &[]));
						crate::gsfull::gstime::frame_hash(field, &[&p.rgba, d, &boost, a, b, c]);
					}
					let fill = g.overlay_fill();
					let empty = untouched && front.is_none() && fill == [0.0; 3] && !depth.is_empty() && no_bits(&p.rgba);
					Frame { field, w: p.w, h: p.h, empty, rgba: p.rgba, overlay, depth, boost, sub, hd, frozen, no_world, layers: g.take_layers(), front, fill, fine: None, beside: sh.beside.take(field) }
				} else {
					let mut p = present(&mut g, &crtc);
					let pic = if fined { fine.end(&mut g, crtc.shown(), field, sh.capture.get().is_some_and(|c| c.wants(field))) } else { None };
					let fine = pic.map(|(f, px)| {
						if let Some(px) = px { (p.w, p.h, p.rgba) = (f.w, f.h, px); }
						f
					});
					Frame { field, w: p.w, h: p.h, empty: false, rgba: p.rgba, overlay, depth: Vec::new(), boost: Vec::new(), sub: Vec::new(), hd: None, frozen: false, no_world: false, layers: Vec::new(), front: None, fill: [0.0; 3], fine, beside: None }
				};
				if let Some(policy) = f.retail_layer.filter(|p| (p.needs_art)(field)) {
                    (policy.source_art)(field, g.vram());
                }
                if boundary && crate::draw_gate::diagnostic() { frame.trace_planes(); }
                // Keep processing uploads and snapshots even on a failed field. As with
                // an empty job, leave the last complete picture with the presenter.
                if frame.valid_planes() && !(field != 0 &&
                    sh.hold_picture[field as usize % 8].load(Ordering::Acquire) == field) {
                    let old = sh.slot.lock().ok().and_then(|mut s| s.replace(frame));
				    drop(old);
                } else {
                    if crate::draw_gate::diagnostic() { eprintln!("boundary39 hold={field}"); }
                    if let Some(c) = sh.capture.get() { c.finish(field); }
                }
				if sh.snap.wants(field) {
					fine.save(&mut g);
					sh.snap.put_vram(g.vram_effective());
				}
				sh.done.store(field, Ordering::SeqCst);
				lap(&mut t, crate::gsfull::gstime::AFTER);
				tw = std::time::Instant::now();
			}
			drop(worker);
			cap_lock(&cap).take();
		})
		.ok()?;
	Some((tx, shared))
}

/// The software GS continues to receive every field. Suspend the
/// auxiliary GPU *before* feeding it an unsupported command stream.
/// Re-seed from effective memory (including queued uploads) exactly
/// once, at the next ordinary field. Never restart a disabled or
/// previously failed capture.
fn capture_mode(cap: &Mutex<Option<gscap::Gs>>, g: &mut Gs, software: bool, suspended: &mut bool, field: u64) {
	let software = software || crate::viewer::gpu_lost::capture_gone(); // for good: a lost card does not come back
	let mut c = cap_lock(cap);
	if c.as_ref().is_some_and(|c| !c.rc2_live()) {
		*c = None;
	}
	if software && c.is_some() {
		*c = None;
		*suspended = true;
		eprintln!("gsfull: software HUD from field {field}");
	} else if !software && *suspended {
		*suspended = false;
		*c = Some(gscap::Gs::new(g.vram_effective()));
		eprintln!("gsfull: HUD capture re-seeded at field {field}");
	}
}

#[cfg(test)]
#[test]
fn software_hud_includes_pending_fields_only_through_the_last_request() {
	let pipe = GsPipe::default();
	assert!(!pipe.software_hud(0));
	pipe.software_hud_through(80);
	pipe.software_hud_through(79);
	assert!(pipe.software_hud(79) && pipe.software_hud(80));
	assert!(!pipe.software_hud(81));
}

/// A field for the capture's thread: the field, overlay, the sharp scale's rows, sharp.
type CapJob = (Arc<OvlField>, bool, u32, bool);

/// [b104 RV3-F4] The GPU capture's thread beside the software GS (same qwords; neither changes what the other draws, so its CPU
/// work and the GPU round trip hide behind the software raster): one field in, its sharp picture out.
struct CapWorker {
	tx: SyncSender<CapJob>,
	rx: Receiver<Option<Hd>>,
}

fn cap_lock(c: &Mutex<Option<gscap::Gs>>) -> std::sync::MutexGuard<'_, Option<gscap::Gs>> {
	c.lock().unwrap_or_else(|e| e.into_inner())
}

/// Starts the capture's thread (None: no thread, the capture runs in turn). A panic in `rc2_field` drops the capture, as the
/// per-field thread's did.
fn cap_worker(cap: Arc<Mutex<Option<gscap::Gs>>>) -> Option<CapWorker> {
	let (tx, jrx) = sync_channel::<CapJob>(1);
	let (rtx, rx) = sync_channel::<Option<Hd>>(1);
	std::thread::Builder::new()
		.name("gsfull-cap".into())
		.stack_size(16 << 20)
		.spawn(move || {
			while let Ok((f, overlay, rows, sharp)) = jrx.recv() {
				let mut c = cap_lock(&cap);
				let r = c.as_mut().map(|g| std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| g.rc2_field(&f, overlay, rows, sharp))));
				let hd = match r {
					Some(Ok(hd)) => hd,
					Some(Err(_)) => {
						*c = None;
						None
					}
					None => None,
				};
				drop(c);
				drop(f);
				if rtx.send(hd).is_err() {
					break;
				}
			}
		})
		.ok()?;
	Some(CapWorker { tx, rx })
}
