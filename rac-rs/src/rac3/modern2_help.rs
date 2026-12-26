//! [PC] [b23 P2] R&C3's Modern 2.0 Help and Special pages, GAME-THREAD side: the same way as modern2_audio.rs (the retail page keeps
//! running underneath, a row is picked by the retail cursor and pad pulses, nothing is written to RAM).
//! Their page handlers lie at fixed offsets after the pause root's handler (same compiled code, relocated per level): level 14 root
//! 0x469e38, Help 0x48ba98 (+0x21c60), Special 0x47d1e0 (+0x133a8) [C find-out run p2_h1, probe log]. A row pick opens the retail sub page
//! (Help Log / Moves / Cheats / ...), which stays retail-drawn. Same held-button guard as the Options list.
//! [b36 NM4] NATIVE: no pad pulses (the Drive is gone). While the page's input handler carries our hand (nm4_list.rs) the list's pad
//! bits never reach retail; a move / pick / back / tab is the game's own code run from inside that handler, one tick each.
use crate::modern2_optlist::{find_list, list_at, RANGE};
use crate::pause_root::rd;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

/// Which page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Kind {
	#[default]
	Help,
	Special,
}

pub const HELP_OFF: u32 = 0x2_1c60;
pub const SPECIAL_OFF: u32 = 0x1_33a8;

impl Kind {
	pub fn rows(self) -> u32 {
		match self {
			Kind::Help => 2,
			Kind::Special => 4,
		}
	}
	pub fn offset(self) -> u32 {
		match self {
			Kind::Help => HELP_OFF,
			Kind::Special => SPECIAL_OFF,
		}
	}
	/// The root row's text id of this page's tab [C pause_root.rs].
	pub fn tab_id(self) -> u32 {
		match self {
			Kind::Help => 0x106,
			Kind::Special => 0x522,
		}
	}
}

/// The page kind of the stack's top record `top` when the root handler is `root_h` (None: another page).
pub fn kind_of(ram: &[u8], top: u32, root_h: u32) -> Option<Kind> {
	if root_h == 0 || top == 0 {
		return None;
	}
	let h = rd(ram, top + 4)?;
	[Kind::Help, Kind::Special].into_iter().find(|k| h == crate::menu_sites::origin(ram, root_h, k.offset()) + k.offset())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Facts {
	pub kind: Kind,
	pub cur: usize,
	pub(crate) pal: Option<crate::orbit_c13::Labels<4>>,
}

/// A window request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Req {
	Row(usize, bool),
	Back,
	Tab(usize),
}

#[derive(Default)]
struct State {
	widget: u32,
	scan: Option<u64>,
	seq: u32,
	prev: u16,
	was_up: bool,
	eat: u16,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
static FACTS: Mutex<Option<Facts>> = Mutex::new(None);
static REQ: Mutex<Option<(u32, Req)>> = Mutex::new(None);
static SEQ: AtomicU32 = AtomicU32::new(0);
static RING: Mutex<Option<crate::pause_root::stack::Ring>> = Mutex::new(None);

fn lock<T>(m: &'static Mutex<T>) -> std::sync::MutexGuard<'static, T> {
	m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Game thread, per field from pause_root.rs `field`: `top` = the pause stack's top page record (0 = none). Returns whether the picture
/// drawn from this field's state is the modern Help / Special page's.
pub fn field(ram: &[u8], field: u64, top: u32, root_h: u32, modern: bool, shut: bool, buttons: &mut u16) -> bool {
	let mut g = lock(&STATE);
	let st = g.get_or_insert_with(State::default);
	let kind = if modern { kind_of(ram, top, root_h) } else { None };
	lock(&RING).get_or_insert_with(Default::default).put(field, kind.is_some());
	let Some(kind) = kind.filter(|_| rd(ram, top) == Some(1)) else {
		*st = State { widget: st.widget, scan: st.scan, ..Default::default() };
		lock(&REQ).take();
		*lock(&FACTS) = None;
		crate::nm4_list::set_up(false);
		return kind.is_some();
	};
	let rows = kind.rows();
	if st.widget == 0 || list_at(ram, st.widget, rows, 1).is_none() {
		st.widget = 0;
		if st.scan.is_none_or(|l| field < l || field >= l + 5) {
			st.scan = Some(field);
			st.widget = find_list(ram, RANGE, rows, 1).unwrap_or(0);
		}
	}
	let Some(cur) = (st.widget != 0).then(|| list_at(ram, st.widget, rows, 1)).flatten() else {
		*lock(&FACTS) = None;
		return true;
	};
	if !st.was_up {
		st.was_up = true;
		st.eat = *buttons;
	}
	st.eat &= *buttons;
	*buttons &= !st.eat;
	native_input(ram, st, root_h, kind, cur, shut, buttons);
	let pal = if kind == Kind::Special && crate::orbit_c13::enabled() {
		let Some(labels) = crate::orbit_c13::special(ram, root_h) else {
			*lock(&FACTS) = None;
			return true;
		};
		Some(labels)
	} else { None };
	*lock(&FACTS) = Some(Facts { kind, cur: cur as usize, pal });
	true
}

/// [b36 NM4] The list's input while its handler is hooked (nm4_list.rs); else retail keeps the player's input, mouse requests are dropped.
fn native_input(ram: &[u8], st: &mut State, root_h: u32, kind: Kind, cur: u32, shut: bool, buttons: &mut u16) {
	use crate::nm4_list::{self as nm, Act};
	use rac_engine::ui::UiSound;
	let nk = if kind == Kind::Help { nm::Kind::Help } else { nm::Kind::Special };
	let at = nm::input_of(nk, crate::menu_sites::origin(ram, root_h, kind.offset()));
	let native = !shut && crate::nm3_hand::hooked(at) && nm::shape_ok(&|a| rd(ram, a).unwrap_or(0), nk, at);
	nm::set_up(native);
	let req = lock(&REQ).take().filter(|(s, _)| *s != st.seq);
	if let Some((seq, _)) = req {
		st.seq = seq;
	}
	if !native {
		return;
	}
	crate::nm1_hush::hold(2);
	let edge = *buttons & !st.prev;
	st.prev = *buttons;
	crate::nm2_pause::hold_eat(*buttons);
	*buttons = 0;
	let rows = kind.rows();
	let act = match req.map(|r| r.1) {
		Some(Req::Row(i, true)) => Some(Act::Row(i as u32)),
		Some(Req::Row(i, false)) => Some(Act::Cursor(i as u32)).filter(|_| i as u32 != cur),
		Some(Req::Back) => Some(Act::Back),
		Some(Req::Tab(t)) => {
			crate::modern2_optlist::set_pending_tab(t);
			Some(Act::Back)
		}
		None if crate::modern2_sp::chain_back() => Some(Act::Back), // [b37 NM5] a sub page's tab click: on to the root
		None if edge & 0x40 != 0 => Some(Act::Row(cur)),
		None if edge & 0x910 != 0 => Some(Act::Back),
		None if edge & 1 != 0 => Some(Act::Prev),
		None if edge & 2 != 0 && kind == Kind::Help => Some(Act::Next),
		None if edge & 0x1000 != 0 && cur > 0 => Some(Act::Cursor(cur - 1)),
		None if edge & 0x4000 != 0 && cur + 1 < rows => Some(Act::Cursor(cur + 1)),
		None => None,
	};
	let Some(a) = act else { return };
	crate::nm1_hush::tick(match a {
		Act::Cursor(_) | Act::Prev | Act::Next => UiSound::Move,
		Act::Row(_) => UiSound::Select,
		Act::Back => UiSound::Back,
	});
	nm::queue(nk, a);
}

pub fn facts() -> Option<Facts> {
	*lock(&FACTS)
}

pub fn picture(pic: u64) -> bool {
	lock(&RING).as_ref().and_then(|r| r.get(pic.wrapping_sub(1))).unwrap_or(false)
}

pub fn request(r: Req) {
	let seq = SEQ.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
	crate::pause_root::post(&mut lock(&REQ), seq, r, |r| matches!(r, Req::Row(_, false)));
}

#[cfg(test)]
#[path = "modern2_help_tests.rs"]
mod tests;
