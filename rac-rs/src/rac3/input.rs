//! Keyboard + controller to the game's pad word: the engine's generic key table (`rac_engine::input::kbm`), the first controller
//! (`input::pad::read`), merged as R&C1 / R&C2 do (buttons OR-ed, per stick axis the larger deflection).

use rac_engine::input::kbm::{self, Input, Mouse};
use std::collections::HashSet;
use winit::keyboard::KeyCode;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

/// The pad of this moment: `(buttons, [rx, ry, lx, ly])` with 0x80 = centred. R&C3's own table (`kbm_table.rs`, rebound on the
/// Controls tab); `mouse` = the five buttons (left, middle, right, back, forward); wheel notches are taps (`pc_controls`). `menu` is
/// a menu screen's buttons for the keyboard's Menu layer, or None to follow the current screen.
#[cfg_attr(not(test), allow(dead_code))]
pub fn poll(held: &HashSet<KeyCode>, mouse: [bool; 5]) -> (u16, [u8; 4]) {
	poll_in(held, mouse, None)
}

pub fn poll_in(held: &HashSet<KeyCode>, mouse: [bool; 5], menu: Option<kbm::MenuCtx>) -> (u16, [u8; 4]) {
	poll_std(held, mouse, menu, false)
}

/// [b17 F, RV16 C M2] The controller reads the standard layout (not the player's remap) while a menu has the pad: `frozen` (the
/// host's frozen picture = the retail pause pages and vendors), the PC page (`ui::is_open`), the retail Options page
/// (`modern_open::options_up`) or a `menu` context. So a remap that leaves Cross or Triangle with no button cannot lock a
/// controller-only player out of the pause pages and the PC page (the way back to Reset controller). The title menu has no
/// such flag: pad_binds.rs `act` refuses clearing the last button of Jump (Cross) and Quick Select (Triangle) for it.
pub fn std_layout(menu: bool, frozen: bool) -> bool {
	menu || frozen || rac_engine::ui::is_open() || crate::modern_open::options_up()
}

/// One stream of keys: the menu latch and the engine's hand (hold / toggle, steering ramp, press or hold to interact, keys held
/// across a change of situation). The window and a field recording have one each. [b159 CONTROLS2]
pub(crate) struct Stream {
	latch: crate::kbm_table::Latch,
	hand: kbm::Hand,
	/// The native title / slot pages are up: Enter and Esc work there (`menu_keys::title`). Set by the caller before each sample.
	pub title: bool,
}

impl Stream {
	pub const fn new() -> Self {
		Self { latch: crate::kbm_table::Latch::new(), hand: kbm::Hand::new(), title: false }
	}
}

/// The native title / slot pages are up and no film plays over them: in a film Enter and Esc are Start, as in play.
pub(crate) fn title_up() -> bool {
	crate::nm1_native::is_up() && !crate::movie::playing()
}

/// [062] Pressed since the last poll: a press shorter than one redraw (a slow picture) must not get lost.
static PRESSED: Mutex<(Vec<KeyCode>, [bool; 5])> = Mutex::new((Vec::new(), [false; 5]));

/// Window: a key or a mouse button (0 to 4) went down for the game.
pub(crate) fn press(key: Option<KeyCode>, button: Option<usize>) {
	let mut p = PRESSED.lock().unwrap_or_else(|e| e.into_inner());
	if let Some(k) = key.filter(|k| !p.0.contains(k)) { p.0.push(k); }
	if let Some(b) = button.and_then(|b| p.1.get_mut(b)) { *b = true; }
}

static WINDOW: Mutex<Stream> = Mutex::new(Stream::new());
/// When the window polled last (the steering ramp runs in seconds).
static POLLED: Mutex<Option<Instant>> = Mutex::new(None);
/// The Charge Boots key is down (`pc::DASH`), for the game thread.
static DASH: AtomicBool = AtomicBool::new(false);

/// Use exactly the same layer transition, shadowing and bindings in the
/// window and in field recordings. Each source retains its own stream. `dt` = seconds since its last call.
pub(crate) fn keyboard(
	stream: &mut Stream, dt: f32,
	menu: Option<kbm::MenuCtx>,
	keys: impl Iterator<Item = KeyCode>,
	raw: &dyn Fn(Input) -> bool,
	binds: &kbm::Binds,
) -> kbm::Out {
	// Preserve the window's transition set. Wheel taps and side buttons
	// are still evaluated, but they never enter the held-across set.
	let all: Vec<_> = keys.map(Input::Key).chain([Mouse::Left, Mouse::Middle, Mouse::Right].map(Input::Mouse)).collect();
	let Stream { latch, hand, title } = stream;
	let title = *title && menu.is_none();
	latch.update(menu.is_some() || title, raw, &all);
	let pressed = |i| raw(i) && latch.counts(i);
	let swapped = title && crate::button_swap::on(&crate::options::get());
	let title_key = |i| if title { crate::menu_keys::title(i, &crate::kbm_table::TABLE, binds, kbm::layout(), swapped) } else { None };
	let held = |i| pressed(i) && title_key(i).is_none();
	let ctx = kbm::Ctx::live(menu); // [b159 CONTROLS2] with the situation and the offer of this field
	let table = &crate::kbm_table::TABLE;
	let mut out = hand.field(table, binds, &held, &ctx, dt);
	crate::wheel_use::note_key(hand.interact_bit());
	crate::branch_keys::sample(menu, &mut out.buttons, &held);
	if menu.is_none() && !title { out.buttons = crate::camera_mode::keys(out.buttons); }
	for k in [KeyCode::Enter, KeyCode::NumpadEnter, KeyCode::Escape].map(Input::Key) {
		if let Some(bit) = title_key(k).filter(|_| pressed(k)) { out.buttons |= bit; }
	}
	out
}

/// `poll_in` with the host's frozen flag (host.rs `redraw`).
pub fn poll_std(held: &HashSet<KeyCode>, mouse: [bool; 5], menu: Option<kbm::MenuCtx>, frozen: bool) -> (u16, [u8; 4]) {
	let pad = rac_engine::input::pad::read();
	if let Some((p, _)) = &pad { rac_engine::awake::pad_read(p); }
	poll_with_pad(held, mouse, menu, frozen, pad)
}

pub(crate) fn poll_with_pad(
	held: &HashSet<KeyCode>, mouse: [bool; 5], menu: Option<kbm::MenuCtx>, frozen: bool,
	pad: Option<(rac_engine::input::pad::PadState, u32)>,
) -> (u16, [u8; 4]) {
	let menu = crate::menu_keys::ctx(menu, frozen); // [b20 K] the Menu layer in frozen retail screens (menu_keys.rs)
	let standard = std_layout(menu.is_some(), frozen);
	kbm::ensure_table(&crate::kbm_table::TABLE);
	let allow = !rac_engine::ui::is_open() && crate::mods_omni::mods_running() && !crate::vendor_net::free(); // [P83]
	let no_keys = allow && (crate::omni_pc::modal() || rac_engine::omni::input::keyboard_taken());
	let no_mouse = allow && rac_engine::omni::input::mouse_owned();
	// A key or button let go before this poll is still down for it once (`press`).
	let (new, down) = std::mem::take(&mut *PRESSED.lock().unwrap_or_else(|e| e.into_inner()));
	let mouse: [bool; 5] = std::array::from_fn(|i| mouse[i] || down[i]);
	let more: HashSet<KeyCode>;
	let held = if new.iter().all(|k| held.contains(k)) { held } else { more = held.iter().copied().chain(new).collect(); &more };
	let raw = |i: Input| match i {
		Input::Key(k) => !no_keys && held.contains(&k),
		_ if no_mouse => false,
		Input::Mouse(Mouse::Left) => mouse[0],
		Input::Mouse(Mouse::Middle) => mouse[1],
		Input::Mouse(Mouse::Right) => mouse[2],
		Input::Mouse(Mouse::Back) => mouse[3],
		Input::Mouse(Mouse::Forward) => mouse[4],
		Input::Wheel(w) => crate::pc_controls::wheel_down(w),
	};
	let binds = kbm::binds();
	let now = Instant::now();
	let dt = POLLED.lock().unwrap_or_else(|e| e.into_inner()).replace(now).map_or(0.0, |t| (now - t).as_secs_f32()).min(0.1);
	let mut stream = WINDOW.lock().unwrap_or_else(|e| e.into_inner());
	stream.title = title_up();
	let o = keyboard(&mut stream, dt, menu, held.iter().copied(), &raw, &binds);
	crate::weapon_keys::keys(o.pc);
	note_dash(o.pc);
	drop(stream);
	let moved = pad.is_some_and(|(p, _)| p.sticks[2..].iter().any(|&v| (v as i32 - 0x80).abs() > 0x30));
	crate::quick_pick::note_left(false, !moved && o.sticks[2..] != [0x80; 2]);
	let (mut b, mut s) = (o.buttons, o.sticks);
	if let Some((p, phys)) = pad {
		crate::kbm_prompts::note_pad(&p); // [b22 K] real pad input: the prompts show the pad's glyphs
		// A pad capture on the Controls tab takes the controller (the game gets none); menus read the standard layout (`std_layout`).
		let mut prev = PREV.load(std::sync::atomic::Ordering::Relaxed);
		let capturing = crate::pad_binds::poll_capture(phys, &mut prev);
		PREV.store(prev, std::sync::atomic::Ordering::Relaxed);
		let pad_buttons = if capturing { 0 } else { kbm::eval_pad(kbm::table(), &crate::pad_binds::game_binds(standard), phys, None).buttons };
		(b, s) = rac_engine::input::pad::merge((b, s), &rac_engine::input::pad::PadState { buttons: pad_buttons, sticks: p.sticks });
	}
	TAPS.fetch_or(b as u32, std::sync::atomic::Ordering::Relaxed);
	(b, s)
}

/// [b20 K] Tap latch (R&C2 `pc_taps.rs`, R&C1 `press_key`): every button a window poll saw down since the game thread's last read.
/// The window polls once per redraw, the game reads once per field: a key or click pressed and released between two field reads
/// (a fast tap) never reached the game. Now it is held for that one field. Hidden runs (no window input) are unchanged.
static TAPS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub(crate) fn clear_taps() {
	TAPS.store(0, std::sync::atomic::Ordering::Relaxed);
	*PRESSED.lock().unwrap_or_else(|e| e.into_inner()) = Default::default();
	crate::weapon_keys::keys(0);
	note_dash(0);
	WINDOW.lock().unwrap_or_else(|e| e.into_inner()).hand.clear(); // [b159 CONTROLS2]
}

/// [b159 CONTROLS2] The PC action bits of a poll: is the Charge Boots key down?
pub(crate) fn note_dash(pc: u32) {
	DASH.store(pc & 1 << kbm::pc::DASH != 0, Ordering::Relaxed);
}

/// [b159 CONTROLS2] Game thread, once per field: the Charge Boots key plays retail's double tap and hold of the crouch button R1 [C, text
/// 0x3d0: "fired by double tapping the crouch button"]. On foot only.
pub fn dash(d: &mut kbm::steer::Dash, ram: &[u8], frozen: bool, pb: &mut u16) {
	const R1: u16 = 8;
	let on = DASH.load(Ordering::Relaxed) && !frozen && crate::situation::of(ram) == kbm::Sit::Foot;
	d.field(on, R1, pb);
}

/// Game thread, once per field: the shared pad plus the latched taps.
pub fn game_pad(p: u64) -> (u16, [u8; 4]) {
	if crate::director::flying() { return (0, [0x80; 4]); }
	let (b, s) = unpack(p);
	(b | TAPS.swap(0, std::sync::atomic::Ordering::Relaxed) as u16, s)
}

/// The controller buttons held at the last poll (a pad capture binds the first new one).
static PREV: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Packs the pad for the atomic the window shares with the game thread.
pub fn pack(b: u16, s: [u8; 4]) -> u64 {
	(b as u64) << 32 | u32::from_le_bytes(s) as u64
}

pub fn unpack(p: u64) -> (u16, [u8; 4]) {
	((p >> 32) as u16, (p as u32).to_le_bytes())
}

#[cfg(test)]
mod tests {
	use super::*;
	use rac_engine::input::pad::{PadState, merge};

	#[test]
	fn a_tap_seen_by_a_redraw_reaches_the_next_field_once() {
		TAPS.fetch_or(0x40, std::sync::atomic::Ordering::Relaxed);
		assert_eq!(game_pad(pack(0, [0x80; 4])).0, 0x40, "released before the field: still pressed once");
		assert_eq!(game_pad(pack(0, [0x80; 4])).0, 0, "and only once");
	}

	#[test]
	fn pack_round_trip() {
		let (b, s) = (0x1234u16, [0x80, 0x7f, 0x01, 0xff]);
		assert_eq!(unpack(pack(b, s)), (b, s));
	}

	#[test]
	fn pad_merge_ors_buttons_and_keeps_the_larger_deflection() {
		let kb = (0x0040u16, [0x80, 0x80, 0x90, 0x20]);
		let pad = PadState { buttons: 0x0800, sticks: [0x80, 0x80, 0x10, 0x30] };
		let (b, s) = merge(kb, &pad);
		assert_eq!(b, 0x0840);
		assert_eq!(s, [0x80, 0x80, 0x10, 0x20]);
	}
}
