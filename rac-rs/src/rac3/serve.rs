//! [PC] TEST ONLY: the test server's game side (engine serve.rs: orders, switches, field numbers). `run` stands in for the one game thread of a
//! normal start: for each save a new machine and a new GS pipe, handed to the open window (host/serving.rs) with a `Shared` of their own; the
//! renderer, its shaders and the libraries stay. `more` keeps a finished game standing for an order that goes on from there (`keep=1`).
use crate::shared::Shared;
use crate::scene_draw::body64::field_owner;
use rac_engine::gsfull::{capture_fields::CaptureFields, ovl_pipe::GsPipe};
use rac_engine::serve::{self as srv, Order};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub(crate) mod kept;

/// What the window takes over: a new run, or only another picture folder.
pub(crate) enum Next {
	Run { gs: Arc<GsPipe>, shared: Arc<Shared>, shots: crate::shots::Shots, keep: bool, shaders: bool, size: Option<(u32, u32)> },
	Shots(crate::shots::Shots),
}

static NEXT: Mutex<Option<Next>> = Mutex::new(None);
/// The order after the one under way, when it is not for the standing game.
static STASH: Mutex<Option<Order>> = Mutex::new(None);
/// The order under way: (name, start, its limit). None = the server waits.
static NOW: Mutex<Option<(String, Instant, Duration)>> = Mutex::new(None);
/// The order under way was already answered.
static OPEN: AtomicBool = AtomicBool::new(false);
/// The window made its renderer (host/serving.rs).
pub(crate) static READY: AtomicBool = AtomicBool::new(false);
static LAST: AtomicU64 = AtomicU64::new(0);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
	m.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn take() -> Option<Next> {
	let next = lock(&NEXT).take();
	if next.is_some() { field_owner::pin(None); }
	next
}

fn begin(o: &Order) {
	eprintln!("serve: begin {}", o.name);
	*lock(&NOW) = Some((o.name.clone(), Instant::now(), Duration::from_secs(o.limit)));
	OPEN.store(true, Ordering::Release);
}

fn end(r: Result<String, String>) {
	if !OPEN.swap(false, Ordering::AcqRel) {
		return;
	}
	let Some((name, t, _)) = lock(&NOW).take() else { return };
	match r {
		Ok(s) => eprintln!("serve: end {name} ok: {:.1} s {s}", t.elapsed().as_secs_f32()),
		Err(e) => eprintln!("serve: end {name} failed: {:.1} s {e}", t.elapsed().as_secs_f32()),
	}
}

/// Waits for the next order. None: the program ends.
fn wait(quit: &AtomicBool) -> Option<Order> {
	if let Some(o) = lock(&STASH).take() {
		return Some(o);
	}
	loop {
		if quit.load(Ordering::Relaxed) {
			return None;
		}
		match srv::poll() {
			Some(Ok(o)) => return Some(o),
			Some(Err((name, e))) => eprintln!("serve: end {name} failed: 0.0 s refused: {e}"),
			None => std::thread::sleep(Duration::from_millis(25)),
		}
	}
}

/// Refuses a RAC_TUNE name that went into finished shaders only.
fn check(o: &Order) -> Result<(), String> {
	let Some((_, list)) = o.switches.iter().find(|s| s.0 == "RAC_TUNE") else { return Ok(()) };
	let bad = srv::names::only_at_start(list);
	if bad.is_empty() { Ok(()) } else { Err(format!("RAC_TUNE {} is read only while the renderer is made: give it to the server's start line (own start)", bad.join(","))) }
}

fn spans(o: &Order, base: u64) -> Result<Option<CaptureFields>, String> {
	if o.capture.is_empty() { return Ok(None) }
	CaptureFields::parse(&o.capture, o.fields).map(|c| Some(c.moved(base)))
}

fn shots(o: &Order) -> Result<crate::shots::Shots, String> {
	crate::shots::Shots::new(o.out.clone(), 100_000)
}

/// The game stands at `field`, its order is through. True: a new order goes on from here (`last` = its last field); false: this run is over.
pub(crate) fn more(field: u64, last: &mut u64, c: &mut crate::game::Controls, r: &crate::game::Run, sh: &Shared) -> bool {
	if !srv::on() || sh.quit.load(Ordering::Relaxed) {
		return false;
	}
	field_owner::stop(sh, false);
	srv::set_idle(true);
	rac_engine::vram_stores::heap_note();
	report();
	loop {
		let Some(o) = wait(&sh.quit) else { return false };
		if !o.keep || o.quit {
			*lock(&STASH) = Some(o);
			srv::set_idle(false);
			return false;
		}
		begin(&o);
		let go = check(&o).and_then(|_| {
			if o.switch("RAC_PICK").is_some() || o.switch("RAC_TEST_SIZE").is_some() || !o.options.is_empty() { return Err("RAC_PICK, another size and OPT. want a load: give save=, not keep".into()); }
			srv::set_switches(&o);
			if srv::folder::differs() { return Err("another RAC_WGSL_DIR (or a changed file in it) wants a new renderer: give save=, not keep".into()); }
			srv::go_on(field);
			let (feed, keys) = crate::game::scripted_input()?;
			let new = spans(&o, field)?;
			r.gs.capture.get_or_init(CaptureFields::none).replace(new);
			*lock(&NEXT) = Some(Next::Shots(shots(&o)?));
			(c.feed, c.keyfeed) = (feed, keys);
			Ok(())
		});
		match go {
			Ok(()) => {
				*last = field + o.fields;
				*lock(&TUNE) = tune_of(&o);
				srv::set_idle(false);
				return true;
			}
			Err(e) => end(Err(format!("refused: {e}"))),
		}
	}
}

static TUNE: Mutex<String> = Mutex::new(String::new());
fn tune_of(o: &Order) -> String {
	o.switches.iter().find(|s| s.0 == "RAC_TUNE").map(|s| s.1.clone()).unwrap_or_default()
}

fn report() {
	let list = lock(&TUNE).clone();
	let n = srv::names::not_asked(&list);
	end(Ok(if n.is_empty() { String::new() } else { format!("(nobody asked for RAC_TUNE {} in this order)", n.join(",")) }));
}

/// The server's thread. `outer.quit` ends the program (host/responsive.rs).
pub(crate) fn run(iso: String, card: std::path::PathBuf, outer: Arc<Shared>) {
	while !READY.load(Ordering::Acquire) {
		if outer.quit.load(Ordering::Relaxed) { return; }
		std::thread::sleep(Duration::from_millis(20));
	}
	let kept = Kept::take();
	srv::folder::first();
	eprintln!("serve: ready");
	while let Some(o) = wait(&outer.quit) {
		if o.quit { break; }
		begin(&o);
		kept.back();
		if let Err(e) = one(&o, &iso, &card, &outer) { end(Err(e)); }
	}
	eprintln!("serve: over");
	outer.quit.store(true, Ordering::Relaxed);
	outer.over.store(true, Ordering::Release);
}

/// The running level of an unpacked save.
fn level_of(dir: &str) -> Option<usize> {
	use std::io::{Read, Seek};
	let mut f = std::fs::File::open(std::path::Path::new(dir).join("eeMemory.bin")).ok()?;
	f.seek(std::io::SeekFrom::Start(crate::addrs::CUR_LEVEL as u64)).ok()?;
	let mut b = [0; 4];
	f.read_exact(&mut b).ok()?;
	Some(u32::from_le_bytes(b) as usize)
}

/// This order's lines of the player's options, written over the file the player folder had at the start (`Kept::back`); options.rs reads it again.
fn options(l: &[(String, String)]) -> Result<(), String> {
	if l.is_empty() { return Ok(()); }
	let f = rac_engine::pcopts::file();
	let old = std::fs::read_to_string(&f).unwrap_or_default();
	let mut t: String = old.trim_start_matches('\u{feff}').lines().filter(|x| !l.iter().any(|(k, _)| x.split_once('=').is_some_and(|p| p.0 == k))).map(|x| format!("{x}\n")).collect();
	for (k, v) in l { t += &format!("{k}={v}\n"); }
	std::fs::write(&f, t).map_err(|e| format!("{}: {e}", f.display()))
}

fn one(o: &Order, iso: &str, card: &std::path::Path, outer: &Shared) -> Result<(), String> {
	if o.keep { return Err("refused: keep=1, but no game stands here".into()); }
	check(o).map_err(|e| format!("refused: {e}"))?;
	let base = srv::new_run(LAST.load(Ordering::Relaxed));
	srv::set_switches(o);
	*lock(&TUNE) = tune_of(o);
	crate::ps2_view::forget();
	crate::movie::rearm();
	// SAFETY: test server only, on Windows (engine serve.rs `set_switches`).
	unsafe { std::env::set_var("RAC3_STATE", &o.save) };
	let state = crate::states::start_dir(iso).ok_or("the save cannot be used (see the log)")?;
	let size = std::env::var("RAC_TEST_SIZE").ok().and_then(|v| v.split_once('x').and_then(|(a, b)| Some((a.trim().parse().ok()?, b.trim().parse().ok()?))));
	options(&o.options)?;
	let new = spans(o, base)?;
	let shots = shots(o)?;
	let (tx, gs) = rac_engine::gsfull::ovl_pipe::start_from(crate::pc_frame::start_sharp(), &state).ok_or("gsfull start")?;
	let _ = gs.capture.set(new.unwrap_or_else(CaptureFields::none));
	let shared = Arc::new(Shared::default());
	shared.pad.store(crate::input::pack(0, [0x80; 4]), Ordering::Relaxed);
	let shaders = srv::folder::changed();
	let other = kept::other_load(o);
	let keep = kept::offer(level_of(&state)) && !shaders && !other;
	if shaders || other { kept::no(); }
	*lock(&NEXT) = Some(Next::Run { gs: gs.clone(), shared: shared.clone(), shots, keep, shaders, size });
	let r = crate::game::Run { iso: iso.into(), fields: base + o.fields, card: card.into(), state: Some(state), gs };
	let sh = shared.clone();
	let game = std::thread::Builder::new().name("ee".into()).stack_size(256 << 20).spawn(move || crate::game::game(r, tx, sh)).map_err(|e| e.to_string())?;
	while !game.is_finished() {
		std::thread::sleep(Duration::from_millis(20));
		if outer.quit.load(Ordering::Relaxed) {
			field_owner::stop(&shared, true);
			shared.quit.store(true, Ordering::Relaxed);
		}
		let over = lock(&NOW).as_ref().filter(|n| n.1.elapsed() > n.2).map(|n| n.1.elapsed() - n.2);
		if let Some(late) = over {
			field_owner::stop(&shared, true);
			if !shared.quit.swap(true, Ordering::Relaxed) {
				eprintln!("serve: over the time, the game of this order is stopped");
				crate::movie::abort();
			}
			if late > Duration::from_secs(20) {
				end(Err("over the time, and the game did not stop: the server starts again".into()));
				rac_engine::closing::hard(3);
			}
		}
	}
	let field = shared.field.load(Ordering::Relaxed);
	LAST.store(field.max(base + 1), Ordering::Relaxed);
	// `more` answered an order that ran to its end; what is still open here did not.
	end(Err(match game.join() {
		Err(_) => "the game thread broke down (panic, see the log)".into(),
		Ok(()) if shared.quit.load(Ordering::Relaxed) => format!("over the time at field {}", srv::rel(field)),
		Ok(()) => format!("the game ended at field {} (see the log)", srv::rel(field)),
	}));
	Ok(())
}

/// The player folder's small files as they were at the start: an order that saves or changes an option does not touch the next one.
struct Kept(Vec<(std::path::PathBuf, Vec<u8>)>);

impl Kept {
	fn take() -> Kept {
		let d = rac_engine::pcopts::player_dir();
		let files = std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path());
		Kept(files.filter(|p| p.is_file() && p.extension().is_none_or(|x| x != "log") && p.metadata().is_ok_and(|m| m.len() < 32 << 20)).filter_map(|p| Some((p.clone(), std::fs::read(p).ok()?))).collect())
	}

	fn back(&self) {
		for (p, b) in &self.0 {
			if std::fs::read(p).ok().as_ref() != Some(b) && let Err(e) = std::fs::write(p, b) {
				eprintln!("serve: {}: {e}", p.display());
			}
		}
	}
}
