//! [PC] [b35 NM3] The NATIVE pause Save / Load pages (Options > Save / Load; standing rule "everything native"). modern2_save.rs
//! keeps its own slot cursor and plays its own ticks; the page's pad bits never reach retail; a pick, the overwrite Yes, a back or a
//! close is the game's own code, run by a hand from inside the page's own input handler exactly as its branches do it.
//!
//! - Page record {+0 active, +4 page handler = root + 0x2888, +8, +0xc INPUT handler h = page handler + 0x4e8 (Veldin 0x482290)}.
//! - h: state word [gp+imm(h+0x1c)] (Veldin 0x1d8390 = modern2_save's "box word"), a switch (table lui/addiu h+0x3c/h+0x44):
//!   0 = the slot list F = jal(h+0x58) -> S = jal(F+0x1c) (Veldin 0x481ee0); 1 = card message wait; 2 / 3 = the card box B =
//!   jal(h+0x78) (Veldin 0x482a38); 4 / 5 -> 0; 6 = leave.
//! - S: cursor [gp+imm(S+0x28)] (0x1d8404), items gp+imm(S+0x30) + 8 * i {+0 enabled byte}, callbacks hi/lo(S+0x104, S+0x108) +
//!   8 * i (Load 0x480f18, Save 0x480f78; a0 = 8 * i). Triangle: v0 = flagA ? X0() : flagB ? X1() : X2(0); P(v0); Q(page) with flagA
//!   = byte hi/lo(S+0x154, S+0x158), flagB = byte [gp+imm(S+0x160)], X1 = jal(S+0x16c), X2 = jal(S+0x17c), X0 = jal(S+0x1b4), P =
//!   jal(S+0x1bc), Q = jal(S+0x1c4). Start / Select: flagA ? (X0, P, Q) : flagB ? nothing : (v0 = jal(S+0x1dc)(); jal(S+0x1e4)(v0);
//!   jal(S+0x1ec)(page)).
//! - B: a switch on the card message word hi/lo(B+0x2c, B+0x30) (0x1d4ce8; table hi/lo(B+0x40, B+0x48), index msg - 1); message 33
//!   = "overwrite?" (Save on a used slot): Circle = jal(case+0x18) (0x432f38: card flag |= 0x2000, the save goes on).
//! - Flow [C f_sv]: Save on an empty slot -> state 2, message 25 ("Saving") -> state 0 ~20 fields later with no input; used slot ->
//!   state 2, message 33 waits for Circle -> message 25 -> state 0. The card changes (752 bytes for both saves).
//! - [b72 X2] Message 33's case (level 20 0x4a2c8c) [C dump q268]: Circle = jal case+0x18; Triangle (`beqz` case+0x28) = jal
//!   case+0x30, jal case+0x38, then if byte hi/lo(case+0x40, case+0x44) != 0: jal case+0x50 (a0 = [gp+imm(case+0x54)]), jal
//!   case+0x58, jal case+0x60. A page that comes up with that question already open (a quick load at the box: the player's q268)
//!   adopts it as ours and answers it with these (`Act::Yes` / `Act::No`).
use crate::nm3_hand::{self as nh, hi_lo, jal_of, shape_at, JAL};
use ee_oracle::cpu::Cpu;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// Input handler = page handler + this; = root handler + PAGE_H + this.
pub const INPUT_OFF: u32 = 0x4e8;
pub const MSG_OVERWRITE: u32 = 33;
const H_SHAPE: [(u32, u32); 7] = [(0, 0x27bd_0000), (0xc, JAL), (0x1c, 0x8f82_0000), (0x3c, 0x3c02_0000), (0x44, 0x2442_0000), (0x58, JAL), (0x78, JAL)];
const S_SHAPE: [(u32, u32); 17] = [
	(0x28, 0x8f84_0000),
	(0x30, 0x2788_0000),
	(0x104, 0x3c02_0000),
	(0x108, 0x2442_0000),
	(0x11c, 0x0040_0000),
	(0x154, 0x3c03_0000),
	(0x158, 0x9063_0000),
	(0x160, 0x9382_0000),
	(0x16c, JAL),
	(0x17c, JAL),
	(0x1b4, JAL),
	(0x1bc, JAL),
	(0x1c4, JAL),
	(0x1dc, JAL),
	(0x1e4, JAL),
	(0x1ec, JAL),
	(0x1f0, 0x0200_0000),
];
/// [b72 X2] Message 33's Triangle branch (case-relative).
const NO_SHAPE: [(u32, u32); 11] = [
	(0x18, JAL),
	(0x28, 0x1040_0000),
	(0x30, JAL),
	(0x38, JAL),
	(0x40, 0x3c02_0000),
	(0x44, 0x9042_0000),
	(0x48, 0x1040_0000),
	(0x50, JAL),
	(0x54, 0x8f84_0000),
	(0x58, JAL),
	(0x60, JAL),
];
const B_SHAPE: [(u32, u32); 4] = [(0x2c, 0x3c02_0000), (0x30, 0x8c42_0000), (0x40, 0x3c02_0000), (0x48, 0x2442_0000)];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
	/// Slot i: its own callback (Save / Load starts).
	Slot(u32),
	/// The overwrite question (message 33): the box's own Yes.
	Yes,
	/// [b72 X2] The overwrite question: the box's own No (only for a question that was open before the page came up).
	No,
	/// Triangle: back to Options.
	Back,
	/// Start: close the pause.
	Close,
}

static UP: AtomicBool = AtomicBool::new(false);
static PENDING: Mutex<Option<Act>> = Mutex::new(None);

fn lock<T>(m: &'static Mutex<T>) -> std::sync::MutexGuard<'static, T> {
	m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn set_up(on: bool) {
	UP.store(on, Ordering::Relaxed);
	if !on {
		lock(&PENDING).take();
	}
}

pub fn queue(a: Act) {
	*lock(&PENDING) = Some(a);
	if nh::log_on() {
		eprintln!("rac3: nm3: queued save/load {a:?}");
	}
}

pub fn pending() -> bool {
	lock(&PENDING).is_some()
}

/// The slot-list function S and the box B of the input handler `h`, when `h` has the shape. Pure over a reader.
pub fn decode(rd: &impl Fn(u32) -> u32, h: u32) -> Option<(u32, u32)> {
	if !shape_at(rd, h, &H_SHAPE) {
		return None;
	}
	let f = jal_of(rd, h + 0x58);
	if !top_ok_at(rd, f + 0x1c) {
		return None;
	}
	let s = jal_of(rd, f + 0x1c);
	let b = jal_of(rd, h + 0x78);
	(shape_at(rd, s, &S_SHAPE) && shape_at(rd, b, &B_SHAPE)).then_some((s, b))
}

fn top_ok_at(rd: &impl Fn(u32) -> u32, a: u32) -> bool {
	nh::top_ok(rd(a), JAL)
}

/// The input handler of the root `root_h` (where the hand goes).
pub fn input_of(root_h: u32) -> u32 {
	if root_h == 0 {
		0
	} else {
		root_h + crate::modern2_save::PAGE_H + INPUT_OFF
	}
}

/// Hand on the Save / Load input handler (a0 = the page record).
pub fn hand(c: &mut Cpu) -> bool {
	if !UP.load(Ordering::Relaxed) {
		return false;
	}
	let page = c.g(4) as u32;
	let h = c.mem.rd32(page.wrapping_add(0xc));
	if c.mem.rd32(page.wrapping_add(4)).wrapping_add(INPUT_OFF) != h {
		return false;
	}
	let Some((s, b)) = decode(&nh::reader(c), h) else { return false };
	let state = c.mem.rd32(nh::gp_imm(c, h + 0x1c));
	let msg = {
		let rd = nh::reader(c);
		let a = hi_lo(&rd, b + 0x2c, b + 0x30);
		rd(a)
	};
	let take = {
		let mut p = lock(&PENDING);
		let ok = match *p {
			Some(Act::Yes | Act::No) => (state == 2 || state == 3) && msg == MSG_OVERWRITE,
			Some(_) => state == 0,
			None => false,
		};
		if ok { p.take() } else { None }
	};
	let Some(a) = take else { return false };
	let (r, pc, npc) = (c.r, c.pc, c.npc);
	let ok = act(c, a, page, s, b, msg);
	(c.r, c.pc, c.npc) = (r, pc, npc);
	if nh::log_on() {
		eprintln!("rac3: nm3: native save/load {a:?} {} (handler {h:08x}, state {state}, message {msg})", if ok { "called the game's function" } else { "refused" });
	}
	false
}

/// The game's own clock read (sceCdReadClock into the save's clock, then Japan time to local time) before a pick on the Save page.
/// The page's Save callback (Veldin 0x49a9a0) copies bolts, play time and that clock into the slot list first and reads the clock only
/// after it (0x44c848), so the row showed the date of the save BEFORE ("95.00.00" of an old one); the card itself was right [C].
fn fresh_clock(c: &mut Cpu) {
	const CLOCK: u32 = 0x1d_4be0;
	const READ: (u32, u32) = (0x12_be28, 0x27bd_ffc0);
	const LOCAL: (u32, u32) = (0x13_ad58, 0x27bd_ffd0);
	if crate::modern2_save::facts().is_some_and(|f| f.kind.saves()) && [READ, LOCAL].iter().all(|f| c.mem.rd32(f.0) == f.1) {
		nh::call(c, READ.0, &[CLOCK]);
		nh::call(c, LOCAL.0, &[CLOCK]);
	}
}

fn act(c: &mut Cpu, a: Act, page: u32, s: u32, b: u32, msg: u32) -> bool {
	let j = |c: &Cpu, at: u32| jal_of(&nh::reader(c), at);
	match a {
		Act::Slot(i) if i < 4 => {
			let items = nh::gp_imm(c, s + 0x30).wrapping_add(8 * i);
			let cbs = hi_lo(&nh::reader(c), s + 0x104, s + 0x108).wrapping_add(8 * i);
			let on = c.mem.ram.get(items as usize).is_some_and(|&v| v != 0);
			let cb = c.mem.rd32(cbs);
			if !(on && cb != 0) {
				return false;
			}
			let cur = nh::gp_imm(c, s + 0x28);
			c.mem.wr32(cur, i); // the list's own cursor word, as its Up / Down branches keep it
			fresh_clock(c);
			nh::call(c, cb, &[8 * i]);
			true
		}
		Act::Slot(_) => false,
		Act::Yes => {
			let table = hi_lo(&nh::reader(c), b + 0x40, b + 0x48);
			let case = c.mem.rd32(table.wrapping_add(4 * (msg - 1)));
			let yes_at = case.wrapping_add(0x18);
			if !nh::top_ok(c.mem.rd32(yes_at), JAL) || !nh::top_ok(c.mem.rd32(case + 0xc), 0x3043_0000) {
				return false;
			}
			let yes = j(c, yes_at);
			nh::call(c, yes, &[]);
			true
		}
		Act::No => {
			let table = hi_lo(&nh::reader(c), b + 0x40, b + 0x48);
			let case = c.mem.rd32(table.wrapping_add(4 * (msg - 1)));
			if !shape_at(&nh::reader(c), case, &NO_SHAPE) {
				return false;
			}
			let (no1, no2) = (j(c, case + 0x30), j(c, case + 0x38));
			nh::call(c, no1, &[]);
			nh::call(c, no2, &[]);
			let flag = hi_lo(&nh::reader(c), case + 0x40, case + 0x44);
			if c.mem.ram.get(flag as usize).is_some_and(|&v| v != 0) {
				let a0 = c.mem.rd32(nh::gp_imm(c, case + 0x54));
				let (f3, f4, f5) = (j(c, case + 0x50), j(c, case + 0x58), j(c, case + 0x60));
				nh::call(c, f3, &[a0]);
				nh::call(c, f4, &[]);
				nh::call(c, f5, &[]);
			}
			true
		}
		Act::Back | Act::Close => {
			let fa = hi_lo(&nh::reader(c), s + 0x154, s + 0x158);
			let flag_a = c.mem.ram.get(fa as usize).copied().unwrap_or(0) != 0;
			let fb = nh::gp_imm(c, s + 0x160);
			let flag_b = c.mem.ram.get(fb as usize).copied().unwrap_or(0) != 0;
			let (p, q) = (j(c, s + 0x1bc), j(c, s + 0x1c4));
			let v0 = if flag_a {
				let x0 = j(c, s + 0x1b4);
				nh::call(c, x0, &[])
			} else if a == Act::Back {
				let x = if flag_b { j(c, s + 0x16c) } else { j(c, s + 0x17c) };
				nh::call(c, x, &[0])
			} else if flag_b {
				return false; // retail's Start does nothing here
			} else {
				let (x3, p3, q3) = (j(c, s + 0x1dc), j(c, s + 0x1e4), j(c, s + 0x1ec));
				let v0 = nh::call(c, x3, &[]);
				nh::call(c, p3, &[v0]);
				nh::call(c, q3, &[page]);
				return true;
			};
			nh::call(c, p, &[v0]);
			nh::call(c, q, &[page]);
			true
		}
	}
}

/// nm2_pause.rs `flushed`: hook the Save / Load input handler of each root found.
pub fn flushed(c: &mut Cpu, roots: &[u32]) {
	for &root in roots {
		let at = input_of(root);
		if decode(&nh::reader(c), at).is_some() {
			nh::install(c, at, "rc3_nm3_save", hand);
		}
	}
}

/// The page's own cursor and phases (game thread). Pure over its inputs; ticks through `tick`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Page {
	pub up: bool,
	pub sel: usize,
	/// Our overwrite question is up.
	pub ask: bool,
	/// A card access runs (from our pick until retail's state is 0 again).
	pub busy: bool,
	/// Save over a used slot, Yes given: the box's own Yes goes once message 33 is up.
	pub over: bool,
	/// [b72 X2] Our question stands for retail's, which was already open when the page came up (answered by `Act::Yes` / `Act::No`).
	pub held: bool,
	/// [b73 M2] The card access after No on a held question: retail checks the card ("Checking Memory Card (PS2)" [C b73C_no
	/// f000046]), not "Saving Data.". Cleared with `busy`.
	pub checking: bool,
	seen_box: bool,
	age: u32,
	prev: u16,
}

/// A player request for the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
	Row(usize, bool),
	Back,
	Answer(bool),
}

pub const UP_B: u16 = 0x1000;
pub const DOWN_B: u16 = 0x4000;
pub const CROSS: u16 = 0x40;
pub const CIRCLE: u16 = 0x20;
pub const TRIANGLE: u16 = 0x10;
pub const START: u16 = 0x800;
pub const SELECT: u16 = 0x100;
pub const BITS: u16 = UP_B | DOWN_B | CROSS | CIRCLE | TRIANGLE | START | SELECT;
const BUSY_CAP: u32 = 1200;

impl Page {
	pub fn interrupted(&mut self, buttons:u16) {
		self.prev = buttons;
		self.over = false;
		self.ask = false;
		self.held = false;
		self.busy = true;
		self.seen_box = true;
		self.age = 0;
	}

	/// One field: `retail_cur` (taken when the page comes up), `save` = Save page, `used[i]`, `boxed` = retail's state word != 0,
	/// `msg` = the card message. Takes the page's bits out of `buttons`. Returns the action to queue.
	#[allow(clippy::too_many_arguments)]
	pub fn field(&mut self, retail_cur: usize, save: bool, used: &[bool], boxed: bool, msg: u32, buttons: &mut u16, ask: Option<Ask>, pending: bool, mut tick: impl FnMut(rac_engine::ui::UiSound)) -> Option<Act> {
		use rac_engine::ui::UiSound;
		let n = used.len().max(1);
		if !self.up {
			*self = Page { up: true, sel: retail_cur.min(n - 1), prev: *buttons, ..Default::default() };
		}
		let edge = *buttons & !self.prev;
		self.prev = *buttons;
		*buttons &= !BITS;
		if save && !self.busy && !self.ask && !pending && boxed && msg == MSG_OVERWRITE {
			self.ask = true; // [b72 X2] retail's question is open already (a quick load at it): ours stands for it
			self.held = true;
		}
		if self.busy {
			self.age += 1;
			self.seen_box |= boxed;
			if self.over && boxed && msg == MSG_OVERWRITE && !pending {
				self.over = false;
				return Some(Act::Yes); // retail's own question, answered by its own Yes: the player is asked once (ours)
			}
			if (self.seen_box && !boxed && !pending) || self.age > BUSY_CAP {
				self.busy = false;
				self.over = false;
				self.checking = false;
			}
			return None;
		}
		if pending {
			return None;
		}
		let ask = ask.or(if self.ask {
			if edge & (CROSS | CIRCLE) != 0 {
				Some(Ask::Answer(true))
			} else if edge & TRIANGLE != 0 {
				Some(Ask::Answer(false))
			} else {
				None
			}
		} else if edge & DOWN_B != 0 {
			self.go((self.sel + 1) % n, &mut tick);
			None
		} else if edge & UP_B != 0 {
			self.go((self.sel + n - 1) % n, &mut tick);
			None
		} else if edge & CROSS != 0 {
			Some(Ask::Row(self.sel, true))
		} else if edge & TRIANGLE != 0 {
			Some(Ask::Back)
		} else if edge & (START | SELECT) != 0 {
			tick(UiSound::Back);
			return Some(Act::Close);
		} else {
			None
		});
		match ask {
			Some(Ask::Answer(yes)) if self.ask => {
				self.ask = false;
				tick(if yes { UiSound::Select } else { UiSound::Back });
				if self.held {
					return Some(self.answer_held(yes));
				}
				yes.then(|| self.start(true))
			}
			Some(Ask::Answer(_)) => None,
			Some(Ask::Back) if self.ask => {
				self.ask = false;
				tick(UiSound::Back);
				self.held.then(|| self.answer_held(false))
			}
			Some(Ask::Back) => {
				tick(UiSound::Back);
				Some(Act::Back)
			}
			Some(Ask::Row(i, confirm)) if !self.ask && i < n => {
				self.go(i, &mut tick);
				if !confirm {
					return None;
				}
				let u = used[i];
				if !save && !u {
					tick(UiSound::Back); // an empty slot has nothing to load: refused here, retail never sees it
					return None;
				}
				tick(UiSound::Select);
				if save && u {
					self.ask = true; // ours first; the game's function runs only on Yes
					return None;
				}
				Some(self.start(false))
			}
			_ => None,
		}
	}

	/// [b72 X2] Retail's own question answered (it is up already): busy until its box closes.
	fn answer_held(&mut self, yes: bool) -> Act {
		self.held = false;
		self.busy = true;
		self.over = false;
		self.checking = !yes;
		self.seen_box = true;
		self.age = 0;
		if yes { Act::Yes } else { Act::No }
	}

	fn start(&mut self, over: bool) -> Act {
		self.busy = true;
		self.over = over;
		self.checking = false;
		self.seen_box = false;
		self.age = 0;
		Act::Slot(self.sel as u32)
	}

	fn go(&mut self, i: usize, tick: &mut impl FnMut(rac_engine::ui::UiSound)) {
		if i != self.sel {
			self.sel = i;
			tick(rac_engine::ui::UiSound::Move);
		}
	}
}

#[cfg(test)]
#[path = "nm3_save_tests.rs"]
mod tests;
