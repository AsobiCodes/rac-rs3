//! [PC] R&C3's Controls tab rows (build 16 items 8 + 9; ported from R&C2 `pc_controls.rs`; the engine side is `engine/input/kbm`):
//! [b159 CONTROLS2] the engine's pages (`kbm::page_ui`: one per situation, one with the options) for R&C3's table; the value text is the binding
//! ("Space / G", "LMB / G", "-" for an empty slot). Enter, a click or Right on a row captures its first slot, Left the second one, Backspace clears the last used
//! slot; "Reset keyboard and mouse" puts every default back. A capture takes the next key, mouse button (the five) or wheel notch
//! (`event`, window thread); Esc, or 8 seconds of nothing, cancels it. Rows are `RowKind::Bind`: the engine reports 1 / 2 / 3
//! through `Pack::ui` `set` (`act`), `get` answers 0 and `value` keeps the text fresh. The "Show" row switches the bind rows to the
//! controller view (`pad_binds.rs`).
//!
//! This file only DESCRIBES the rows and acts on them: the pack's `ui` hooks (package M's Options screen) place `sections()` in the
//! Controls tab and forward `value` / `act`; the window forwards its events to `event` and calls `tick` every redraw; the owner of the
//! options file calls `load` at start and writes the `(key, value)` lines `tick` returns (`kbm`, `gamepad`, `keys` / `pad` dropped,
//! the mouse rows, the glyph style).
//!
//! The wheel: a notch bound to an action presses it for `TAP` (a tap, `note_wheel`, read by `input::poll`).
use crate::pc_mouse;
use rac_engine::input::kbm::page_ui::{self, Target};
use rac_engine::input::kbm::{self, names, Cap, Input, Mouse, Wheel};
use rac_engine::ui::{live, Cost, RowKind, UiRow, UiSection, T5};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::keyboard::PhysicalKey;

/// A capture waits this long.
const CAPTURE_SECS: u64 = 8;
/// A wheel notch counts as a press for this long (the game reads the pad once per 20 ms field, at 50 / 60 Hz).
pub const TAP: Duration = Duration::from_millis(70);
/// [b17 F, RV16 C n1] Pixels of a touchpad scroll that make one wheel notch: one constant for the game's wheel taps (host.rs
/// `note_wheel`), the capture here and the PC page (host/screens.rs).
pub const WHEEL_PX: f32 = 120.0;

/// One row of an Options table (R&C2's `modern_rows::row`).
pub const fn row(id: &'static str, kind: RowKind, label: T5, desc: T5, values: &'static [T5], def: i32, cost: Cost, needs: Option<rac_engine::ui::Needs>) -> UiRow {
	UiRow { id, kind, label, desc, values, def, cost, needs, note: None }
}

/// A slider row kind from `min` to `max` in `step`s with `unit` after the number.
pub const fn slider(min: i32, max: i32, step: i32, unit: &'static str) -> RowKind {
	RowKind::Slider { min, max, step, unit }
}

// Not retail text (the table's own words; native-speaker review wanted, as R&C1's and R&C2's Controls tab).
const PRESS_KEY: T5 = ["Press a key/button", "Touche ou bouton", "Taste/Maustaste", "Tecla o bot\u{f3}n", "Tasto o pulsante"];
const REFUSED: T5 = [
	"Pause must keep one key or button",
	"Pause doit garder une touche ou un bouton",
	"Pause muss eine Taste oder einen Knopf behalten",
	"Pausa debe conservar una tecla o bot\u{f3}n",
	"Pausa deve mantenere un tasto o pulsante",
];
const RESET_LABEL: T5 = ["Reset keyboard and mouse", "R\u{e9}initialiser clavier et souris", "Tastatur und Maus zur\u{fc}cksetzen", "Restaurar teclado y rat\u{f3}n", "Ripristina tastiera e mouse"];
const RESET_DESC: T5 = [
	"Puts every key and mouse button back to the defaults.",
	"Remet toutes les touches et tous les boutons de la souris par d\u{e9}faut.",
	"Setzt alle Tasten und Maustasten auf die Standardwerte zur\u{fc}ck.",
	"Devuelve todas las teclas y botones del rat\u{f3}n a su valor original.",
	"Riporta tutti i tasti e i pulsanti del mouse ai valori predefiniti.",
];
pub static RESET: [UiRow; 2] = [row("bind_reset", RowKind::Bind, RESET_LABEL, RESET_DESC, &[], 0, Cost::None, None), crate::pad_binds::RESET_PAD];
pub const S_RESET: T5 = ["Reset", "R\u{e9}initialiser", "Zur\u{fc}cksetzen", "Restaurar", "Ripristina"];

/// The sections of the Controls tab in their order: the device view, the engine's pages (one per situation and the options, chosen by the
/// row "Controls for"), the mouse rows, the glyph style, Reset.
pub fn sections() -> Vec<UiSection> {
	kbm::ensure_table(&crate::kbm_table::TABLE);
	let mut v = vec![UiSection { title: crate::pad_binds::S_VIEW, rows: &crate::pad_binds::VIEW_ROWS }];
	v.extend(pages().iter().map(|s| UiSection { title: s.title, rows: s.rows }));
	v.extend([
		UiSection { title: pc_mouse::S_MOUSE, rows: &pc_mouse::ROWS },
		UiSection { title: crate::pc_prompts::S_GLYPHS, rows: &crate::pc_prompts::ROWS },
		crate::opt_rows_stick::section(), // [b23 P5] Controller: Stick dead zone
		UiSection { title: S_RESET, rows: &RESET },
	]);
	v
}

/// [b159 CONTROLS2] The engine's rows for R&C3's table (`kbm::page_ui`), built once.
fn pages() -> &'static [UiSection] {
	static ALL: std::sync::OnceLock<Vec<UiSection>> = std::sync::OnceLock::new();
	ALL.get_or_init(|| page_ui::sections(&crate::kbm_table::TABLE))
}

/// When the capture began and the action whose Pause refusal shows.
struct State {
	cap_since: Option<Instant>,
	refused: Option<(usize, Instant)>,
	/// Wheel notches of the last `TAP`: the direction and when.
	wheel: Option<(Wheel, Instant)>,
}
static STATE: Mutex<State> = Mutex::new(State { cap_since: None, refused: None, wheel: None });

fn st() -> std::sync::MutexGuard<'static, State> {
	STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// The language of the Options screen (0..5); package O's options set it (`set_lang`), English until then.
static LANG: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
pub fn set_lang(l: usize) {
	LANG.store(l.min(4), std::sync::atomic::Ordering::Relaxed);
}
fn lang() -> usize {
	LANG.load(std::sync::atomic::Ordering::Relaxed)
}

/// The action a row id names ("bind_jump@1" -> index of "jump").
#[cfg(test)]
fn action_of(id: &str) -> Option<usize> {
	match page_ui::target(id) {
		Some(Target::Action(a)) => Some(a),
		_ => None,
	}
}

/// The text of action `a`'s row: the capture prompt while it waits, a refusal for a few seconds, else "first / second".
pub fn text(a: usize) -> String {
	let l = lang();
	let refused = st().refused.is_some_and(|(x, t)| x == a && t.elapsed() < Duration::from_millis(2500));
	if crate::pad_binds::view_pad() {
		return crate::pad_binds::text(a, l, refused);
	}
	if matches!(kbm::capture_state(), Cap::Kbm(x, _) if x == a) {
		return PRESS_KEY[l].to_string();
	}
	if refused {
		return REFUSED[l].to_string();
	}
	let b = kbm::binds();
	let n = |i: Option<Input>| i.map_or("-".to_string(), names::short_name);
	// Two actions of one situation on one key: marked, and the row's note names the other (`value`).
	let mark = if b.shared(kbm::table(), a).is_empty() { "" } else { "  (!)" };
	format!("{} / {}{mark}", n(b.0[a][0]), n(b.0[a][1]))
}

/// `Pack::ui` `get` for the Controls tab's rows: a Bind row refreshes its text (value 0), the view row and the mouse / glyph rows
/// answer their value; None = not a row of this tab.
pub fn value(id: &str) -> Option<i32> {
	if id == "bind_view" {
		return Some(crate::pad_binds::view_pad() as i32);
	}
	if let Some(v) = pc_mouse::value(id).or_else(|| crate::pc_prompts::value(id)) {
		return Some(v);
	}
	if id == "bind_reset" || id == "bind_reset_pad" {
		return Some(0);
	}
	let g = page_ui::target(id)?;
	if matches!(g, Target::Tab | Target::Opt(_)) {
		return Some(page_ui::value(g));
	}
	let row = pages().iter().flat_map(|s| s.rows).find(|r| r.id == id)?.id;
	let Target::Action(a) = g else {
		live::set(row, 0, String::new());
		return Some(0);
	};
	live::set(row, 0, text(a));
	live::set_note(row, if crate::pad_binds::view_pad() { None } else { page_ui::conflict_note(a) });
	Some(0)
}

/// `Pack::ui` `set` for the Controls tab: a Bind row 1 / 2 = capture slot 1 / 2, 3 = clear, "bind_reset" 1 = reset everything; the
/// view, mouse and glyph rows set their values. True = it was a row of this tab.
pub fn act(id: &str, v: i32) -> bool {
	if id == "bind_view" {
		crate::pad_binds::set_view(v);
		return true;
	}
	if pc_mouse::set(id, v) || crate::pc_prompts::set(id, v) {
		return true;
	}
	if id == "bind_reset_pad" {
		if v == 1 {
			kbm::reset_pad();
		}
		return true;
	}
	if id == "bind_reset" {
		if v == 1 {
			kbm::reset_kbm();
		}
		return true;
	}
	let a = match page_ui::target(id) {
		Some(Target::Action(a)) => a,
		Some(g) => {
			page_ui::set(g, v);
			return true;
		}
		None => return false,
	};
	if crate::pad_binds::view_pad() {
		if crate::pad_binds::act(a, v) == Some(true) {
			st().refused = Some((a, Instant::now()));
		}
		if matches!(v, 1 | 2) && kbm::capturing() {
			st().cap_since = Some(Instant::now());
		}
		return true;
	}
	match v {
		1 | 2 => {
			kbm::capture_begin(Cap::Kbm(a, v as usize - 1));
			st().cap_since = Some(Instant::now());
		}
		3 => {
			let b = kbm::binds();
			let slot = if b.0[a][1].is_some() { 1 } else { 0 };
			if !kbm::clear(a, slot) {
				st().refused = Some((a, Instant::now()));
			}
		}
		_ => {}
	}
	true
}

/// The input a window event is, when it is a fresh press / notch (None for releases, repeats and other events).
fn pressed(ev: &WindowEvent) -> Option<Input> {
	Some(match ev {
		WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed && !event.repeat => match event.physical_key {
			PhysicalKey::Code(k) => Input::Key(k),
			_ => return None,
		},
		WindowEvent::MouseInput { state: ElementState::Pressed, button, .. } => Input::Mouse(match button {
			MouseButton::Left => Mouse::Left,
			MouseButton::Right => Mouse::Right,
			MouseButton::Middle => Mouse::Middle,
			MouseButton::Back => Mouse::Back,
			MouseButton::Forward => Mouse::Forward,
			MouseButton::Other(_) => return None,
		}),
		WindowEvent::MouseWheel { delta, .. } => {
			let y = match delta {
				MouseScrollDelta::LineDelta(_, y) => *y,
				MouseScrollDelta::PixelDelta(p) => p.y as f32 / WHEEL_PX,
			};
			if y == 0.0 {
				return None;
			}
			Input::Wheel(if y > 0.0 { Wheel::Up } else { Wheel::Down })
		}
		_ => return None,
	})
}

/// Window thread, first in the event route: while a capture waits, the press or notch binds (Esc cancels) and the event is the
/// capture's alone; releases go on so nothing stays held. True = taken.
pub fn event(ev: &WindowEvent) -> bool {
	if !kbm::capturing() {
		return false;
	}
	match pressed(ev) {
		Some(i) => {
			kbm::capture_poll(&[i], 0);
			true
		}
		None => matches!(ev, WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed),
	}
}

/// Startup: the options file's keys (`get(key)`): the bindings (`kbm`, old `keys`, old `pad`, `gamepad`), the mouse rows, the glyph
/// style and the key prompts switch. Installs R&C3's table first.
pub fn load(get: &dyn Fn(&str) -> Option<String>) {
	kbm::ensure_table(&crate::kbm_table::TABLE);
	kbm::init_lines(get); // [b159 CONTROLS2] bindings, layout, options; [b161 KEYS-ONCE] an old file: Modern, its keys go once
	pc_mouse::load(get);
	crate::pc_prompts::load(get);
}

/// [b17 F, RV16 B m3] The options-file keys `load` reads.
pub const LOAD_KEYS: [&str; 13] = ["camera", "latelook", "kbm", "keys", "pad", "gamepad", "kbmlayout", "kbmopts", "mousespeed", "camspeed", "mouse_ud", "mouse_lr", "glyphs"];

/// Whether two option sets differ in a key `load` reads (`get_old` / `get_new` = their key readers).
pub fn binds_changed(get_old: &dyn Fn(&str) -> Option<String>, get_new: &dyn Fn(&str) -> Option<String>) -> bool {
	LOAD_KEYS.iter().any(|k| get_old(k) != get_new(k))
}

/// [b17 F, RV16 B m3] options.rs `apply` when the FILE changed under the running game (the launcher's Controls page, a hand edit):
/// the bindings, mouse rows and glyphs are loaded again from the new options `o` itself (never through `options::get`: inside
/// `install` the new options are not in force yet), so the next in-game row change does not write the old tables over the edit.
pub fn reload_if_changed(old: &rac_engine::pcopts::PcOptions, o: &rac_engine::pcopts::PcOptions) {
	let (go, gn) = (|k: &str| old.extra_get(k).map(str::to_owned), |k: &str| o.extra_get(k).map(str::to_owned));
	if binds_changed(&go, &gn) {
		load(&gn);
	}
}

/// Window thread, every redraw: the capture's time limit; returns the options-file lines that changed (`(key, value)`, None = the
/// line goes) for the options owner to write.
pub fn tick() -> Vec<(&'static str, Option<String>)> {
	if kbm::capturing() {
		let late = st().cap_since.is_some_and(|t| t.elapsed() > Duration::from_secs(CAPTURE_SECS));
		if late {
			kbm::capture_cancel();
		}
	}
	let mut out = Vec::new();
	out.extend(kbm::take_lines().unwrap_or_default()); // the old `keys=` / `pad=` lines go
	out.extend(pc_mouse::take_changes());
	out.extend(crate::pc_prompts::take_changes());
	out
}

/// A wheel notch happened (`lines` > 0 = up): a tap for `TAP`, read by `wheel_down`.
pub fn note_wheel(lines: f32) {
	if crate::c4_zoom::wheel(lines) {
		return; // [b29 C4] the wheel zooms the follow camera (row Mouse wheel zoom)
	}
	if lines != 0.0 {
		crate::weapon_keys::notch(lines > 0.0); // [b20 K] one weapon step per notch
		st().wheel = Some((if lines > 0.0 { Wheel::Up } else { Wheel::Down }, Instant::now()));
	}
}

/// Whether the wheel direction `w` is a tap right now (`input::poll`'s `held`).
pub fn wheel_down(w: Wheel) -> bool {
	st().wheel.is_some_and(|(d, t)| d == w && t.elapsed() < TAP)
}

/// Whether a notch of this direction is bound to an action: it then presses that action only (the window does not use it for
/// anything else).
pub fn wheel_bound(lines: f32) -> bool {
	let w = if lines > 0.0 { Wheel::Up } else { Wheel::Down };
	kbm::binds().0.iter().flatten().any(|i| *i == Some(Input::Wheel(w)))
}

#[cfg(test)]
mod tests {
	use super::*;

	/// The kbm state is ONE global in this crate's tests: every test holds `KBM_TEST_LOCK` ([b17 coord]: pad_binds.rs tests raced
	/// with these in the full run) and starts from the table's defaults.
	fn fresh() -> std::sync::MutexGuard<'static, ()> {
		let g = crate::pad_binds::KBM_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
		reset();
		g
	}

	/// Back to the table's defaults (the caller holds the lock).
	fn reset() {
		kbm::ensure_table(&crate::kbm_table::TABLE);
		kbm::init_lines(&|_| None); // also back to the Modern layout
		kbm::reset_kbm();
		kbm::reset_pad();
		let _ = kbm::take_lines();
		crate::pad_binds::set_view(0);
	}

	#[test]
	fn every_action_has_a_row_and_the_options_are_there() {
		let _kbm = fresh();
		let ids: Vec<&str> = pages().iter().flat_map(|s| s.rows.iter().map(|r| r.id)).collect();
		for a in kbm::table().actions {
			assert!(ids.iter().any(|i| i.strip_prefix("bind_").and_then(|i| i.split_once('@')).is_some_and(|i| i.0 == a.id)), "{} has no row", a.id);
		}
		assert!(ids.contains(&"kopt_layout") && ids.contains(&"kopt_steerramp"));
		for id in &ids {
			assert!(value(id).is_some(), "{id} has no value");
		}
	}

	#[test]
	fn the_sections_hold_every_row_once_with_unique_ids() {
		let mut ids: Vec<&str> = sections().iter().flat_map(|s| s.rows.iter().map(|r| r.id)).collect();
		let n = ids.len();
		ids.sort();
		ids.dedup();
		assert_eq!(ids.len(), n, "a row id twice");
		assert!(ids.contains(&"mouse_speed") && ids.contains(&"bind_view") && ids.contains(&"glyph_style"));
	}

	#[test]
	fn a_captured_key_rebinds_the_action_and_is_saved_as_the_kbm_line() {
		let _kbm = fresh();
		let a = action_of("bind_jump@1").unwrap();
		assert!(act("bind_jump@1", 1));
		assert!(kbm::capturing());
		assert_eq!(text(a), PRESS_KEY[0]);
		kbm::capture_poll(&[Input::Key(winit::keyboard::KeyCode::KeyN)], 0);
		assert!(!kbm::capturing());
		assert_eq!(kbm::binds().0[a][0], Some(Input::Key(winit::keyboard::KeyCode::KeyN)));
		assert!(text(a).starts_with("N / "), "{}", text(a));
		let lines = tick();
		let k = lines.iter().find(|l| l.0 == "kbm").expect("a change is queued for the options file");
		assert!(k.1.as_deref().is_some_and(|s| s.contains("jump")));
		assert!(lines.iter().any(|l| l.0 == "keys" && l.1.is_none()), "the old line is dropped");
		assert!(tick().is_empty(), "written once");
		// Clear, then Reset puts the default back.
		assert!(act("bind_jump@1", 3));
		assert!(act("bind_reset", 1));
		assert_eq!(kbm::binds().0[a][0], Some(Input::Key(winit::keyboard::KeyCode::Space)));
	}

	/// [b22 K] A key on two actions shows on both rows; Reset clears the note.
	#[test]
	fn a_shared_key_is_shown_on_both_rows() {
		let _kbm = fresh();
		let (jump, fire) = (action_of("bind_jump@1").unwrap(), action_of("bind_fire@1").unwrap());
		assert!(!text(jump).contains("(!)"), "defaults share nothing: {}", text(jump));
		assert!(act("bind_jump@1", 2));
		kbm::capture_poll(&[Input::Key(winit::keyboard::KeyCode::KeyG)], 0);
		assert_eq!(text(jump), "Space / G", "nothing on G in Modern");
		assert_eq!(page_ui::conflict_note(jump), None);
		assert!(act("bind_jump@1", 2));
		kbm::capture_poll(&[Input::Mouse(Mouse::Left)], 0);
		assert!(text(jump).ends_with("(!)"), "{}", text(jump));
		assert!(text(fire).ends_with("(!)") && page_ui::conflict_note(fire).is_some(), "{}", text(fire));
		assert!(act("bind_reset", 1));
		assert_eq!(text(jump), "Space / -");
	}

	#[test]
	fn pause_keeps_one_binding_and_says_so() {
		let _kbm = fresh();
		let a = action_of("bind_pause@1").unwrap();
		assert!(act("bind_pause@1", 3), "clears the second slot (Enter)");
		assert!(act("bind_pause@1", 3), "refused: the last one stays");
		assert!(kbm::binds().0[a][0].is_some());
		assert_eq!(text(a), REFUSED[0]);
		reset(); // the lock is held by this test already
	}

	#[test]
	fn the_controller_view_binds_a_button_and_the_text_follows() {
		let _kbm = fresh();
		assert!(act("bind_view", 1));
		let a = action_of("bind_wrench@1").unwrap();
		assert!(act("bind_wrench@1", 1));
		let mut prev = rac_engine::input::binds::PHYS[0].1;
		crate::pad_binds::poll_capture(prev, &mut prev.clone());
		let mut p = 0u32;
		crate::pad_binds::poll_capture(0, &mut p);
		crate::pad_binds::poll_capture(rac_engine::input::binds::PHYS[3].1, &mut p);
		assert_eq!(text(a), "Y (Triangle) / -");
		assert!(tick().iter().any(|l| l.0 == "gamepad" && l.1.is_some()));
		prev = 0;
		let _ = prev;
		reset(); // the lock is held by this test already
	}

	/// [b17 F, RV16 B m3] A launcher edit of a bind / mouse / glyph key is a change; other keys are not.
	#[test]
	fn a_file_edit_of_a_load_key_is_a_bind_change() {
		let a = |k: &str| (k == "kbm").then(|| "jump=Space".to_string());
		let b = |k: &str| (k == "kbm").then(|| "jump=KeyJ".to_string());
		let c = |k: &str| match k {
			"kbm" => Some("jump=Space".to_string()),
			"fps" => Some("60".to_string()),
			_ => None,
		};
		assert!(binds_changed(&a, &b));
		assert!(!binds_changed(&a, &c), "another key only");
		let g = |k: &str| (k == "glyphs").then(|| "1".to_string());
		assert!(binds_changed(&|_: &str| None, &g));
	}

	#[test]
	fn load_reads_the_file_and_a_second_slot_wheel_notch_is_a_tap() {
		let _kbm = fresh();
		// [b16 W] The `kbm=` value is `id:slot1|slot2` (engine kbm/file.rs `from_text`), names as the file writes them.
		let n = |k| kbm::names::file_name(Input::Key(k)).unwrap_or("-");
		let line = format!("jump:{}|{}", n(winit::keyboard::KeyCode::Space), n(winit::keyboard::KeyCode::KeyN));
		load(&|k| (k == "kbm").then(|| line.clone()));
		let a = action_of("bind_jump@1").unwrap();
		assert_eq!(kbm::binds().0[a][1], Some(Input::Key(winit::keyboard::KeyCode::KeyN)));
		reset(); // the lock is held by this test already
		assert!(wheel_bound(1.0) && wheel_bound(-1.0), "[b20 K] the Weapons rows: wheel up / down = previous / next weapon");
		kbm::assign(a, 1, Input::Wheel(Wheel::Up));
		assert!(wheel_bound(1.0));
		note_wheel(1.0);
		assert!(wheel_down(Wheel::Up) && !wheel_down(Wheel::Down));
		reset(); // the lock is held by this test already
	}
}
