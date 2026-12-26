//! [PC] [b23 P1] R&C3's Modern 2.0 Audio / Visual page (the retail pause page under Options > Audio / Visual), GAME-THREAD side, the
//! twin of modern2_optlist.rs: the retail page keeps running underneath. [b35 NM3] Native: own cursor and ticks; a toggle / slider
//! step is the row's own setter called from inside the page's input handler (nm3_av.rs); no pad pulses.
//!
//! Facts [C] (find-out runs p1_o2 / p1_a3, dumps ./p1dump, Veldin, one setting changed per dump):
//! - The page is a record pool of 4 (Veldin 0x1e0980, 0x20 apart) with handler Veldin 0x48fbf0 = the root handler + 0x106d0 (the
//!   Options handler is root + 0x12110 on every level the notes list, so the code image is the same, relocated).
//! - Its list is the shared list widget (Veldin 0x2367e8: {+0 1, +8 cursor, +0x10 rows = 7, +0x14 depth = 2, +0x18 0x14}); the
//!   Options page uses it with 5 rows / depth 1, Controls with 6 / 2.
//! - Settings (the saved option block, below level data): 0x143958 sound (1 Stereo, 0 Mono), 0x143956 byte Subtitles, 0x14395c music,
//!   0x143960 effects (0..=0x400, a Left / Right press = 30), 0x1439fd byte 16:9, 0x143955 byte Helpdesk text, 0x143954 byte Helpdesk
//!   voice. Rows in order: Sound, Subtitles, Music volume, Effects volume, 16:9, Helpdesk text, Helpdesk voice.
//! Same guard as the Options list: the buttons held when the page comes up are eaten until released.
use crate::modern2_optlist::{find_list, list_at, RANGE};
use crate::pause_root::rd;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

pub const ROWS: u32 = 7;
pub const AV_BACK: u32 = 0x106d0;
pub const SETTINGS: u32 = 0x14_3950;
pub const MAX: u32 = 0x400;
pub const STEP: u32 = 30;
pub const LEFT: u16 = 0x8000;
pub const RIGHT: u16 = 0x2000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Facts {
	pub cur: usize,
	pub stereo: bool,
	pub subtitles: bool,
	pub music: u32,
	pub effects: u32,
	pub wide: bool,
	pub help_text: bool,
	pub help_voice: bool,
}

/// The settings now (None: not plausible, e.g. no RAM).
pub fn read(ram: &[u8], cur: usize) -> Option<Facts> {
	let b = |o: u32| ram.get((SETTINGS + o) as usize).copied();
	let (music, effects) = (rd(ram, SETTINGS + 0xc)?, rd(ram, SETTINGS + 0x10)?);
	(music <= MAX && effects <= MAX).then_some(Facts {
		cur,
		stereo: rd(ram, SETTINGS + 8)? == 1,
		subtitles: b(6)? != 0,
		music,
		effects,
		wide: *ram.get(0x14_39fd)? != 0,
		help_text: b(5)? != 0,
		help_voice: b(4)? != 0,
	})
}

/// A window request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Req {
	/// Walk to the row, `confirm`: Cross (a toggle).
	Row(usize, bool),
	/// A slider row: walk there and press Left / Right until its value is near `target` (0..=0x400).
	Slide(usize, u32),
	Back,
	Tab(usize),
}

#[derive(Default)]
struct State {
	widget: u32,
	scan: Option<u64>,
	seq: u32,
	was_up: bool,
	eat: u16,
	/// [b35 NM3] the native page's own cursor (nm3_av.rs) and a slider drag (row, target, steps), one game step per field.
	list: crate::nm3_av::List,
	slide: Option<(usize, u32, u32)>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
static FACTS: Mutex<Option<Facts>> = Mutex::new(None);
static REQ: Mutex<Option<(u32, Req)>> = Mutex::new(None);
static SEQ: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static RING: Mutex<Option<crate::pause_root::stack::Ring>> = Mutex::new(None);
static FIELD: AtomicU64 = AtomicU64::new(0);

fn lock<T>(m: &'static Mutex<T>) -> std::sync::MutexGuard<'static, T> {
	m.lock().unwrap_or_else(|e| e.into_inner())
}

/// One slider step decision: the pulse bit (0 = done) for value `v` toward `target`.
pub fn slide_bit(v: u32, target: u32) -> u16 {
	if v.abs_diff(target) < STEP / 2 + 1 || (target == 0 && v < STEP) || (target >= MAX && v + STEP > MAX) {
		0
	} else if v < target {
		RIGHT
	} else {
		LEFT
	}
}

/// Game thread, per field from pause_root.rs `field`: `top` = the pause stack's top page record (0 = none). Returns whether the
/// picture drawn from this field's state is the modern Audio / Visual page's.
pub fn field(ram: &[u8], field: u64, top: u32, root_h: u32, modern: bool, shut: bool, buttons: &mut u16) -> bool {
	FIELD.store(field, Ordering::Relaxed);
	let mut g = lock(&STATE);
	let st = g.get_or_insert_with(State::default);
	let av_h = if root_h == 0 { 0 } else { root_h + AV_BACK };
	let top_av = modern && av_h != 0 && top != 0 && rd(ram, top + 4) == Some(av_h);
	lock(&RING).get_or_insert_with(Default::default).put(field, top_av);
	let up = top_av && rd(ram, top) == Some(1);
	if !up {
		*st = State { widget: st.widget, scan: st.scan, ..Default::default() };
		lock(&REQ).take();
		*lock(&FACTS) = None;
		return top_av;
	}
	if st.widget == 0 || list_at(ram, st.widget, ROWS, 2).is_none() {
		st.widget = 0;
		if st.scan.is_none_or(|l| field < l || field >= l + 5) {
			st.scan = Some(field);
			st.widget = find_list(ram, RANGE, ROWS, 2).unwrap_or(0);
		}
	}
	let cur = (st.widget != 0).then(|| list_at(ram, st.widget, ROWS, 2)).flatten().map(|c| c as usize);
	let Some(facts) = cur.and_then(|c| read(ram, c)) else {
		*lock(&FACTS) = None;
		return top_av;
	};
	if !st.was_up {
		st.was_up = true;
		st.eat = *buttons;
	}
	st.eat &= *buttons;
	*buttons &= !st.eat;
	let req = lock(&REQ).take().filter(|(s, _)| *s != st.seq);
	if let Some((seq, _)) = req {
		st.seq = seq;
	}
	// [b35 NM3] NATIVE while the page's input handler carries our hand (its shape decoded in this RAM): own cursor, own ticks, the
	// page's bits never reach retail; a toggle / slider step / back / close is the row's own setter or the page's own code, called
	// from inside its input handler (nm3_av.rs). Else retail keeps its input (no dead page). No pad pulses.
	use crate::nm3_av::{self as na, Ask, Which};
	let at = na::input_of(Which::Av, root_h);
	let native = !shut && crate::nm3_hand::hooked(at) && na::decode_av(&|a| rd(ram, a).unwrap_or(0), at).is_some();
	na::set_up(Which::Av, native);
	let mut facts = facts;
	if native {
		crate::nm1_hush::hold(2); // retail's bank sounds stay silent while the native page is up
		let mut ask = None;
		match req.map(|r| r.1) {
			Some(Req::Row(i, c)) => {
				st.slide = None;
				ask = Some(Ask::Row(i, c));
			}
			Some(Req::Slide(i, t)) => {
				st.slide = Some((i, t, 0));
				crate::nm1_hush::tick(rac_engine::ui::UiSound::Move); // one tick per drag / click, not per step
			}
			Some(Req::Back) => {
				st.slide = None;
				ask = Some(Ask::Back);
			}
			Some(Req::Tab(t)) => {
				crate::modern2_optlist::set_pending_tab(t);
				st.slide = None;
				ask = Some(Ask::Back);
			}
			None => {}
		}
		let pending = na::pending(Which::Av);
		if let Some((row, target, tries)) = st.slide.filter(|_| ask.is_none() && !pending) {
			let bit = slide_bit(if row == 2 { facts.music } else { facts.effects }, target);
			st.slide = (bit != 0 && tries < 40).then_some((row, target, tries + 1));
			ask = st.slide.map(|_| Ask::Step(row, bit));
		}
		crate::nm2_pause::hold_eat(*buttons & na::BITS);
		if let Some(a) = st.list.field(ROWS as usize, facts.cur, buttons, ask, pending, crate::nm1_hush::tick) {
			na::queue(Which::Av, a);
		}
		facts.cur = st.list.sel;
	} else {
		st.list = Default::default();
		st.slide = None;
	}
	*lock(&FACTS) = Some(facts);
	top_av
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
#[path = "modern2_audio_tests.rs"]
mod tests;
