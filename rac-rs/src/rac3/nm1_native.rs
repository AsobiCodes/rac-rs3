//! [PC] [b33 NM1] The native front end's ACTIONS, done by the game's own functions from inside the game's own menu code (standing
//! rule "everything native": no pad presses, no outside RAM writes). Two hands wrap retail's front-end input handlers; while the
//! native title page is up (`set_up`) the game thread gives retail a neutral pad, so the handlers read no input, and a queued action
//! is performed here exactly as the handler's own Cross / Triangle branch does it, minus its sound (our own ticks play instead):
//! - slot page input handler 0x3b7c90 (a0 = the page) [C dis nm1_rl\ram_620.bin]: cursor = gp-0x3dfc (0x1d8ab4), slot items gp-0x3e68 +
//!   8 * i {+0 enabled byte, +4 callback} (set up by 0x3b6e78 from the mode gp-0x3e98: Load 0x3b6cc8 used / 0x3b6e50 empty, New Game
//!   0x3b6c00); Cross = `jalr item callback` (Load: card task 0x39c1a0(0x3b6a58, slot, ..); New Game: 0x39c0e8(0x3b6940, slot, 0)).
//!   Triangle = v0 = 0x3b53e0() if byte 0x1d5bdd, else 0x3b5388() if byte gp-0x6cd4, else 0x381c18(0); then 0x3e8780(v0), 0x3e73b0(page).
//!   Message 33 = "overwrite this save?"
//!   (New Game over a used slot): Circle = `jal 0x39c270` (Yes: card flag 0x1d4cec |= 0x2000, the card task then saves); Triangle =
//!   0x39c3b8(), 0x39c3d0(), and if byte 0x1d5bdd: 0x39c600([gp-0x3e08]), 0x3c1078(), 0x3b6c40() (No). The hand answers it so.
//! The hand does the action, puts every register back and returns false: retail's handler then runs as usual with no input (its
//! hidden drawing and timers stay retail's). Copies are found by their first words at each code load (movie.rs `flushed`).
use ee_oracle::cpu::Cpu;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

pub const MAIN_H: u32 = 0x3b_5088;
pub const MAIN_HEAD: [u32; 4] = [0x27bd_ffd0, 0xffb3_0018, 0xffb1_0008, 0x3c13_005b];
pub const SLOT_H: u32 = 0x3b_7c90;
pub const SLOT_HEAD: [u32; 4] = [0x27bd_fff0, 0x3c03_001d, 0x8c63_52fc, 0xffb0_0000];
pub const ROWS: u32 = 0x33_7640;
pub const MAIN_CUR: i32 = -0x3f68;
pub const SLOT_CUR: i32 = -0x3dfc;
pub const SLOT_ITEMS: i32 = -0x3e68;
pub const BOX_H: u32 = 0x3b_87e8;
pub const BOX_HEAD: [u32; 4] = [0x27bd_fff0, 0x3c03_001d, 0x8c63_52fc, 0xffbf_0000];
/// The card message word and the overwrite question's message [C].
pub const MSG_W: u32 = 0x1d_4ce8;
pub const MSG_OVERWRITE: u32 = 33;
const SPAN: u32 = 0x40;

/// An action for the next handler run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
	/// Main menu row r (retail rows: 0 Load Game, 1 New Game, 4 Options).
	Row(u32),
	/// Slot page: slot i.
	Slot(u32),
	/// Slot page: back to the main menu.
	Back,
	/// [b34 NM2] The card box's overwrite question: Yes / No (taken only while message 33 is up), and the slot it is about [P91].
	Answer(bool, u32),
}

/// Which retail handler runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum On {
	Main,
	Slot,
	Box,
}

static UP: AtomicBool = AtomicBool::new(false);
static PENDING: Mutex<Option<Act>> = Mutex::new(None);
static DONE: Mutex<Vec<(Act, bool)>> = Mutex::new(Vec::new());
/// [P91] The slot whose New Game / Load function the game ran last: an answer is for that one alone.
static CHOSEN: Mutex<Option<u32>> = Mutex::new(None);

fn lock<T>(m: &'static Mutex<T>) -> std::sync::MutexGuard<'static, T> {
	m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Game thread, each field: the native page is up (the hands act only then).
pub fn set_up(on: bool) {
	UP.store(on, Ordering::Relaxed);
	if !on {
		forget();
	}
}

/// The native title or slot page is up (any thread).
pub fn is_up() -> bool {
	UP.load(Ordering::Relaxed)
}

/// Game thread: the action for the next run of its handler (replaces an older one).
pub fn queue(a: Act) {
	lock(&DONE).retain(|d| d.0 != a);
	if matches!(a, Act::Slot(_)) {
		*lock(&CHOSEN) = None;
	}
	*lock(&PENDING) = Some(a);
	if log_on() {
		eprintln!("rac3: nm1: queued {a:?}");
	}
}

/// [P91] What nobody took goes with its page or question, and so does the chosen slot: nothing of it may meet a later one.
pub fn forget() {
	lock(&PENDING).take();
	lock(&CHOSEN).take();
}

/// [P91] An action nobody took goes; the chosen slot stays (its question is still up).
pub fn drop_pending() {
	lock(&PENDING).take();
}

/// [P91] How the action went once its handler took it (true = the game's function ran); told once.
pub fn outcome(a: Act) -> Option<bool> {
	let mut d = lock(&DONE);
	d.iter().position(|x| x.0 == a).map(|i| d.remove(i).1)
}

/// [P91] An answer meets the box only while that box is up (sub-state 2 or 3, as 0x3b8040 calls its handler) and for the slot the game
/// was told. Pure.
pub fn answers(slot: u32, chosen: Option<u32>, sub: u32) -> bool {
	chosen == Some(slot) && matches!(sub, 2 | 3)
}

/// The waiting action (tests, logs).
pub fn peek() -> Option<Act> {
	*lock(&PENDING)
}

/// An action is waiting for its handler.
pub fn pending() -> bool {
	lock(&PENDING).is_some()
}

/// The action a handler takes. Pure.
pub fn fits(a: Act, on: On) -> bool {
	matches!((a, on), (Act::Row(_), On::Main) | (Act::Slot(_) | Act::Back, On::Slot) | (Act::Answer(..), On::Box))
}

fn sx(v: u32) -> u64 {
	v as i32 as i64 as u64
}

fn gp_at(c: &Cpu, off: i32) -> u32 {
	(c.g(28) as u32).wrapping_add(off as u32)
}

/// A nested call of the game's function `f` with arguments `args` (a0..).
fn call(c: &mut Cpu, f: u32, args: &[u32]) -> u32 {
	for (i, a) in args.iter().enumerate() {
		c.s(4 + i, sx(*a));
	}
	c.call(f);
	c.g(2) as u32
}

fn take(on: On) -> Option<Act> {
	if !UP.load(Ordering::Relaxed) {
		return None;
	}
	let mut p = lock(&PENDING);
	p.filter(|a| fits(*a, on)).inspect(|_| *p = None)
}

/// Runs `body` with every general register, the pc and npc put back afterwards (the handler then runs as retail).
fn around(c: &mut Cpu, body: impl FnOnce(&mut Cpu) -> bool) {
	let (r, pc, npc) = (c.r, c.pc, c.npc);
	let called = body(c);
	(c.r, c.pc, c.npc) = (r, pc, npc);
	let _ = called;
}

/// Hand on the main menu input handler.
pub fn main_hand(c: &mut Cpu) -> bool {
	let Some(a) = take(On::Main) else { return false };
	around(c, |c| {
		let Act::Row(r) = a else { return false };
		let cb = c.mem.rd32(ROWS + 0x10 * r + 0xc);
		let on = c.mem.ram.get((ROWS + 0x10 * r + 8) as usize).is_some_and(|&b| b != 0);
		let cur = gp_at(c, MAIN_CUR);
		c.mem.wr32(cur, r); // the handler's own cursor, as its Down / Up branches keep it
		let ok = on && cb != 0;
		if ok {
			call(c, cb, &[]);
		}
		done(a, ok);
		ok
	});
	false
}

/// Hand on the slot page input handler (a0 = the page).
pub fn slot_hand(c: &mut Cpu) -> bool {
	let Some(a) = take(On::Slot) else { return false };
	let page = c.g(4) as u32;
	around(c, |c| {
		let ok = match a {
			Act::Slot(i) => {
				let item = gp_at(c, SLOT_ITEMS).wrapping_add(8 * i);
				let on = c.mem.ram.get(item as usize).is_some_and(|&b| b != 0);
				let cb = c.mem.rd32(item + 4);
				c.mem.wr32(gp_at(c, SLOT_CUR), i);
				let ok = on && cb != 0;
				if ok {
					*lock(&CHOSEN) = Some(i);
					call(c, cb, &[]);
				}
				ok
			}
			Act::Back => {
				let flag = c.mem.ram.get(0x1d_5bdd).copied().unwrap_or(0);
				let alt = c.mem.ram.get(gp_at(c, -0x6cd4) as usize).copied().unwrap_or(0);
				let v0 = if flag != 0 {
					call(c, 0x3b_53e0, &[])
				} else if alt != 0 {
					call(c, 0x3b_5388, &[])
				} else {
					call(c, 0x38_1c18, &[0])
				};
				call(c, 0x3e_8780, &[v0]);
				call(c, 0x3e_73b0, &[page]);
				true
			}
			Act::Row(_) | Act::Answer(..) => false,
		};
		done(a, ok);
		ok
	});
	false
}

/// [b34 NM2] Hand on the front-end card box handler: the overwrite question answered by its own Yes / No calls.
pub fn box_hand(c: &mut Cpu) -> bool {
	if c.mem.rd32(MSG_W) != MSG_OVERWRITE {
		return false; // another card message: the action waits for its question
	}
	let Some(a) = take(On::Box) else { return false };
	around(c, |c| {
		let Act::Answer(yes, slot) = a else { return false };
		let (chosen, sub) = (*lock(&CHOSEN), c.mem.rd32(crate::nm1_slots::BOX));
		if yes && !answers(slot, chosen, sub) {
			eprintln!("rac3: nm1: an answer for slot {slot} is not for this question (slot {chosen:?}, box {sub}): dropped");
			done(a, false);
			return false;
		}
		if yes {
			call(c, 0x39_c270, &[]);
		} else {
			call(c, 0x39_c3b8, &[]);
			call(c, 0x39_c3d0, &[]);
			if c.mem.ram.get(0x1d_5bdd).copied().unwrap_or(0) != 0 {
				let t = c.mem.rd32(gp_at(c, -0x3e08));
				call(c, 0x39_c600, &[t]);
				call(c, 0x3c_1078, &[]);
				call(c, 0x3b_6c40, &[]);
			}
		}
		done(a, true);
		true
	});
	false
}

/// Tests: the handler ran and took the waiting action.
#[cfg(test)]
pub fn took(ok: bool) {
	let Some(a) = lock(&PENDING).take() else { return };
	if let Act::Slot(i) = a {
		*lock(&CHOSEN) = ok.then_some(i);
	}
	done(a, ok);
}

fn done(a: Act, ok: bool) {
	if log_on() {
		eprintln!("rac3: nm1: native action {a:?} {}", if ok { "called the game's function" } else { "refused (item off)" });
	}
	let mut d = lock(&DONE);
	if d.len() >= 16 {
		d.remove(0);
	}
	d.push((a, ok));
}

/// movie.rs `flushed` (each code load): hook every copy of the two handlers found at their addresses.
pub fn flushed(c: &mut Cpu, sites: &crate::code_sites::Sites) {
	crate::nm1_options::flushed(c);
	crate::nm2_pause::flushed(c, sites); // [b34 NM2] the pause root's input handler (level code, per load)
	static KNOWN: Mutex<Vec<(u32, u64)>> = Mutex::new(Vec::new());
	let hands = [(MAIN_H, MAIN_HEAD, main_hand as fn(&mut Cpu) -> bool, "rc3_nm1_main"), (SLOT_H, SLOT_HEAD, slot_hand, "rc3_nm1_slot"), (BOX_H, BOX_HEAD, box_hand, "rc3_nm2_box")];
	for (at, head, f, name) in hands {
		if (0..4).any(|k| c.mem.rd32(at + 4 * k) != head[k as usize]) {
			continue;
		}
		let h = ee_oracle::rec::hash(&c.mem, at, at + SPAN);
		let mut k = lock(&KNOWN);
		if k.contains(&(at, h)) {
			continue;
		}
		k.push((at, h));
		let set: &'static [ee_oracle::rec::Hand] = Box::leak(Box::new([ee_oracle::rec::Hand { entry: at, end: at + SPAN, hash: h, est: 0, f }]));
		ee_oracle::rec::register_hand(set);
		c.add_host_stub(at, name, head, f);
		if log_on() {
			eprintln!("rac3: nm1: hand on {name} at {at:08x}");
		}
	}
}

fn log_on() -> bool {
	static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*ON.get_or_init(|| std::env::var_os("RAC3_LOG").is_some())
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn each_handler_takes_only_its_own_actions() {
		assert!(fits(Act::Row(1), On::Main) && !fits(Act::Row(1), On::Slot));
		assert!(fits(Act::Slot(2), On::Slot) && fits(Act::Back, On::Slot) && !fits(Act::Back, On::Main));
		assert!(fits(Act::Answer(true, 0), On::Box) && !fits(Act::Answer(true, 0), On::Slot) && !fits(Act::Slot(0), On::Box));
		assert_eq!((MAIN_CUR, SLOT_CUR), (-0x3f68, -0x3dfc));
	}

	/// [P91] An answer belongs to one slot and to a box that is up.
	#[test]
	fn an_answer_is_for_its_own_question() {
		assert!(answers(2, Some(2), 2) && answers(2, Some(2), 3));
		assert!(!answers(2, Some(1), 2), "another slot");
		assert!(!answers(2, None, 2), "the game never ran its function");
		assert!(!answers(2, Some(2), 0), "no box");
	}
}
