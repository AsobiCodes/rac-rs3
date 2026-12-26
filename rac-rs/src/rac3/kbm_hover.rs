//! [PC] [b22 K2] Mouse hover / click on the rows of the game's OWN pause pages (R&C2 `pc_menu_hover.rs`, the Classic-style mouse):
//! the row under the free pointer becomes the selected row by D-pad pulses on the pad exactly like a hand (nothing is written to
//! the game), closed loop on the game's own row cursor. A click (the window's left button) is held back while the selection still
//! moves and is pressed once the hovered row is selected, so a click always confirms the row under the pointer; a click off every row
//! does nothing (it was a stray Cross before). The right button is Back (the Menu layer), the wheel steps (the Menu layer).
//!
//! Screens with a row reader [C]:
//! - The pause root (Missions .. Special, 8 or 9 rows): cursor = `pause_root::Finder::facts` (b20 U: widget {+8 cursor, +0xc rows}).
//!   Row places on the picture (native shot k22b_opt, fractions of the window = of the retail picture): centre y = 0.5 + (k - (n-1)/2)
//!   x 0.0603 (8 rows: 0.286 .. 0.708), x 0.25..0.75. Not used while the Modern 2.0 root drives the cursor itself (host/screens.rs).
//! - The retail Options page (Save, Load, Controls / Camera, Audio / Visual, Quit Game): a list widget {+0 1, +8 cursor, +0xc parent
//!   row 5, +0x10 rows 5, +0x14 depth 1, +0x18 0x14} (Veldin 0x2367e8, our notes "Cursors"), found by that shape in 0x100000..
//!   and cached; rows: centre y = 0.572 + 0.0632 k, x 0.09..0.91 (shot k22b_opt, 1280x720 window).
//! Every other page keeps the Menu layer's old behaviour (left = Cross anywhere, wheel steps): no cursor word is known for it.
//!
//! Test feed (hidden runs have no window): `RAC3_HOVER_FEED="FROM-TO:FX,FY;F:click"`: the pointer at fractions (FX, FY) in the fields
//! FROM..TO, a left click edge at field F. `RAC3_HOVER_TRACE=1` logs the walk.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

const UP: u16 = 0x1000;
const DOWN: u16 = 0x4000;
const DPAD: u16 = 0xf000;
const CROSS: u16 = 0x40;
/// Pulses tried for one hovered row before giving up (the cursor did not follow).
const BUDGET: u8 = 10;
/// Fields per steering pulse: 2 pressed, the rest released (every press a new edge).
const PERIOD: u8 = 4;

/// Where the rows of a page are (fractions of the picture) and the game's cursor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Page {
	pub cur: u8,
	pub n: u8,
	pub y0: f32,
	pub pitch: f32,
	pub x: (f32, f32),
}

impl Page {
	/// The pause root with `n` rows.
	pub fn root(cur: u8, n: u8) -> Page {
		Page { cur, n, y0: 0.5 - (n as f32 - 1.0) / 2.0 * 0.0603, pitch: 0.0603, x: (0.25, 0.75) }
	}

	/// The retail Options page.
	pub fn options(cur: u8, n: u8) -> Page {
		Page { cur, n, y0: 0.572, pitch: 0.0632, x: (0.09, 0.91) }
	}

	/// The row under (fx, fy), if any.
	pub fn row_at(&self, fx: f32, fy: f32) -> Option<u8> {
		if !(self.x.0..=self.x.1).contains(&fx) {
			return None;
		}
		let k = ((fy - self.y0) / self.pitch).round();
		((0.0..self.n as f32).contains(&k) && (fy - self.y0 - k * self.pitch).abs() <= self.pitch * 0.5).then_some(k as u8)
	}
}

/// The closed-loop walk (pure: the game thread feeds it the page and the pointer).
#[derive(Default)]
pub struct Walker {
	target: Option<u8>,
	spent: u8,
	pulse: u8,
	/// A click held back while the selection moves, then pressed for 2 fields.
	click: u8,
	last: Option<(f32, f32)>,
}

impl Walker {
	/// One field. `page` = the page with a reader (None: nothing is done), `moved` = the pointer if it moved this field, `press` =
	/// the left button went down this field, `b` = the pad's buttons (without a mouse Cross); returns them with the pulses.
	pub fn field(&mut self, page: Option<Page>, moved: Option<(f32, f32)>, press: bool, b: u16) -> u16 {
		if let Some(p) = moved.filter(|(x, y)| (0.0..=1.0).contains(x) && (0.0..=1.0).contains(y)) {
			self.last = Some(p);
			if let Some(r) = page.and_then(|g| g.row_at(p.0, p.1)) {
				if self.target != Some(r) {
					(self.target, self.spent) = (Some(r), 0);
				}
			}
		}
		let Some(g) = page else {
			(self.target, self.pulse, self.click) = (None, 0, 0);
			return b;
		};
		let on_row = self.last.and_then(|(x, y)| g.row_at(x, y));
		let cur = g.cur;
		let mut b = b;
		if b & DPAD != 0 {
			// the keys win: a D-pad press drops the walk and the held click (a click only confirms the row under the pointer)
			(self.target, self.click) = (None, 0);
		} else if press && self.target.is_none() {
			if let Some(r) = on_row.filter(|&r| r != cur) {
				(self.target, self.spent) = (Some(r), 0);
			}
		}
		if self.pulse == 0 && self.target.is_some_and(|t| t == cur || self.spent >= BUDGET) {
			if self.target != Some(cur) {
				self.click = 0;
			}
			self.target = None;
		}
		if let Some(t) = self.target {
			if press {
				self.click = if on_row == Some(t) { 2 } else { 0 };
			}
			self.pulse += 1;
			if self.pulse == 1 {
				self.spent += 1;
				if trace() {
					eprintln!("rac3: hover: row {cur} -> {t} pulse {}", self.spent);
				}
			}
			// the cursor may arrive on the pulse's first field: then the second presses nothing (an Up there would undo the step)
			if self.pulse <= 2 && t != cur {
				b |= if t > cur { DOWN } else { UP };
			}
			if self.pulse >= PERIOD {
				self.pulse = 0;
			}
			return b;
		}
		if press && on_row == Some(cur) {
			self.click = 2;
		}
		if self.click > 0 {
			self.click -= 1;
			b |= CROSS;
		}
		b
	}
}

fn trace() -> bool {
	static T: OnceLock<bool> = OnceLock::new();
	*T.get_or_init(|| std::env::var_os("RAC3_HOVER_TRACE").is_some())
}

/// The window's pointer (fractions of the window, None = none yet) and a change counter; the left button.
static POINTER: Mutex<(Option<(f32, f32)>, u32)> = Mutex::new((None, 0));
static LEFT: AtomicBool = AtomicBool::new(false);

/// Window thread (host.rs `window_event`, with the window size): the pointer and the left button.
pub fn note_event(e: &winit::event::WindowEvent, win: (u32, u32)) {
	use winit::event::{ElementState, MouseButton, WindowEvent};
	match e {
		WindowEvent::CursorMoved { position, .. } if win.0 > 1 && win.1 > 1 => {
			if let Ok(mut p) = POINTER.lock() {
				*p = (Some((position.x as f32 / win.0 as f32, position.y as f32 / win.1 as f32)), p.1.wrapping_add(1));
			}
		}
		WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => LEFT.store(*state == ElementState::Pressed, Ordering::Relaxed),
		_ => {}
	}
}

/// Test feed entries: (from, to, fx, fy) pointers and click fields.
#[derive(Default)]
struct Feed {
	points: Vec<(u64, u64, f32, f32)>,
	clicks: Vec<u64>,
}

fn parse_feed(v: &str) -> Feed {
	let mut f = Feed::default();
	for e in v.split(';').map(str::trim).filter(|e| !e.is_empty()) {
		let ok = (|| {
			let (a, b) = e.split_once(':')?;
			if b == "click" {
				f.clicks.push(a.parse().ok()?);
				return Some(());
			}
			let (from, to) = a.split_once('-')?;
			let (x, y) = b.split_once(',')?;
			f.points.push((from.parse().ok()?, to.parse().ok()?, x.parse().ok()?, y.parse().ok()?));
			Some(())
		})();
		if ok.is_none() {
			eprintln!("rac3: RAC3_HOVER_FEED entry '{e}' dropped");
		}
	}
	f
}

#[derive(Default)]
struct State {
	walker: Walker,
	root: crate::pause_root::Finder,
	opts: u32,
	opts_scan: Option<u64>,
	seen: u32,
	down: bool,
	feed: Option<Feed>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn rd(ram: &[u8], a: u32) -> Option<u32> {
	crate::pause_root::rd(ram, a)
}

/// The Options list widget's shape (see the module doc).
fn opts_shape(ram: &[u8], a: u32) -> bool {
	rd(ram, a) == Some(1) && rd(ram, a + 0xc) == Some(5) && rd(ram, a + 0x10) == Some(5) && rd(ram, a + 0x14) == Some(1) && rd(ram, a + 0x18) == Some(0x14)
}

fn find_opts(ram: &[u8]) -> Option<u32> {
	(0x10_0000u32..0x200_0000 - 0x20).step_by(4).find(|&a| opts_shape(ram, a))
}

impl State {
	fn page(&mut self, ram: &[u8], field: u64) -> Option<Page> {
		if rac_engine::ui::is_open() {
			return None;
		}
		if crate::modern_open::options_up() {
			if self.opts == 0 || !opts_shape(ram, self.opts) {
				self.opts = 0;
				if self.opts_scan.is_none_or(|l| field < l || field >= l + 30) {
					self.opts_scan = Some(field);
					self.opts = find_opts(ram).unwrap_or(0);
				}
			}
			let cur = rd(ram, self.opts + 8).filter(|&c| self.opts != 0 && c < 5)?;
			return Some(Page::options(cur as u8, 5));
		}
		// the Modern 2.0 root drives the game's cursor itself (host/screens.rs)
		if crate::pause_root::facts().is_some() || !self.root.up(ram, field, crate::modern_open::code_gen()) {
			return None;
		}
		let f = self.root.facts(ram, field)?;
		(f.cur < f.rows.len()).then(|| Page::root(f.cur as u8, f.rows.len() as u8))
	}
}

/// Game thread, once per field (weapon_keys.rs `step`, before `set_pad`): the pulses of the hover and the click.
pub fn step(ram: &[u8], field: u64, pb: &mut u16) {
	// [b22 coord] OFF by default until proven in a run (K2 was stopped mid-work): RAC3_HOVER=1 turns it on.
	static ON: OnceLock<bool> = OnceLock::new();
	if !*ON.get_or_init(|| std::env::var_os("RAC3_HOVER").is_some_and(|v| v == "1") || std::env::var_os("RAC3_HOVER_FEED").is_some()) {
		return;
	}
	let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
	let st = g.get_or_insert_with(State::default);
	let feed = st.feed.get_or_insert_with(|| parse_feed(&std::env::var("RAC3_HOVER_FEED").unwrap_or_default()));
	let scripted = feed.points.iter().find(|e| (e.0..=e.1).contains(&field)).map(|e| (e.2, e.3));
	let click_s = feed.clicks.contains(&field);
	let (live, n) = POINTER.lock().map(|p| (p.0, p.1)).unwrap_or((None, 0));
	let moved = scripted.or_else(|| (n != st.seen).then_some(live).flatten());
	st.seen = n;
	let left = LEFT.load(Ordering::Relaxed);
	let press = (left && !st.down) || click_s;
	st.down = left;
	let page = st.page(ram, field);
	if page.is_some() && left {
		*pb &= !CROSS; // the Menu layer's left-click Cross: this module presses it once the hovered row is selected
	}
	*pb = st.walker.field(page, moved, press, *pb);
}

#[cfg(test)]
#[path = "kbm_hover_tests.rs"]
mod tests;
