//! [PC] [b26 P2f] R&C3's Modern 2.0 Controls / Camera page (retail pause page under Options > Controls / Camera), GAME-THREAD side, the
//! twin of modern2_audio.rs: the retail page keeps running underneath. [b35 NM3] Native: own cursor and ticks; toggles / slider steps are
//! the page's own setters called from inside its input handler (nm3_av.rs); no pad pulses.
//! Facts [C] (find-out runs p2_f1 / p2_f2, dumps ./p2f\ctl0.ram, p1dump d170..d315, level 2 save):
//! - The page handler is the root handler + 0x1fda8 (Veldin 0x49f2c8 - 0x47f520, level 14 0x489be0 - 0x469e38, 18 0x4b1e00 - 0x492058: our notes).
//! - Its list is the shared list widget {+0 1, +8 cursor, +0x10 rows = 6, +0x14 depth = 2, +0x18 0x14} (modern2_optlist.rs).
//! - The retail page keeps its 12 texts in the heap as C strings 0x44 apart (level 2: 0x6a3800): label, value for Camera mode, Up/Down,
//!   Left/Right, Rotation speed (value "  "), Controller vibration, Quick Select pause. Found by shape; they are in the game's language.
//! - The Rotation speed is a u32 in the saved option block at 0x1439e4 (50 = half; a Right pulse = +2); the toggles are Cross presses.
use crate::modern2_optlist::{find_list, list_at, RANGE};
use crate::pause_root::{decode, rd};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

pub const ROWS: u32 = 6;
pub const CTL_OFF: u32 = 0x1_fda8;
pub const SLOT: u32 = 0x44;
pub const SPEED: u32 = 0x14_39e4;
pub const MAX: u32 = 100;
pub const STEP: u32 = 2;
pub const SLIDER_ROW: usize = 3;
pub const LEFT: u16 = 0x8000;
pub const RIGHT: u16 = 0x2000;
/// Where the retail texts can be (heap).
const HEAP: (u32, u32) = (0x40_0000, 0xa0_0000);

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Facts {
	pub cur: usize,
	pub labels: Vec<String>,
	pub values: Vec<String>,
	/// Rotation speed 0..=100.
	pub speed: u32,
}

fn slot(ram: &[u8], a: u32, i: u32) -> Option<&[u8]> {
	let s = (a + SLOT * i) as usize;
	ram.get(s..s + SLOT as usize)
}

/// 12 slots of 0x44 bytes from `a`: the slider's value slot (7) is two blanks, the other eleven hold text.
pub fn is_slots(ram: &[u8], a: u32) -> bool {
	if a % 4 != 0 || slot(ram, a, 11).is_none() {
		return false;
	}
	let blank = slot(ram, a, 7).is_some_and(|s| s[0] == 0x20 && s[1] == 0x20 && s[2] == 0);
	blank && (0..12).filter(|&i| i != 7).all(|i| slot(ram, a, i).is_some_and(|s| s[0] >= 0x20 && !decode(s).is_empty() && s.contains(&0)))
}

pub fn find_slots(ram: &[u8]) -> Option<u32> {
	(HEAP.0..HEAP.1.min(ram.len() as u32)).step_by(4).find(|&a| slot(ram, a, 7).is_some_and(|s| s[0] == 0x20 && s[1] == 0x20 && s[2] == 0) && is_slots(ram, a))
}

/// "CAMERA MODE:" -> "Camera mode".
pub fn nice(s: &str) -> String {
	let t = s.trim().trim_end_matches(':').trim();
	let mut c = t.chars();
	c.next().map(|f| f.to_uppercase().collect::<String>() + &c.as_str().to_lowercase()).unwrap_or_default()
}

pub fn read(ram: &[u8], a: u32, cur: usize) -> Option<Facts> {
	read_at(ram, a, cur, SPEED)
}

/// [b35 NM3] `read` with the speed word the game's own slider writes (nm3_av.rs `speed_addr`; SPEED is only camera slot 2's).
pub fn read_at(ram: &[u8], a: u32, cur: usize, speed_w: u32) -> Option<Facts> {
	let speed = rd(ram, speed_w)?;
	let t = |i: u32| nice(&decode(slot(ram, a, i).unwrap_or_default()));
	(speed <= 200).then(|| Facts { cur, labels: (0..6).map(|r| t(2 * r)).collect(), values: (0..6).map(|r| if r == 3 { String::new() } else { t(2 * r + 1) }).collect(), speed })
}

/// A window request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Req {
	/// Walk to the row; `confirm`: Cross (toggles it).
	Row(usize, bool),
	/// The slider row: press Left / Right until the speed is near the target (0..=100).
	Slide(u32),
	Back,
	Tab(usize),
}

#[derive(Default)]
struct State {
	widget: u32,
	scan: Option<u64>,
	slots: u32,
	slots_scan: Option<u64>,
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

/// One slider step decision: the pulse bit (0 = done) for speed `v` toward `target`.
pub fn slide_bit(v: u32, target: u32) -> u16 {
	if v.abs_diff(target) <= STEP / 2 || (target == 0 && v < STEP) || (target >= MAX && v + STEP > MAX) {
		0
	} else if v < target {
		RIGHT
	} else {
		LEFT
	}
}

fn rescan(slot: &mut Option<u64>, field: u64) -> bool {
	let go = slot.is_none_or(|l| field < l || field >= l + 5);
	if go {
		*slot = Some(field);
	}
	go
}

/// Game thread, per field from pause_root.rs `field`. True = this field's picture is the modern Controls page's.
pub fn field(ram: &[u8], field: u64, top: u32, root_h: u32, modern: bool, shut: bool, buttons: &mut u16) -> bool {
	FIELD.store(field, Ordering::Relaxed);
	let mut g = lock(&STATE);
	let st = g.get_or_insert_with(State::default);
	let root_h = crate::menu_sites::origin(ram, root_h, CTL_OFF);
	let on = modern && root_h != 0 && top != 0 && rd(ram, top + 4) == Some(root_h + CTL_OFF);
	lock(&RING).get_or_insert_with(Default::default).put(field, on);
	if !on || rd(ram, top) != Some(1) {
		*st = State { widget: st.widget, scan: st.scan, slots: st.slots, slots_scan: st.slots_scan, ..Default::default() };
		lock(&REQ).take();
		*lock(&FACTS) = None;
		return on;
	}
	if st.widget == 0 || list_at(ram, st.widget, ROWS, 2).is_none() {
		st.widget = 0;
		if rescan(&mut st.scan, field) {
			st.widget = find_list(ram, RANGE, ROWS, 2).unwrap_or(0);
		}
	}
	if !is_slots(ram, st.slots) {
		st.slots = 0;
		if rescan(&mut st.slots_scan, field) {
			st.slots = find_slots(ram).unwrap_or(0);
		}
	}
	let cur = (st.widget != 0).then(|| list_at(ram, st.widget, ROWS, 2)).flatten().map(|c| c as usize);
	let Some(facts) = cur.filter(|_| st.slots != 0).and_then(|c| read_at(ram, st.slots, c, crate::nm3_av::speed_addr(&|a| rd(ram, a).unwrap_or(0), root_h).unwrap_or(SPEED))) else {
		*lock(&FACTS) = None;
		return on;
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
	let at = na::input_of(Which::Ctl, root_h);
	let native = !shut && crate::nm3_hand::hooked(at) && na::decode_ctl(&|a| rd(ram, a).unwrap_or(0), at).is_some();
	na::set_up(Which::Ctl, native);
	let mut facts = facts;
	if native {
		crate::nm1_hush::hold(2); // retail's bank sounds stay silent while the native page is up
		let mut ask = None;
		match req.map(|r| r.1) {
			Some(Req::Row(i, c)) => {
				st.slide = None;
				ask = Some(Ask::Row(i, c));
			}
			Some(Req::Slide(t)) => {
				st.slide = Some((SLIDER_ROW, t, 0));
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
		let pending = na::pending(Which::Ctl);
		if let Some((row, target, tries)) = st.slide.filter(|_| ask.is_none() && !pending) {
			let bit = slide_bit(facts.speed, target);
			st.slide = (bit != 0 && tries < 60).then_some((row, target, tries + 1));
			ask = st.slide.map(|_| Ask::Step(row, bit));
		}
		crate::nm2_pause::hold_eat(*buttons & na::BITS);
		if let Some(a) = st.list.field(ROWS as usize, facts.cur, buttons, ask, pending, crate::nm1_hush::tick) {
			na::queue(Which::Ctl, a);
		}
		facts.cur = st.list.sel;
	} else {
		st.list = Default::default();
		st.slide = None;
	}
	*lock(&FACTS) = Some(facts);
	on
}

pub fn facts() -> Option<Facts> {
	lock(&FACTS).clone()
}

pub fn picture(pic: u64) -> bool {
	lock(&RING).as_ref().and_then(|r| r.get(pic.wrapping_sub(1))).unwrap_or(false)
}

pub fn request(r: Req) {
	let seq = SEQ.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
	crate::pause_root::post(&mut lock(&REQ), seq, r, |r| matches!(r, Req::Row(_, false)));
}

#[cfg(test)]
#[path = "modern2_ctl_tests.rs"]
mod tests;
