//! The live state the Controls page and the input share: the bindings, the controller map, the change flag and the capture state
//! machine (keyboard + mouse slots and the controller, one machine).

use super::binds::Binds;
use super::file;
use super::names::capturable;
use super::types::*;
use super::padfile;
use super::sit;
use crate::input::binds::{NP, PHYS};

/// What the Controls page waits for: the next fresh input for slot `1` of action `0` (`Kbm`) or the next controller button for slot `1`
/// of action `0` (`Pad`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cap {
	Idle,
	Kbm(usize, usize),
	Pad(usize, usize),
}

/// Fields (one per `tick_keys`, 20 ms) a capture waits before it gives up: 8 s.
pub const CAP_FIELDS: u32 = 400;

struct Live {
	table: Option<&'static Table>,
	binds: Option<Binds>,
	/// [b159 CONTROLS2] The keyboard layout the bindings are stored against.
	layout: Layout,
	/// A binding changed since the worker last looked (it writes the options file).
	dirty: bool,
	cap: Cap,
	fields: u32,
	ended: bool,
	/// The texts `init` read: they are read again when a different table is set afterwards (`init` may run before the game's glue
	/// has set its table; the bindings of the pack's table must not be thrown away unread).
	init_args: Option<[Option<String>; 5]>,
	/// Whether any controller slot / any key differs from the defaults / the layout (cached; any change of the bindings clears them).
	pad_remapped: Option<bool>,
	custom: Option<bool>,
}

impl Live {
	const START: Live = Live { table: None, binds: None, layout: Layout::Modern, dirty: false, cap: Cap::Idle, fields: 0, ended: false, init_args: None, pad_remapped: None, custom: None };

	fn t(&self) -> &'static Table {
		self.table.unwrap_or_else(|| crate::pack::get().kbm)
	}

	/// `gamepad` wins over an old `pad` line, as `kbm` over `keys`. [b161 KEYS-ONCE] A file without a `kbmlayout`
	/// line is from before the layouts (or a new player's): Modern, and the old keys go, once
	/// The line written then is the mark: what the player changes or
	/// chooses afterwards stays. The controller's buttons stay. A file that could not be read shows no old line, so nothing is written over it.
	fn load(&mut self, a: [Option<&str>; 5]) {
		let [kbm, keys, pad, gamepad, layout] = a;
		let t = self.t();
		let l = layout.and_then(Layout::from_name).unwrap_or(Layout::Modern);
		let old = layout.is_none() && [kbm, keys].iter().flatten().any(|s| !s.trim().is_empty());
		let (kbm, keys) = if layout.is_some() { (kbm, keys) } else { (None, None) };
		if old {
			eprintln!("controls: the keys of an older version are replaced by the Modern layout (once; Options > Controls has Classic PC)");
		}
		let mut b = match (kbm, keys) {
			(Some(s), _) => file::from_text(t, s, l),
			(None, Some(k)) if l == Layout::Classic => file::convert_old(t, k),
			_ => Binds::of(t, l),
		};
		b.1 = match (gamepad, pad) {
			(Some(s), _) => padfile::from_text(t, s),
			(None, Some(p)) => padfile::convert_old(t, p),
			_ => b.1,
		};
		self.binds = Some(b);
		self.layout = l;
		self.dirty = old;
		self.changed();
	}

	/// The bindings or the layout changed: what was worked out from them is old.
	fn changed(&mut self) {
		(self.pad_remapped, self.custom) = (None, None);
		sit::bump();
	}

	/// The bindings for changing.
	fn b(&mut self) -> &mut Binds {
		self.changed();
		self.r();
		self.binds.as_mut().expect("set by r")
	}

	/// The bindings for reading.
	fn r(&mut self) -> &Binds {
		let (t, y) = (self.t(), self.layout);
		self.binds.get_or_insert_with(|| Binds::of(t, y))
	}

	fn assign(&mut self, a: usize, slot: usize, i: Input) {
		if a < self.t().actions.len() && slot < 2 && capturable(i) {
			self.b().assign(a, slot, i);
			self.dirty = true;
		}
	}

	fn assign_pad(&mut self, a: usize, slot: usize, p: usize) {
		let t = self.t();
		if p < NP && self.b().assign_pad(t, a, slot, p as PadIn) {
			self.dirty = true;
		}
	}
}

#[cfg(not(test))]
fn live<R>(f: impl FnOnce(&mut Live) -> R) -> R {
	static L: std::sync::Mutex<Live> = std::sync::Mutex::new(Live::START);
	f(&mut L.lock().unwrap_or_else(|e| e.into_inner()))
}
#[cfg(test)]
fn live<R>(f: impl FnOnce(&mut Live) -> R) -> R {
	thread_local! { static L: std::cell::RefCell<Live> = const { std::cell::RefCell::new(Live::START) }; }
	L.with(|l| f(&mut l.borrow_mut()))
}

/// The action table in force: the one `ensure_table` set, else the game pack's.
pub fn table() -> &'static Table {
	live(|l| l.t())
}

/// Sets the table when none was set yet (a game's glue calls this before it reads the bindings).
pub fn ensure_table(t: &'static Table) {
	live(|l| {
		if l.table.is_none() {
			// Binds read for the pack's own table (`init` ran first) stay; only a different table starts over.
			let same = std::ptr::eq(t, crate::pack::get().kbm);
			l.table = Some(t);
			if !same {
				l.binds = None;
				l.changed();
				if let Some(a) = l.init_args.clone() {
					l.load(a.each_ref().map(Option::as_deref));
				}
			}
		}
	});
}

pub fn binds() -> Binds {
	live(|l| *l.r())
}

/// [b159 CONTROLS2] The PC actions `input` is bound to in the situation the player is in (the window's own aim and zoom).
pub fn pc_actions_now(input: Input) -> Vec<u8> {
	let ctx = super::Ctx::live(None);
	let (t, b, i) = (table(), binds(), input.norm());
	t.actions.iter().enumerate().take(MAX_ACTIONS).filter(|(a, d)| super::eval::active(d, &ctx).0 && b.0[*a].contains(&Some(i))).filter_map(|(_, d)| match d.output {
		Output::Pc(id) => Some(id),
		_ => None,
	}).collect()
}

/// Whether any controller slot differs from the defaults of the table (cached per change; called for every text lookup).
pub fn pad_remapped() -> bool {
	live(|l| {
		if let Some(r) = l.pad_remapped {
			return r;
		}
		let t = l.t();
		let r = l.r().1 != Binds::defaults(t).1;
		l.pad_remapped = Some(r);
		r
	})
}

/// The old 16-function controller view (function -> `PHYS` index of its action's first button): the classic Controls page and the
/// glyphs until they read the actions (stage 2).
pub fn pad_map() -> [u8; NP] {
	live(|l| {
		let t = l.t();
		padfile::legacy_map(t, l.r())
	})
}

/// Startup: the options file's `kbm`, old `keys`, old `pad` and `gamepad` values (`kbm` wins over `keys`, `gamepad` over `pad`; the
/// old lines are converted). [b161 KEYS-ONCE] For tests and tools: the keys count as the player's own, on Classic PC when there are any.
pub fn init(kbm: Option<&str>, keys: Option<&str>, pad: Option<&str>, gamepad: Option<&str>) {
	let own = kbm.or(keys).is_some_and(|s| !s.trim().is_empty());
	init_all([kbm, keys, pad, gamepad, Some(if own { "classic" } else { "modern" })]);
}

fn init_all(a: [Option<&str>; 5]) {
	live(|l| {
		l.init_args = Some(a.map(|o| o.map(str::to_owned)));
		l.load(a);
	});
}

/// [b159 CONTROLS2] The options file's lines of the controls. `kbmopts` is the options (`opts.rs`).
pub const LINES: [&str; 6] = ["kbm", "keys", "pad", "gamepad", "kbmlayout", "kbmopts"];

/// [b159 CONTROLS2] Startup: everything from the options file (`get` = the value of a line).
pub fn init_lines(get: &dyn Fn(&str) -> Option<String>) {
	let v = LINES.map(get);
	let [k, o, p, g, l, x] = v.each_ref().map(Option::as_deref);
	super::opts::load(x);
	init_all([k, o, p, g, l]);
}

/// [b159 CONTROLS2] Once after a change: the lines to write (None = the line goes; the old `keys` and `pad` go always).
pub fn take_lines() -> Option<Vec<(&'static str, Option<String>)>> {
	let (k, g, l) = live(|l| {
		let (t, y) = (l.t(), l.layout);
		std::mem::take(&mut l.dirty).then(|| {
			let b = *l.r();
			(file::to_text(t, &b, y), padfile::to_text(t, &b), y)
		})
	})?;
	Some(vec![("kbm", k), ("gamepad", g), ("kbmlayout", Some(l.file_name().to_string())), ("kbmopts", super::opts::to_text()), ("keys", None), ("pad", None)])
}

/// The keyboard layout in force.
pub fn layout() -> Layout {
	live(|l| l.layout)
}

/// A layout was chosen: its keys replace the player's; the controller keeps its buttons.
pub fn set_layout(y: Layout) {
	live(|l| {
		let t = l.t();
		l.layout = y;
		l.b().reset_kbm(t, y);
		l.dirty = true;
	});
}

/// Some key differs from the layout.
pub fn custom() -> bool {
	live(|l| {
		if let Some(c) = l.custom {
			return c;
		}
		let (t, y) = (l.t(), l.layout);
		let c = l.r().0 != Binds::of(t, y).0;
		l.custom = Some(c);
		c
	})
}

/// Changes the bindings by hand (`opts.rs`: the wheel; `page.rs`: one section back to the layout).
pub(super) fn edit(f: impl FnOnce(&mut Binds)) {
	live(|l| {
		f(l.b());
		l.dirty = true;
	});
}

/// An option changed: the file has to be written.
pub(super) fn note_change() {
	live(|l| l.dirty = true);
	sit::bump();
}

pub fn assign(action: usize, slot: usize, input: Input) {
	live(|l| l.assign(action, slot, input));
}

/// Empties a slot (refused for a `keep_one` action's last binding); true when it changed.
pub fn clear(action: usize, slot: usize) -> bool {
	live(|l| {
		let t = l.t();
		let ok = l.b().clear(t, action, slot);
		l.dirty |= ok;
		ok
	})
}

/// Controller slot `slot` of `action` gets the button `p` (a `PHYS` index).
pub fn assign_pad(action: usize, slot: usize, p: usize) {
	live(|l| l.assign_pad(action, slot, p));
}

/// Empties a controller slot (refused for a `keep_one` action's last button); true when it changed.
pub fn clear_pad(action: usize, slot: usize) -> bool {
	live(|l| {
		let t = l.t();
		let ok = l.b().clear_pad(t, action, slot);
		l.dirty |= ok;
		ok
	})
}

pub fn reset_kbm() {
	live(|l| {
		let (t, y) = (l.t(), l.layout);
		l.b().reset_kbm(t, y);
		l.dirty = true;
	});
}

pub fn reset_pad() {
	live(|l| {
		let t = l.t();
		l.b().reset_pad(t);
		l.dirty = true;
	});
}

/// Worker: once after a change, the `kbm` value and the `gamepad` value to write (None = the defaults: the line goes).
pub fn take_changes() -> Option<(Option<String>, Option<String>)> {
	live(|l| {
		let (t, y) = (l.t(), l.layout);
		std::mem::take(&mut l.dirty).then(|| (file::to_text(t, l.r(), y), padfile::to_text(t, l.r())))
	})
}

/// Worker: like `take_changes`, but the first value is the old 24-function `keys=` text of the keys alone (the classic page's tests)
/// and the second the `gamepad` value.
pub fn take_changes_legacy() -> Option<(Option<String>, Option<String>)> {
	live(|l| {
		let t = l.t();
		std::mem::take(&mut l.dirty).then(|| (file::legacy_view(t, l.r()).to_text(), padfile::to_text(t, l.r())))
	})
}

pub fn capture_begin(c: Cap) {
	live(|l| {
		l.cap = c;
		l.fields = 0;
		l.ended = false;
	});
}

pub fn capture_cancel() {
	live(|l| {
		if l.cap != Cap::Idle {
			l.cap = Cap::Idle;
			l.ended = true;
		}
	});
}

/// What the capture waits for now (`Cap::Idle` = none): the modern Controls table marks that cell.
pub fn capture_state() -> Cap {
	live(|l| l.cap)
}

/// A capture is waiting, so the game gets a neutral pad this field.
pub fn capturing() -> bool {
	live(|l| l.cap != Cap::Idle)
}

/// True once when the capture ended (bound, cancelled or timed out).
pub fn capture_ended() -> bool {
	live(|l| std::mem::take(&mut l.ended))
}

/// Every field while `capturing`: `fresh` are the inputs that went down this field (taps at their first poll, so the press that
/// started the capture never binds itself), `phys` the controller buttons that went down. Binds the first capturable one; Esc or the
/// time limit ends it without a binding.
pub fn capture_poll(fresh: &[Input], phys: u32) {
	live(|l| {
		if l.cap == Cap::Idle {
			return;
		}
		l.fields += 1;
		let esc = fresh.contains(&Input::Key(winit::keyboard::KeyCode::Escape));
		let done = if esc || l.fields > CAP_FIELDS {
			true
		} else {
			match l.cap {
				Cap::Kbm(a, s) => fresh.iter().copied().find(|&i| capturable(i)).map(|i| l.assign(a, s, i)).is_some(),
				// The first poll after the begin is skipped: the press that opened the capture (a pad's Cross on the Controls page) can still
				// look fresh to the poll that follows the begin (the begin and the poll run on different threads).
				Cap::Pad(a, s) => l.fields > 1 && (0..NP).find(|&p| phys & PHYS[p].1 != 0).map(|p| l.assign_pad(a, s, p)).is_some(),
				Cap::Idle => false,
			}
		};
		if done {
			l.cap = Cap::Idle;
			l.ended = true;
		}
	});
}
