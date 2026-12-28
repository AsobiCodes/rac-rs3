//! The game thread: boots the disc on the oracle (interpreter), runs one field per 20 ms (the video mode's field time), the pad
//! of the window before each, the field's graphics jobs to the GS threads and its sound to the SPU2 mixer.

use crate::shared::Shared;
use crate::scene_draw::body64::{self, field_owner};
use ee_oracle::Machine;
use ee_oracle::gs::Job;
use rac_engine::gsfull::crtc::Crtc;
use rac_engine::gsfull::ovl_pipe::FieldIn;
use rac_engine::gsfull::grab::Grab;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::SyncSender;
use std::time::{Duration, Instant};

/// The draw buffer the pause menu's frozen picture is uploaded into (GS blocks 0x1e00..0x2c00, CT24: the same numbers as R&C2).
const GRAB: Grab = Grab { base: 0x1e00, blocks: 0xe00, psm: 1 };

pub struct Run {
	pub iso: String,
	/// Fields to run (0 = until the window closes).
	pub fields: u64,
	pub card: std::path::PathBuf,
	/// [R3Q] A quick save unpacked into a state dir (states.rs `start_dir`): resumed instead of the cold boot.
	pub state: Option<String>,
	/// [R3Q] The GS pipe (a quick save asks it for its GS memory and VU1).
	pub gs: Arc<rac_engine::gsfull::ovl_pipe::GsPipe>,
}

/// The cold-booted machine with its graphics jobs routed to the returned receiver.
fn boot(iso: &str, card: &std::path::Path, state: Option<&str>) -> Result<(Machine, std::sync::mpsc::Receiver<Job>), String> {
	// The console reports a 16:9 TV (as examples/rc3cold.rs and R&C2's main).
	ee_oracle::cold::set_aspect(1);
	if let Some(d) = card.parent() {
		let _ = std::fs::create_dir_all(d);
	}
	ee_oracle::mc::set_persist(Some(card.to_string_lossy().into_owned()));
	crate::save_guard::card();
	crate::pc_save::prepare(card);
	*ee_oracle::statefile::ISO.lock().unwrap() = Some(iso.to_string());
	// [P85] A first start speaks the launcher's language (play.cfg `lang=`): the console reports it to the game. The game's own Options win later,
	// and COLD_LANG still forces one.
	if let Some((l, from)) = rac_engine::pcopts::cold_lang(state.is_none() && std::env::var_os("COLD_LANG").is_none(), None) {
		ee_oracle::cold::set_language(l.osd());
		eprintln!("rac3-play: the console's language is {} ({from})", l.code());
	}
	// Find-out runs: the oracle reads COLD_HOOKS, an extra rule file (trace / tracer / stop rules, cold.rs read_hooks).
	let mut m = match state {
		// [R3Q] A quick load: the saved machine (dyn.bin carries the cold kernel, sound driver model, card server, RPC binds).
		Some(dir) => Machine::load_resume(dir),
		None => Machine::cold(iso, "")?,
	};
	if !ee_oracle::ver::rc3() {
		return Err(format!("{iso}: not a Ratchet & Clank 3 disc (PAL SCES-52456)"));
	}
	let d = ee_oracle::ver::disc();
	eprintln!("rac3-play: disc {} entry pc {:08x}, {} fields a second", d.serial(), m.cpu.pc, if ee_oracle::ver::ntsc() { "59.94" } else { "50" });
	// The recompiled retail code: a set runs only while all its functions match RAM. The boot ELF is packed, so nothing matches
	// here; the sets join at the unpacker's FlushCache. ORACLE_REC=0 keeps the interpreter alone.
	crate::register();
	if rac_engine::serve::first_game() { crate::game_code::open(crate::linked()).inspect_err(|e| rac_engine::install_data::tell(e))?; }
	// [UI-M]
	crate::pause_root::draw::register();
	// [/UI-M]
	crate::aim3::register();
	crate::solid_new::register();
	crate::cam3_hand::register(); // [b34 CAM3] Smooth camera hand on the follow update (before the recompiled table is built)
	crate::kbm_prompts::register(); // [b22 K] key names in the prompts (the text lookup hand; before the recompiled table is built)
	// A restored level is already resident. Register its native callbacks before
	// the initial dispatch table is built. FlushCache won't rebuild an unchanged
	// code image just because a callback was registered later.
	if state.is_some() {
		crate::movie_skin::resume(&mut m.cpu);
		crate::movie::flushed(&mut m.cpu);
	}
	// Register relocatable hooks before dispatch is populated from a quickload.
	crate::mods_omni::init(&mut m.cpu);
	m.enable_rec();
	rac_engine::draw_gate::bind(&mut m.cpu);
	if let Some(dir) = state {
		rac_engine::omni::quick::restore(&mut m.cpu, dir); // what is missing is told by save_note.rs
	}
	// Find-out runs: ORACLE_WATCH=pc,pc (hex) + ORACLE_WATCHLOG=N print the registers at those pcs (interpreted code only).
	for a in std::env::var("ORACLE_WATCH").unwrap_or_default().split(',') {
		if let Ok(a) = u32::from_str_radix(a.trim().trim_start_matches("0x"), 16) {
			m.cpu.add_watch(a);
		}
	}
	let (tx, rx) = std::sync::mpsc::channel::<Job>();
	m.cpu.mem.gsq = Some(tx);
	Ok((m, rx))
}

fn field_time() -> Duration {
	Duration::from_secs_f32(rac_engine::field::field_dt())
}

pub fn game(r: Run, tx: SyncSender<FieldIn>, shared: Arc<Shared>) {
	run(&r, tx, &shared);
	shared.over.store(true, Ordering::Relaxed);
}

pub(crate) fn scripted_input() -> Result<(crate::feed::Feed, Option<crate::kbm_feed::KeyFeed>), String> {
	Ok((crate::feed::from_env()?, crate::kbm_feed::KeyFeed::from_env()?))
}

fn start(r: &Run) -> Option<(Machine, std::sync::mpsc::Receiver<Job>)> {
	boot(&r.iso, &r.card, r.state.as_deref()).map_err(|e| eprintln!("rac3-play: boot: {e}")).ok()
}

pub(crate) struct Controls {
	pub(crate) feed: crate::feed::Feed,
	pub(crate) keyfeed: Option<crate::kbm_feed::KeyFeed>,
	look: crate::mouse_look::Look,
	turn: crate::mouse_turn::Turn,
	c4fp: crate::c4_fp::Fp,
	wkeys: crate::weapon_keys::Keys,
	dash: rac_engine::input::kbm::steer::Dash, // [b159 CONTROLS2]
}

impl Controls {
	fn input(&mut self, m: &mut Machine, shared: &Shared, field: u64, pic: crate::native::Picture, hidden: bool) -> bool {
		let swap_on = crate::button_swap::on(&crate::options::get());
		let (mut b, mut s) = crate::input::game_pad(shared.pad.load(Ordering::Relaxed)); // [b20 K] + the tap latch
		crate::ru_rumble::tick(&mut m.cpu); // [b22 RU] motor bytes -> host pad
		let frozen_now = shared.frozen.load(Ordering::Relaxed);
		crate::menu_keys::field(&m.cpu.mem.ram, field);
		crate::interact::publish(&m.cpu.mem.ram, field, frozen_now || crate::menu_keys::paused(), swap_on); // [b159 CONTROLS2]
		let lock_keys = crate::camera_mode::note_keys(&m.cpu.mem.ram); // [061 XH2]
		// A scripted keyboard sample must reach the camera at the same time as a live key.
		if let Some(f) = self.keyfeed.as_mut() {
			f.field(rac_engine::serve::rel(field), frozen_now || crate::menu_keys::paused(), &mut b, &mut s);
		}
		// [b21 S] The sticks, the mouse / Smooth camera turn and the late look's field (smooth_cam.rs `sticks`; Classic = build 20's path).
		let play_buttons = crate::strafe_lock::field(crate::strafe_lock::on(&crate::options::get()), &m.cpu.mem.ram, frozen_now, b | self.feed.buttons(rac_engine::serve::rel(field)));
		let sticks = crate::late_look::sample(field + 1, || crate::smooth_cam::sticks(&mut self.look, &mut self.turn, &mut m.cpu.mem, crate::pad_dz::sticks(s), play_buttons, self.feed.sticks(rac_engine::serve::rel(field)).map(crate::pad_dz::sticks), shared.frozen.load(Ordering::Relaxed), field));
		crate::pc_mouse::set_aiming(play_buttons & 3 != 0 && !lock_keys); // [b159 CONTROLS2] the mouse speed while aiming
		let pc_orbit = crate::camera_mode::pc_orbit(&m.cpu.mem.ram);
		let play = (pc_orbit && crate::cam3_hand::live(field)) || self.turn.follow_block(&m.cpu.mem.ram).is_some();
		crate::c4_zoom::input(play, frozen_now, field, pc_orbit); // [b29 C4] wheel zoom notches (b35 CAM4: set inside the follow update)
		let (mut pb, mut ps) = (crate::upgrade::big::buttons(crate::upgrade::big::From::Field, b | self.feed.buttons(rac_engine::serve::rel(field))), sticks);
		crate::input::dash(&mut self.dash, &m.cpu.mem.ram, frozen_now, &mut pb); // [b159 CONTROLS2] Charge Boots
		self.look.pick.pad(&mut m.cpu.mem.ram, &mut pb); // [062] the wheel's release
		crate::weapon_keys::step(&mut self.wkeys, &mut m.cpu.mem.ram, field, shared.frozen.load(Ordering::Relaxed), &mut pb, &mut ps); // [b20 K]
		crate::kbm_prompts::begin_field(&mut m.cpu.mem, field, shared.frozen.load(Ordering::Relaxed), swap_on); // [b22 K] the prompts' device
		if crate::options::get().intro_skip() {
			crate::skip::credits_field(&mut m.cpu.mem); // [b18 F3] the boot credit screens
		}
		pb = self.c4fp.field(crate::c4_rows::fp_on(), &m.cpu.mem.ram, frozen_now, pb); // [b29 C4] first-person toggle
		pb = crate::strafe_lock::field(crate::strafe_lock::on(&crate::options::get()), &m.cpu.mem.ram, frozen_now, pb); // [b33 OM2] Lock Strafe
		crate::aim3::begin(field, pb, frozen_now);
		pb = crate::button_swap::swap(pb, swap_on); // [b28 P7] Cross <-> Circle before the game and the PC page read the pad
		let native = pic == crate::native::Picture::Native && !crate::ps2_view::shown(field + 1);
		// The PC's own pad rules (save questions, map gate, pause) hold with a mod running too. A save question gets the pad before the
		// scripts, the scripts before the menus; each script callback runs once a field.
		let (mods, menu, mut seen) = (crate::mods_omni::mods_running(), rac_engine::ui::is_open(), None);
		if mods {
			crate::omni_pc::sample(hidden);
			if hidden && let Some(feed) = &self.keyfeed { feed.publish(); }
		}
		let start = pb & 0x800 != 0;
		if start && !mods { crate::host_screens::pause_press(field+1); }
		let blocked = crate::pc_save::input(&mut pb);
		if mods && !menu {
			m.set_pad(pb, ps);
			crate::mods_omni::pad(&mut m.cpu);
			if let Some(r) = m.cpu.pad {
				pb = !u16::from_be_bytes([r[0], r[1]]);
				ps.copy_from_slice(&r[2..6]);
			}
			seen = Some((pb, ps)); // unchanged below = the script's report stays, pressure bytes included
		}
		if start && mods && (blocked || menu || pb & 0x800 != 0) { crate::host_screens::pause_press(field+1); } // not for a Start a script took
		crate::modern_open::field(&m.cpu.mem.ram, field, &mut pb, &mut ps, native);
		if crate::level_gate::asking() { ps = [128; 4]; } // [P84 GATE]
		if blocked { pb = 0; ps = [128; 4]; }
		else if native { crate::pc_save::answer(&mut m.cpu.mem.ram, field, &mut pb); }
		if seen != Some((pb, ps)) { m.set_pad(pb, ps); }
		if !mods { crate::mods_omni::pad(&mut m.cpu); }
		else if menu { // the PC page has the keys: scripts look, what they change is dropped
			crate::mods_omni::pad(&mut m.cpu);
			m.set_pad(pb, ps);
		}
		native
	}
}

fn arm_hud(r: &Run, shared: &Arc<Shared>, field: u64, native: bool, film_hud: bool,
    tracker: &mut Option<crate::native::Tracker>, jobs_in: &Arc<crate::native_hud::Jobs>, ram: &[u8]) {
	if crate::native_hud::enabled() {
		// The first renderer sync may still be pending. Prime from configuration.
		// Jobs::arm and begin still require live Orbit and a usable world.
		if rac_engine::serve::first(field)==0 && r.state.is_some() && native && !film_hud && crate::modern2_style::style() == crate::modern2_style::Style::Modern3 {
                if let Some(t)=tracker.as_mut(){t.prime_hud(ram,shared);}
            }
            let camera = tracker.as_ref().and_then(crate::native::Tracker::hud_camera);
		let eligible = native && !film_hud
			&& jobs_in.arm(field + 1, shared, camera, ram);
		if rac_engine::draw_gate::diagnostic() {
			eprintln!("gate37 arm={} native={native} film={film_hud} mods={} eligible={eligible}", field+1, crate::mods_omni::mods_running());
		}
		crate::native_hud::begin(field + 1, eligible);
	}
}

fn stage_overlay(r: &Run, shared: &Shared, ram: &[u8], field: u64, overlay: bool, ready: bool) {
    crate::orbit_passage::travel(field, overlay);
    if overlay && crate::pause_root::draw::omitted_backdrop(field) {
        r.gs.omit_restore(field + 1);
    }
    if overlay && (crate::retail_ui::locked(field) || crate::pause_root::draw::native_grab(ram)) {
        r.gs.native_grab(field);
    }
    if rac_engine::draw_gate::diagnostic() {
        eprintln!("ee38 end={field} overlay={overlay} ready={ready} live={} same={}",
            shared.native_live.load(Ordering::Acquire),crate::native_hud::same_world(ram,field));
    }
}

fn send_picture(r: &Run, shared: &Shared, tx: &SyncSender<FieldIn>, fi: FieldIn, ps2: bool, held: bool, guarded: bool) -> bool {
	let field = fi.field;
	let has_picture = !fi.jobs.is_empty();
	if ps2 && has_picture { shared.first_world.seen(); }
	let first = fi.overlay && r.state.is_some() && has_picture && !held;
	let publish = || if guarded { publish_field(tx, fi, shared, r) } else { tx.send(fi).is_ok() };
	// Only a picture can acknowledge a presentation.
	if first { shared.first_world.send(shared, field, publish) } else { publish() }
}

struct FormRun(u64);

impl FormRun {
	fn begin() -> Self {
		rac_engine::viewer::studio::ahead::shot::cancel_regular();
		Self(rac_engine::serve::generation())
	}

	fn check(&mut self) {
		let generation = rac_engine::serve::generation();
		if self.0 != generation {
			rac_engine::viewer::studio::ahead::shot::cancel_regular();
			self.0 = generation;
		}
	}
}

impl Drop for FormRun {
	fn drop(&mut self) {
		rac_engine::viewer::studio::ahead::shot::cancel_regular();
	}
}

fn replay_pacing(r: &Run, hidden: bool) -> (bool, u64) {
	// Speed tests: RAC3_FAST=1 runs the fields without the 50 / 60 a second pacing.
	let fast = std::env::var_os("RAC3_FAST").is_some();
	// Only the unscored prefix of a hidden scripted replay. Keep the
	// same control samples, emulated fields, clock and state transitions.
	let prefix = if hidden && r.state.is_some() && std::env::var_os("RAC3_PAD").is_some() && !fast {
		rac_engine::devtune::f32("prefix_fast", 0.).clamp(0., 100000.) as u64
	} else { 0 };
	(fast, prefix)
}

fn pace_field(next: &mut Instant, field: u64, fast: bool, prefix: u64) {
	if prefix > 0 && field == prefix {
		*next = Instant::now();
		eprintln!("script: normal pacing from field {field}");
	}
	if !fast && field >= prefix {
		crate::load_pace::pace(next, field, field_time());
	}
}

fn run(r: &Run, tx: SyncSender<FieldIn>, shared: &Arc<Shared>) {
	let (_body_report, bodies) = (rac_engine::viewer::gpu::plan64::why::begin(), field_owner::Run(shared));
	let mut forms = FormRun::begin();
	let _awake = rac_engine::disc_awake::start(std::path::Path::new(&r.iso));
	crate::split_view::boot();
	let Some((mut m, rx)) = start(r) else {return};
	let sh = shared.clone();
	m.set_abort(move || sh.quit.load(Ordering::Relaxed));
	let mut audio = if std::env::var_os("RAC3_NOSOUND").is_some() { None } else { rac_engine::audio::Audio::new() };
	if audio.is_some() { m.record_sound(); rac_engine::spumix::state_start(&mut m, None); } // [b159 R4-2] a quick load's running sounds
	let Some((feed, keyfeed)) = scripted_input().map_err(|e| eprintln!("rac3-play: {e}")).ok() else { return };
	let log = std::env::var_os("RAC3_LOG").is_some();
	let pic = crate::native::picture();
	let hidden = std::env::var_os("RAC_TEST_WINDOW").is_some_and(|v| v == "hidden");
	let mut tracker = (pic != crate::native::Picture::Gs).then(|| crate::native::Tracker::new(&r.iso));
	if !crate::native::await_shader_boot(shared) { return; }
	eprintln!("rac3: renderer ready before first field");
	if r.state.is_some() && !crate::level_gate::resumed(&mut m, shared) { return; } // [P84 GATE]
	let (mut next, t0) = (Instant::now(), Instant::now());
	let (fast, prefix) = replay_pacing(r, hidden);
	let beat = crate::hang_phase::start(); // [b76 SY] step marker + stall monitor (log only)
	let (mut field, mut last, mut qsave) = (rac_engine::serve::run_base(), r.fields, crate::states::SaveGate::default());
	let (mut unwind_wait, mut travel) = (0u32, crate::travel::Travel::from_env());
	let mut p4 = crate::p4::P4::new();
	let mut still = crate::held_field::Held::default();
	// The longest field so far (seconds, its number): a stop by the field timeout is told from a slow field by it.
	let mut longest = (0f64, 0u64);
	let mut quit_gate = crate::quit::QuitGate::default();
	let mut controls = Controls { feed, keyfeed, look: Default::default(), turn: Default::default(),
		c4fp: Default::default(), wkeys: Default::default(), dash: Default::default() };
	let jobs_in = crate::native_hud::Jobs::new(rx);
	while !shared.quit.load(Ordering::Relaxed) && (last == 0 || field < last || crate::serve::more(field, &mut last, &mut controls, r, shared)) {
		forms.check();
		if body64::enabled() && field_owner::ending(shared) { field_owner::stop(shared, true); }
		crate::held_field::feed(field);
		// Held (Debug mode, P). Not while a save is asked for: it is made at the end of a field that counts (F5, a lost graphics card).
		let again = !shared.quit_req.load(Ordering::Relaxed) && !shared.save_req.load(Ordering::Relaxed) && !qsave.waiting() && crate::director::wait();
		if !again { still.over(&mut m); }
		else if !still.again(&m, shared.emu.load(Ordering::Relaxed) || crate::director::console_only()) { std::thread::sleep(Duration::from_millis(4)); next=Instant::now(); continue; }
		if again && let Err(e) = still.build(&mut m, field, &jobs_in, tracker.as_ref(), shared) { eprintln!("rac3-play: held field {field}: {e}"); break; }
		crate::hang_phase::PHASE.set(crate::hang_phase::PRE); // [b76 SY]
		let tick = rac_engine::diag::on().then(Instant::now);
		let ps2 = crate::ps2_view::field(shared, field + 1, &m.cpu.mem.ram); // F1, before the retail UI's lock of this field
		let held = crate::ps2_view::hold(field + 1);
		if held { r.gs.hold_picture(field + 1); }
		crate::split_view::field(&r.gs, shared, field + 1, ps2 || held); // F10
		crate::retail_ui::begin(&m.cpu.mem.ram, field + 1);
		let native = controls.input(&mut m, shared, field, pic, hidden);
		// A movie the window plays holds the field (the hook waits inside the field too; this covers one queued between fields).
		if !crate::movie::wait_idle(&shared.quit) {
			break;
		}
		if !crate::level_gate::wait_idle(shared) { break; } // [P84 GATE]
		let tf = Instant::now();
		crate::crater_coll::field(&mut m.cpu.mem.ram, field); // [b19 S] sand-crater collision (crater_coll.rs; before the field)
		let film_hud = crate::movie_skin::field(&mut m.cpu.mem.ram);
		let mastery = crate::mods_omni::mods_running().then(|| crate::omni_mastery::begin(&mut m.cpu.mem.ram));
		crate::hang_phase::PHASE.set(crate::hang_phase::FRAME); // [b76 SY]
		if crate::hang_phase::forced(field) { eprintln!("rac3-play: RAC3_FORCE_HANG at field {field}: sleeping 8 s (test)"); std::thread::sleep(Duration::from_secs(8)); }
		arm_hud(r, shared, field, native, film_hud, &mut tracker, &jobs_in, &m.cpu.mem.ram);
		crate::orbit_passage::begin(field);
		crate::orbit_c11::begin(field);
		crate::orbit_c13::begin(field);
		if rac_engine::draw_gate::diagnostic(){eprintln!("ee38 begin={} producer={:?}",field+1,std::thread::current().id());}
        let res = m.frame();
		crate::hang_phase::PHASE.set(crate::hang_phase::POST);
		if let Some(applied) = mastery { applied.restore(&mut m.cpu.mem.ram); }
		let frame_end = Instant::now();
		let elapsed = (frame_end - tf).as_secs_f64();
		if elapsed > longest.0 {
			longest = (elapsed, field);
		}
		if let Err(e) = res {
			// A stop of the machine (the disc image ends, an unknown instruction): its reason, then a clean end of the window.
			eprintln!("rac3-play: field {field}: {e} (pc {:08x} ra {:08x} icount {}; longest field {:.2} s at {})", m.cpu.pc, m.cpu.g(31) as u32, m.cpu.icount, longest.0, longest.1);
			if !shared.quit.load(Ordering::Relaxed) { rac_engine::hang::report(&m); } // [b76 SY] pc samples + stack words
			let regs: Vec<String> = (0..32).map(|i| format!("{:08x}", m.cpu.g(i) as u32)).collect();
			eprintln!("rac3-play: registers r0..r31: {}", regs.join(" "));
			break;
		}
		field += 1;
        let cpu: &mut ee_oracle::cpu::Cpu = &mut m.cpu;
        if !again { crate::pc_save::observe(&mut cpu.mc, &cpu.mem.ram, field, native); }
		crate::orbit_passage::finish(&m.cpu.mem.ram, field);
        crate::retail_ui::end(&m.cpu.mem.ram, field);
        if crate::pause_root::draw::enabled() && !crate::retail_ui::locked(field) {
            crate::pause_root::draw::finish_shop(&m.cpu.mem.ram, field);
        }
		beat.field(field);
		shared.field.store(field, Ordering::Relaxed);
		let ready = tracker.as_mut().is_some_and(|t| t.track(field, if again { still.ram() } else { &m.cpu.mem.ram }, m.cpu.g(28) as u32, shared));
		field_audio(again, &mut m, audio.as_mut());
		// The compiled frames of the game thread are unwound every few fields, only while it waits for the vblank (unwind.rs).
		let (due, now) = crate::unwind::step(unwind_wait, field as u32, m.cpu.pc == m.cpu.vblank_pc);
		unwind_wait = due;
		if now {
			m.cpu.rec_unwind = true;
		}
		// Find-out runs: RAC3_TRAVEL asks the level code for another level (travel.rs).
		if !again { // the game's time stands: nothing of ours that counts it
		travel.field(&mut m, field);
		p4.field(&mut m, field); // [b24 P4] fast travel / debug mode / probe (p4.rs)
		crate::ach::field(&m.cpu.mem.ram, field); // [b25 A] achievements (ach.rs)
		crate::upgrade::field(&m.cpu.mem.ram, field, audio.as_mut(), &shared.quit); // [b71 A] weapon upgrade reveal: a V rise starts it, the game holds while it plays
		crate::mods_omni::tick(&mut m.cpu); // [b32 OM] events + the mods' on_frame (inert without mods)
		crate::ls_timer::field(&m.cpu.mem.ram, field); crate::ammo_max::field(&mut m.cpu.mem.ram[..], field); crate::god_mode::field(&mut m.cpu.mem.ram[..]); // [b30 LS] speedrun timer / splits, Ammo Max
		}
		if log && field % 250 == 0 {
			eprintln!("rac3-play: field {field} at {:.1}s pc {:08x} icount {} longest field {:.2} s at {}", t0.elapsed().as_secs_f64(), m.cpu.pc, m.cpu.icount, longest.0, longest.1);
		}
		// [R3Q] F5 / RAC3_QSAVE_AT: a quick save of this field's end; the GS pipe is asked before the field is sent.
		if !again && qsave.poll(shared.save_req.swap(false, Ordering::Relaxed) || crate::states::save_at() == Some(field), m.cpu.mc.busy(), field) {
			crate::states::save(&mut m, field, &r.gs);
		}
		let overlay = pic == crate::native::Picture::Native && !ps2 && ready && shared.native_live.load(Ordering::Acquire) && tracker.as_ref().is_some_and(|t| t.live())
			&& !crate::ship_monitor::gs_picture(&m.cpu.mem.ram); // [b74 BW] a cockpit call: whole PS2 picture only with RAC3_SHIPCALL=ps2 (ship_monitor.rs, native default since b75)
		// In overlay mode, skip the pause snapshot upload so it cannot cover the native world.
        let grab = overlay.then_some(GRAB);
        stage_overlay(r, shared, &m.cpu.mem.ram, field, overlay, ready);
        let (mut jobs, opening) = jobs_in.drain(&m.cpu.mem.ram, overlay, r.state.is_some(), &r.gs);
        if native && !film_hud {
            crate::native_hud::entry_hud(&m.cpu.mem.ram, field);
        }
		shared.aim.route_opening(field, &mut jobs, overlay, opening);
        let lash = tracker.as_ref().and_then(|t| t.lash_descriptors(field));
        rac_engine::gsfull::gs::lash_descriptors(field, &m.cpu.mem.ram, lash);
		if crate::movie_skin::torn(field) { jobs.clear(); }
		let fi = FieldIn { field, jobs, crtc: Crtc::from_regs(&m.cpu.mem.gs), overlay, grab, space: false };
		// The counter before m.frame() belongs to the previous picture. Use the actual queued field,
		// or the GS can re-create its capture every time it catches up with the movie.
		if film_hud { r.gs.software_hud_through(fi.field); }
		let send = tick.map(|_| Instant::now());
        let guarded = crate::shared::review_waits();
		if !send_picture(r, shared, &tx, fi, ps2, held, guarded) { break; }
		crate::frame_metrics::game(tick, tf, frame_end, send);
		if !capture_ready(field, shared, r, guarded) {
			eprintln!("rac3-play: capture timed out on field {field}");
			break;
		}
		if stop_after(field, shared, &mut quit_gate, &m) { break; }
		if again { still.back(&mut m, ps2 || crate::director::console_only()); }
		pace_field(&mut next, field, fast, prefix);
	}
	drop(bodies);
	drop(forms);
	finish_run(r, &m, log, field, t0, longest);
}

fn field_audio(again: bool, m: &mut Machine, audio: Option<&mut rac_engine::audio::Audio>) {
	if again { let _ = rac_engine::spumix::drain(m); }
	else if let Some(a) = audio {
		let b = crate::nm1_hush::hushed(rac_engine::spumix::drain(m));
		rac_engine::spumix::field(a, b);
		crate::nm1_hush::bank::drain(m, a);
	}
}

fn finish_run(r: &Run, m: &Machine, log: bool, field: u64, t0: Instant, longest: (f64, u64)) {
	// Find-out runs: the console's main memory at the end of the run (RAC3_DUMP=file).
	dump_ram(&m.cpu.mem.ram);
	if log { crate::code_sites::report(); }
	if !ee_oracle::mc::flush_pending() {
		eprintln!("rac3-play: memory card: the last save is NOT on disk");
	}
	rac_engine::card_safe::at_end(std::path::Path::new(&r.card), crate::card_slots::lost);
	eprintln!("rac3-play: done {field} fields in {:.1} s (longest field {:.2} s at {})", t0.elapsed().as_secs_f64(), longest.0, longest.1);
}

fn capture_ready(field: u64, sh: &Shared, r: &Run, guarded: bool) -> bool {
    let Some(c) = r.gs.capture.get() else { return true };
    let budget = capture_wait();
    if !guarded { return c.wait(field, budget); }
    let start = Instant::now();
    loop {
        let left = budget.saturating_sub(start.elapsed());
        if c.wait(field, left.min(Duration::from_millis(50))) { return true; }
        if left.is_zero() || sh.quit.load(Ordering::Relaxed) || r.gs.dead.load(Ordering::Acquire) {
            return false;
        }
    }
}

// Keep ownership of the exact field across backpressure. A cancelled send ends the run.
fn publish_field(tx: &SyncSender<FieldIn>, mut field: FieldIn, sh: &Shared, r: &Run) -> bool {
    use std::sync::mpsc::TrySendError;
    let start = Instant::now();
    loop {
        match tx.try_send(field) {
            Ok(()) => return true,
            Err(TrySendError::Disconnected(_)) => return false,
            Err(TrySendError::Full(unsent)) => field = unsent,
        }
        if sh.quit.load(Ordering::Relaxed) || r.gs.dead.load(Ordering::Acquire) { return false; }
        if start.elapsed() >= Duration::from_secs(120) {
            eprintln!("rac3: GS stopped accepting fields at {}", field.field);
            return false;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn capture_wait() -> Duration {
	// High-detail experimental materials can take longer on a cold pipeline cache.
	let studio = std::env::var_os("RAC_STUDIO_DIR").is_some();
	Duration::from_secs(if studio && std::env::var_os("RAC_TEST_WINDOW").is_some() { 240 } else if studio { 80 } else { 8 })
}

fn stop_after(field: u64, shared: &Arc<Shared>, quit_gate: &mut crate::quit::QuitGate, m: &Machine) -> bool {
	// [R3Q] RAC3_QLOAD_AT: the quick load of F9 (a restart from quick.r3s); this process then ends like a closed window.
	if crate::states::load_at() == Some(field) && field_owner::restart(shared) {
		crate::movie::abort();
		shared.quit.store(true, Ordering::Relaxed);
		return true;
	}
	// [b16 Q2] A quit (quit.rs): end after a field with no card file open (the game's own save finishes first).
	shared.quit_req.load(Ordering::Relaxed) && quit_gate.done(m.cpu.mc.busy())
}

fn dump_ram(ram: &[u8]) {
	if let Ok(p) = std::env::var("RAC3_DUMP") {
		if let Err(e) = std::fs::write(&p, &ram[..ram.len().min(32 << 20)]) {
			eprintln!("rac3-play: {p}: {e}");
		}
	}
}
