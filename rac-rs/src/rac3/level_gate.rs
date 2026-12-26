//! [PC] R&C3's side of `rac_engine::level_gate`: where the game is stopped before the code of a map runs whose files are still coming.
//! [C, PAL boot program and the level images] Whoever travels (front end 0x3bd6b0, level code 0x4d7928) writes the target map to `CUR_LEVEL` before
//! it loads the image. After the flight the old image returns to the boot loop 0x13b3c8: `jalr entry; jal COPY; FlushCache(0); FlushCache(2)`.
//! COPY moves the new image into place, so its entry is the last moment without a byte of the new code. The hook there ends the field through the
//! vblank callback, as a movie does (movie.rs), and the game loop starts no other field until the gate is open (`wait_idle`).
//! Before that the Galactic Map asks (`choice`): go and wait there, or stay and play on. The hook is the net for the flights nobody chooses.
use crate::addrs::{CUR_LEVEL, u32_at};
use crate::shared::Shared;
use ee_oracle::cpu::Cpu;
use rac_engine::level_gate::{self as gate, Need};
use rac_engine::ui::prim::Symbol;
use rac_engine::viewer::wait_card::{self, Answer, Key, Page, View};
use rac_engine::viewer::{Camera, Gpu};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};
use std::time::{Duration, Instant};
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::keyboard::{KeyCode, PhysicalKey};

/// The boot program's copy function: start, end, first words, hash of its words.
const COPY: (u32, u32) = (0x13_aff8, 0x13_b0c8);
const HEAD: [u32; 4] = [0x3c03_001d, 0x8c63_4b50, 0x0000_482d, 0x8c62_0000];
const HASH: u64 = 0x3f59_d202_699a_f883;

const TRIANGLE: u16 = 0x10;
const CIRCLE: u16 = 0x20;
const CROSS: u16 = 0x40;
const START: u16 = 0x800;

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
	m.lock().unwrap_or_else(|e| e.into_inner())
}

/// movie.rs `flushed`: installs the stop once the boot program is unpacked.
pub(crate) fn flushed(c: &mut Cpu) {
	static DONE: AtomicBool = AtomicBool::new(false);
	if DONE.load(Ordering::Relaxed) || (0..4).any(|k| u32_at(&c.mem.ram, COPY.0 + 4 * k) != Some(HEAD[k as usize])) {
		return;
	}
	DONE.store(true, Ordering::Relaxed);
	if ee_oracle::rec::hash(&c.mem, COPY.0, COPY.1) != HASH {
		eprintln!("FAULT gate: the boot program's copy function is not the known one, maps without files are not waited for");
		return;
	}
	static HAND: [ee_oracle::rec::Hand; 1] = [ee_oracle::rec::Hand { entry: COPY.0, end: COPY.1, hash: HASH, est: 0, f: before_copy }];
	ee_oracle::rec::register_hand(&HAND);
	c.add_host_stub(COPY.0, "rc3_map_gate", HEAD, before_copy);
}

/// The map the game loop has to open before the next field (0: none).
static REQUEST: AtomicU32 = AtomicU32::new(0);

/// The hook: never replaces the function (false: retail goes on).
fn before_copy(c: &mut Cpu) -> bool {
	let Some(map) = u32_at(&c.mem.ram, CUR_LEVEL).filter(|&l| crate::planets::get(l).is_some()) else { return false };
	if gate::need(map) == Need::Nothing {
		open_library(map);
		return false;
	}
	let Some(mut f) = c.vblank_cb.take() else {
		eprintln!("FAULT gate: map {map:02} cannot be waited for here, the game goes on");
		open_library(map);
		return false;
	};
	REQUEST.store(map, Ordering::Release);
	f(c);
	if c.vblank_cb.is_none() {
		c.vblank_cb = Some(f);
	}
	false
}

fn open_library(map: u32) {
	if let Err(e) = crate::game_code::open_map(map) {
		eprintln!("FAULT gate: game library of map {map:02}: {}", e.replace('\n', " "));
	}
}

/// Everything that was read at the start and names files of this map.
fn read_again(map: u32) {
	open_library(map);
	rac_engine::viewer::studio::reload();
	rac_engine::texpack::reload();
}

fn hold(map: u32, sh: &Shared) -> bool {
	let quit = || sh.quit.load(Ordering::Relaxed) || sh.quit_req.load(Ordering::Relaxed);
	let title = || {
		let ok = restart();
		if ok {
			sh.quit.store(true, Ordering::Relaxed);
		}
		ok
	};
	gate::hold(map, quit, title, || read_again(map))
}

/// The game loop, before it starts a field. False: the game ends.
pub(crate) fn wait_idle(sh: &Shared) -> bool {
	match REQUEST.swap(0, Ordering::AcqRel) {
		0 => true,
		map => hold(map, sh),
	}
}

/// A quick save starts inside its map and never passes the copy function. Once the window is up, before the first field. False: the game ends.
pub(crate) fn resumed(m: &mut ee_oracle::Machine, sh: &Shared) -> bool {
	let Some(map) = u32_at(&m.cpu.mem.ram, CUR_LEVEL).filter(|&l| crate::planets::get(l).is_some()) else { return true };
	let need = gate::need(map);
	if need == Need::Nothing {
		open_library(map);
	} else if !hold(map, sh) {
		return false;
	}
	// The table was built before the map's library was open. No field has run, so no compiled function is on the way.
	if need != Need::Nothing || !crate::linked() {
		m.enable_rec();
	}
	true
}

/// Back to the title: the program starts again without a save; the new one waits until this one has ended (states.rs `wait_for_parent`).
fn restart() -> bool {
	let Ok(exe) = std::env::current_exe() else { return false };
	let mut c = std::process::Command::new(exe);
	c.args(std::env::args().skip(1)).env(crate::states::PARENT_ENV, std::process::id().to_string());
	for k in ["RAC3_STATE", "RAC3_QLOAD_AT", "RAC3_QSAVE_AT", "RAC3_TRAVEL"] {
		c.env_remove(k);
	}
	match c.spawn() {
		Ok(_) => {
			eprintln!("gate: back to the title, the program starts again");
			rac_engine::closing::hand_over();
			true
		}
		Err(e) => {
			eprintln!("gate: back to the title: {e}");
			false
		}
	}
}

// ---- the question on the Galactic Map ----

struct Asked {
	map: u32,
	since: Instant,
	/// The last field the map page was up: without it the question is gone.
	alive: Instant,
}

struct Choice {
	asked: Option<Asked>,
	last: u16,
	/// Buttons still down from the answer: the game must not see them.
	mute: u16,
}

static CHOICE: Mutex<Choice> = Mutex::new(Choice { asked: None, last: 0, mute: 0 });
/// An answer by key or mouse: 1 yes, 2 no.
static ANSWER: AtomicU8 = AtomicU8::new(0);

fn pad_answer(edge: u16) -> Option<Answer> {
	if edge & CROSS != 0 {
		Some(Answer::Yes)
	} else {
		(edge & (CIRCLE | TRIANGLE | START) != 0).then_some(Answer::No)
	}
}

impl Choice {
	/// One field of the map page. `map`: the destination under the cursor when it can be chosen. True: just asked.
	fn step(&mut self, map: Option<u32>, buttons: &mut u16, answer: Option<Answer>, need: impl Fn(u32) -> Need, now: Instant) -> bool {
		let edge = *buttons & !self.last;
		self.last = *buttons;
		self.mute &= *buttons;
		let Some(a) = self.asked.as_mut() else {
			*buttons &= !self.mute;
			if let Some(m) = map.filter(|&m| edge & CROSS & !self.mute != 0 && need(m) == Need::Wait) {
				self.asked = Some(Asked { map: m, since: now, alive: now });
				*buttons = 0;
				return true;
			}
			return false;
		};
		a.alive = now;
		let held = std::mem::take(buttons);
		// Its files came while the question was up: the choice was made already.
		let answer = if map != Some(a.map) {
			Some(Answer::No)
		} else if need(a.map) != Need::Wait {
			Some(Answer::Yes)
		} else {
			answer.or_else(|| pad_answer(edge))
		};
		if let Some(r) = answer {
			self.asked = None;
			// The game saw no button while the question was up: this field is a fresh press.
			if r == Answer::Yes {
				*buttons = CROSS;
			}
			self.mute = held & !*buttons;
		}
		false
	}
}

/// battle_menu.rs `field`, on the Galactic Map only, before anybody looks at the buttons.
pub(crate) fn choice(map: Option<u32>, buttons: &mut u16) {
	let answer = match ANSWER.swap(0, Ordering::Relaxed) {
		1 => Some(Answer::Yes),
		2 => Some(Answer::No),
		_ => None,
	};
	let mut c = lock(&CHOICE);
	if !asking_in(&c) {
		c.asked = None; // left over from an earlier visit
	}
	if c.step(map, buttons, answer, gate::need, Instant::now()) {
		eprintln!("gate: map {:02} was chosen before its files are there: asked", map.unwrap_or(0));
		gate::want(map.unwrap_or(0));
	}
}

fn asking_in(c: &Choice) -> bool {
	c.asked.as_ref().is_some_and(|a| a.alive.elapsed() < Duration::from_millis(400))
}

/// The question is up: the sticks and the mouse belong to it too.
pub(crate) fn asking() -> bool {
	asking_in(&lock(&CHOICE))
}

// ---- the window's side ----

#[derive(Default)]
struct Screen {
	opened: Option<Instant>,
	last: u16,
	leaving: bool,
	shots: u32,
	alt: bool,
	at: (f32, f32),
}
static SCREEN: Mutex<Screen> = Mutex::new(Screen { opened: None, last: 0, leaving: false, shots: 0, alt: false, at: (0.0, 0.0) });

fn keys() -> (Key, Key) {
	if crate::kbm_prompts::keyboard() {
		return (Key::Name("Enter"), Key::Name("Esc"));
	}
	let look = crate::host_screens::look();
	let pad = |s| Key::Pad(look.glyphs.glyph(crate::kbm_prompts::physical_symbol(s)));
	(pad(Symbol::Cross), pad(Symbol::Triangle))
}

fn current(s: &Screen) -> Option<Page> {
	match gate::held() {
		Some(h) if h.reading => Some(Page::Waiting { reading: true }),
		Some(_) if s.leaving => Some(Page::Leave),
		Some(_) => Some(Page::Waiting { reading: false }),
		None => asking().then_some(Page::Go),
	}
}

fn answered(s: &mut Screen, page: &Page, a: Answer) {
	match (page, a) {
		(Page::Waiting { reading: false }, Answer::No) => s.leaving = true,
		(Page::Leave, Answer::Yes) => gate::leave(),
		(Page::Leave, Answer::No) => s.leaving = false,
		(Page::Go, _) => ANSWER.store(if a == Answer::Yes { 1 } else { 2 }, Ordering::Relaxed),
		_ => (),
	}
}

/// host.rs `paint`: while the game is held this page is the whole picture. True: drawn, nothing else may be.
pub(crate) fn paint(g: &mut Gpu, sh: &Shared) -> bool {
	let mut s = lock(&SCREEN);
	let Some(h) = gate::held() else {
		if s.opened.take().is_some() {
			g.ui_gpu.set_scene(Vec::new());
			(s.leaving, s.shots) = (false, 0);
		}
		return false;
	};
	let pad = crate::input::unpack(sh.pad.load(Ordering::Relaxed)).0;
	// A button that is already down when the page comes up is no answer.
	let edge = if s.opened.is_some() { pad & !s.last } else { 0 };
	s.last = pad;
	let time = s.opened.get_or_insert_with(Instant::now).elapsed().as_secs_f32();
	if let Some(p) = current(&s) {
		if let Some(a) = pad_answer(edge) {
			answered(&mut s, &p, a);
		}
	}
	let page = current(&s).unwrap_or(Page::Waiting { reading: h.reading });
	let (yes, no) = keys();
	let prims = wait_card::page(&View { page, progress: &h.progress, refused: rac_engine::refused::count(), lang: crate::l10n::lang(), yes, no, time });
	let (w, ht) = (g.config.width as f32, g.config.height as f32);
	g.hud.clear();
	rac_engine::overlay::rect(&mut g.hud, [0.0, 0.0, w, ht], [0.0, 0.0, 0.0, 1.0]);
	g.ui_gpu.clear_world_hud();
	g.ui_gpu.orbit.close();
	g.ui_gpu.set_scene(prims);
	rac_engine::viewer::fgen_follow::set_flat_picture(true);
	let shot = shot_due(&mut s, time);
	drop(s);
	const FLAT: Camera = Camera { pos: [0.0; 3], yaw: 0.0, pitch: 0.0, tan_half: 0.5, up: [0.0, 0.0, 1.0] };
	let img = g.draw(&FLAT, shot.is_some());
	if let (Some(p), Some(i)) = (shot, img) {
		if let Err(e) = std::fs::write(&p, rac_engine::render::png(&i)) {
			eprintln!("gate: {}: {e}", p.display());
		}
	}
	gate::painted();
	// Nothing on the page needs more than 60 pictures a second.
	std::thread::sleep(Duration::from_millis(12));
	true
}

/// `RAC_GATE_SHOT=<folder>` (tests): a picture of the page 1 s after it came up, then every 5 s, at most 40.
fn shot_due(s: &mut Screen, time: f32) -> Option<std::path::PathBuf> {
	static DIR: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
	let dir = DIR.get_or_init(|| std::env::var_os("RAC_GATE_SHOT").map(Into::into)).as_ref()?;
	if s.shots >= 40 || time < 1.0 + 5.0 * s.shots as f32 {
		return None;
	}
	s.shots += 1;
	Some(dir.join(format!("gate_{:02}.png", s.shots)))
}

/// host.rs `draw_pages`, last: the question over the Galactic Map.
pub(crate) fn question(g: &mut Gpu) {
	let Some(since) = lock(&CHOICE).asked.as_ref().filter(|a| a.alive.elapsed() < Duration::from_millis(400)).map(|a| a.since) else { return };
	let (yes, no) = keys();
	let mut prims = g.ui_gpu.scene().map(<[_]>::to_vec).unwrap_or_default();
	let progress = progress_now();
	prims.extend(wait_card::page(&View {
		page: Page::Go,
		progress: &progress,
		refused: rac_engine::refused::count(),
		lang: crate::l10n::lang(),
		yes,
		no,
		time: since.elapsed().as_secs_f32(),
	}));
	g.ui_gpu.set_scene(prims);
}

/// The launcher's file, read at most twice a second.
fn progress_now() -> gate::Progress {
	static LAST: Mutex<Option<(Instant, gate::Progress)>> = Mutex::new(None);
	let mut l = lock(&LAST);
	match l.as_ref().filter(|x| x.0.elapsed() < Duration::from_millis(500)) {
		Some(x) => x.1.clone(),
		None => {
			let p = gate::progress();
			*l = Some((Instant::now(), p.clone()));
			p
		}
	}
}

/// host.rs `dispatch`, before every other page: keys and mouse of our pages. True: taken. F11, Alt+Enter, Alt+F4 and the window's own events pass.
pub(crate) fn event(e: &WindowEvent, win: (u32, u32)) -> bool {
	let mut s = lock(&SCREEN);
	match e {
		WindowEvent::Focused(false) => s.alt = false,
		WindowEvent::KeyboardInput { event: k, .. } if matches!(k.physical_key, PhysicalKey::Code(KeyCode::AltLeft | KeyCode::AltRight)) => {
			s.alt = k.state == ElementState::Pressed;
			return false;
		}
		WindowEvent::CursorMoved { position, .. } => s.at = (position.x as f32, position.y as f32),
		_ => (),
	}
	let Some(page) = current(&s) else { return false };
	match e {
		WindowEvent::KeyboardInput { event: k, .. } => {
			let PhysicalKey::Code(code) = k.physical_key else { return false };
			// A release always passes, or a key that went down before would stay down for the game.
			if k.state != ElementState::Pressed || s.alt || matches!(code, KeyCode::F11) {
				return false;
			}
			let a = match code {
				KeyCode::Enter | KeyCode::NumpadEnter => Some(Answer::Yes),
				KeyCode::Escape | KeyCode::Backspace => Some(Answer::No),
				_ => None,
			};
			if let Some(a) = a.filter(|_| !k.repeat) {
				answered(&mut s, &page, a);
			}
			true
		}
		WindowEvent::MouseInput { state, button, .. } => {
			if *state != ElementState::Pressed {
				return false;
			}
			let (x, y) = rac_engine::ui::kit::Scale::fit(win.0, win.1).to_design(s.at.0, s.at.1);
			if let Some(a) = wait_card::hit(&page, x, y).filter(|_| *button == MouseButton::Left) {
				answered(&mut s, &page, a);
			}
			true
		}
		WindowEvent::MouseWheel { .. } | WindowEvent::CursorMoved { .. } => true,
		_ => false,
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn choice() -> Choice {
		Choice { asked: None, last: 0, mute: 0 }
	}
	const WAIT: fn(u32) -> Need = |_| Need::Wait;

	fn field(c: &mut Choice, map: Option<u32>, down: u16, a: Option<Answer>, need: fn(u32) -> Need) -> u16 {
		let mut b = down;
		c.step(map, &mut b, a, need, Instant::now());
		b
	}

	#[test]
	fn a_complete_map_is_not_asked_about() {
		let mut c = choice();
		assert_eq!(field(&mut c, Some(4), CROSS, None, |_| Need::Nothing), CROSS);
		assert!(c.asked.is_none());
		assert_eq!(field(&mut c, None, 0, None, WAIT), 0);
		assert_eq!(field(&mut c, None, CROSS, None, WAIT), CROSS, "a locked place: the game's own answer");
	}

	#[test]
	fn staying_shows_the_game_no_button() {
		let mut c = choice();
		assert_eq!(field(&mut c, Some(4), CROSS, None, WAIT), 0);
		assert!(c.asked.is_some());
		assert_eq!(field(&mut c, Some(4), CROSS, None, WAIT), 0, "still down from the choice: no answer");
		assert!(c.asked.is_some());
		assert_eq!(field(&mut c, Some(4), 0, None, WAIT), 0);
		assert_eq!(field(&mut c, Some(4), CIRCLE, None, WAIT), 0);
		assert!(c.asked.is_none());
		assert_eq!(field(&mut c, Some(4), CIRCLE, None, WAIT), 0, "until it is released");
		assert_eq!(field(&mut c, Some(4), 0, None, WAIT), 0);
		assert_eq!(field(&mut c, Some(4), CIRCLE, None, WAIT), CIRCLE);
	}

	#[test]
	fn going_is_one_fresh_press() {
		let mut c = choice();
		field(&mut c, Some(4), CROSS, None, WAIT);
		assert_eq!(field(&mut c, Some(4), 0, Some(Answer::Yes), WAIT), CROSS);
		assert!(c.asked.is_none());
		assert_eq!(field(&mut c, Some(4), 0, None, WAIT), 0);
		// Files that arrive meanwhile answer by themselves.
		field(&mut c, Some(5), CROSS, None, WAIT);
		assert_eq!(field(&mut c, Some(5), 0, None, |_| Need::Refresh), CROSS);
		// Another destination under the cursor: the question is void.
		field(&mut c, Some(6), CROSS, None, WAIT);
		assert_eq!(field(&mut c, Some(7), 0, Some(Answer::Yes), WAIT), 0);
	}

	#[test]
	fn the_copy_function_is_the_discs() {
		let Ok(b) = std::fs::read("./full/f19_ram.bin") else { return };
		for (k, w) in HEAD.iter().enumerate() {
			assert_eq!(u32_at(&b, COPY.0 + 4 * k as u32), Some(*w));
		}
	}
}
