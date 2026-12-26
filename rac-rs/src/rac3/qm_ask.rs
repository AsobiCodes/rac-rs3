//! [PC] [b31 QM] "Quit to Desktop" asks first: a Yes / No box in the modern card-box look (same box as the title's Quit row). The default
//! focus is No: Cross / Enter / Space = No, Triangle / Circle / Esc / Backspace = No, Square / Y = Yes. Over the PC Options page (pause and
//! title Options) the box is drawn on top of the engine page and takes its input (`event` for keys / mouse, `pad` for the pad); the title's
//! own Quit row uses `dialog` for its box (modern2_title*.rs). Yes closes the page (pending rows are saved by `menu_host::close`), then asks
//! the window's clean quit (quit.rs). Nothing is written to game RAM.
use crate::host_screens::look;
use crate::modern2_optlist_page::word;
use rac_engine::ui::kit::page::{Dialog, DialogButton, PageHit, PageLayout, PageScreen};
use rac_engine::ui::kit::{page_draw, Scale};
use rac_engine::ui::font::FontMeasure;
use rac_engine::ui::prim::{Prim, Symbol};
use rac_engine::ui::T5;
use std::sync::Mutex;
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::keyboard::{KeyCode, PhysicalKey};

pub const CROSS: u16 = 0x40;
pub const CIRCLE: u16 = 0x20;
pub const TRIANGLE: u16 = 0x10;
pub const SQUARE: u16 = 0x80;

pub const ASK: T5 = [
	"Quit to Desktop?",
	"Quitter vers le bureau ?",
	"Zum Desktop beenden?",
	"\u{bf}Salir al escritorio?",
	"Uscire sul desktop?",
];
const YES: T5 = ["Yes", "Oui", "Ja", "S\u{ed}", "S\u{ec}"];
const NO: T5 = ["No", "Non", "Nein", "No", "No"];

/// The Yes / No box: button 0 = No (the default focus: gold, Cross / Enter), button 1 = Yes (Square / Y).
pub fn dialog(lang: usize, line: &T5) -> Dialog {
	let b = |symbol, key: &str, t: &T5| DialogButton { symbol, key: key.to_string(), text: word(t, lang) };
	Dialog { lines: vec![word(line, lang)], buttons: vec![b(Symbol::Cross, "Enter", &NO), b(Symbol::Square, "Y", &YES)] }
}

/// What a pad edge answers: Some(true) Yes, Some(false) No, None nothing.
pub fn pad_answer(edge: u16) -> Option<bool> {
	if edge & SQUARE != 0 {
		Some(true)
	} else if edge & (CROSS | CIRCLE | TRIANGLE) != 0 {
		Some(false)
	} else {
		None
	}
}

/// What a key answers (keyboard).
pub fn key_answer(code: KeyCode) -> Option<bool> {
	match code {
		KeyCode::KeyY => Some(true),
		KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Space | KeyCode::Escape | KeyCode::Backspace | KeyCode::KeyN => Some(false),
		_ => None,
	}
}

#[derive(Default)]
struct St {
	on: bool,
	primed: bool,
	prev: u16,
	shown: Option<(PageScreen, PageLayout, (u32, u32))>,
}

static ST: Mutex<St> = Mutex::new(St { on: false, primed: false, prev: 0, shown: None });

fn lock() -> std::sync::MutexGuard<'static, St> {
	ST.lock().unwrap_or_else(|e| e.into_inner())
}

/// The PC Options page's Quit row was pressed: show the box.
pub fn open() {
	let mut s = lock();
	s.on = true;
	s.primed = false;
	s.shown = None;
}

pub fn active() -> bool {
	lock().on
}

fn finish(yes: bool) {
	{
		let mut s = lock();
		s.on = false;
		s.shown = None;
	}
	if yes {
		rac_engine::ui::menu_host::close(); // pending rows are flushed to the options file
		crate::quit::to_desktop();
	}
}

/// Display frame, page up: the merged pad. True = the box is up (the page gets no pad). The first call after `open` takes the
/// buttons held as already down.
pub fn pad(buttons: u16) -> bool {
	if !rac_engine::ui::is_open() {
		let mut s = lock();
		s.on = false;
		s.shown = None;
		return false;
	}
	let ans = {
		let mut s = lock();
		if !s.on {
			return false;
		}
		let edge = if s.primed { buttons & !s.prev } else { 0 };
		s.primed = true;
		s.prev = buttons;
		pad_answer(edge)
	};
	if let Some(y) = ans {
		finish(y);
	}
	true
}

/// The box's draw list (None = not asking); remembers the layout for the mouse.
pub fn prims(win: (u32, u32)) -> Option<Vec<Prim>> {
	if !active() {
		return None;
	}
	let l = look();
	let screen = PageScreen { dialog: Some(dialog(l.lang, &ASK)), device: l.device, glyphs: l.glyphs, ..Default::default() };
	let (layout, prims) = page_draw::frame(&screen, &FontMeasure);
	lock().shown = Some((screen, layout, win));
	Some(prims)
}

/// Window events while the page is up. True = the box's (the page and the game must not see it).
pub fn event(ui_pos: Option<(f32, f32)>, event: &WindowEvent) -> bool {
	if !active() {
		return false;
	}
	match event {
		WindowEvent::KeyboardInput { event, .. } => {
			if event.state != ElementState::Pressed {
				return false; // releases always go on
			}
			if let PhysicalKey::Code(k) = event.physical_key {
				if !event.repeat {
					if let Some(y) = key_answer(k) {
						finish(y);
					}
				}
			}
			true
		}
		WindowEvent::MouseInput { state: ElementState::Pressed, button, .. } => {
			let ans = {
				let s = lock();
				match (&s.shown, ui_pos, button) {
					(Some((sc, l, w)), Some((x, y)), MouseButton::Left) => {
						let (dx, dy) = Scale::fit(w.0, w.1).to_design(x, y);
						match l.hit(sc, dx, dy) {
							PageHit::Button(1) => Some(true),
							PageHit::Button(0) => Some(false),
							_ => None,
						}
					}
					(_, _, MouseButton::Right) => Some(false),
					_ => None,
				}
			};
			if let Some(y) = ans {
				finish(y);
			}
			true
		}
		WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { .. } | WindowEvent::CursorMoved { .. } => true,
		_ => false,
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn default_focus_is_no_and_only_square_or_y_say_yes() {
		assert_eq!(pad_answer(CROSS), Some(false));
		assert_eq!(pad_answer(TRIANGLE), Some(false));
		assert_eq!(pad_answer(CIRCLE), Some(false));
		assert_eq!(pad_answer(SQUARE), Some(true));
		assert_eq!(pad_answer(0x1000), None);
		assert_eq!(key_answer(KeyCode::Enter), Some(false));
		assert_eq!(key_answer(KeyCode::Escape), Some(false));
		assert_eq!(key_answer(KeyCode::KeyY), Some(true));
		assert_eq!(key_answer(KeyCode::KeyA), None);
	}

	#[test]
	fn box_has_no_first_yes_second() {
		let d = dialog(0, &ASK);
		assert_eq!(d.buttons[0].text, "No");
		assert_eq!(d.buttons[1].text, "Yes");
		assert_eq!(dialog(2, &ASK).buttons[1].text, "Ja");
	}

	#[test]
	fn open_primes_and_pad_without_page_is_not_asking() {
		open();
		assert!(active());
		assert!(!pad(CROSS), "no page up: the box is dropped");
		assert!(!active());
	}
}
