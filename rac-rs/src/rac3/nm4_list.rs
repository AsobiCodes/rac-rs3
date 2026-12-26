//! [PC] [b36 NM4] The NATIVE pause Help and Special lists (standing rule "everything native"). modern2_help.rs keeps its own cursor
//! and plays one tick per move; the list's pad bits never reach retail. A move / pick / back / tab is done by a hand from inside the
//! page's own retail INPUT handler as its code does it: the shared list widget's cursor (getter jal(H+g)(0), `nm3_hand::set_list`),
//! the page's own cursor-copy function, then its Cross / Triangle / L2 / R2 branches' calls. No pad pulses, no outside RAM writes.
//!
//! - Help: H = root + 0x21c60 + 0x3a0 (0x4a1520): getter jal(H+0x10)(0), widget Up / Down jal(H+0x24)(w, pad), copy jal(H+0x2c)()
//!   ([gp+imm(S+4)] = widget row), sub S = jal(H+0x34)(page) (0x4a1d40). S: Cross (andi 0x40 @S+0x24, only if [gp+imm(S+4)] >= 0):
//!   jal(S+0x30)() opens the row's page; Triangle / Start / Select (andi 0x910 @S+0x44): jal(S+0x50)(), jal(S+0x7c)(v0),
//!   jal(S+0x84)(page); L2 (andi 1 @S+0x4c): jal(S+0x74)(0), same tail; R2 (andi 2 @S+0x94): jal(S+0xac)(), jal(S+0xb4)(v0),
//!   jal(S+0xbc)(page).
//! - Special: H = root + 0x133a8 + 0x288 (0x492b50): mode [gp+imm(H+0xc)] must be 0 (else retail's own box); getter jal(H+0x3c)(0),
//!   copy jal(H+0x98)() ([gp+imm(S+0x20)] = row), sub S = jal(H+0xa4)(page, pad) (0x493078). S: Cross (andi 0x40 @S+0x14): row =
//!   hi/lo(S+0x24, S+0x28) + 0x10 * cursor {+4 enabled byte, +8 callback}: `jalr callback` (a0 = row); Triangle / Start / Select
//!   (andi 0x910 @S+0x70): jal(S+0x7c)(), jal(S+0x84)(v0), jal(S+0x8c)(page); L2 (andi 1 @S+0xa0): jal(S+0xac)(), +0xb4, +0xbc;
//!   no R2 (the last tab).
//! Order (found by run n_hp: a pick done at H's entry with H's body run after it opened Moves 40 fields late and lost the next
//! Triangle; a second hand on S never fired: S is reached by a compiled direct `jal`): a move sets the widget cursor at H's entry
//! and H's own copy runs right after it as for a retail Up / Down; a pick runs H's own sequence up to S (getter, cursor, copy), then
//! S's Cross branch, and the hand returns true: H is done for this field, as retail's H is after its Cross (only H's per-field tail
//! after S, the close-request check, waits one field).
use crate::nm3_hand::{self as nh, hi_lo, jal_of, shape_at, JAL};
use ee_oracle::cpu::Cpu;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
	Help,
	Special,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
	/// The widget cursor on row i (and the page's copy of it).
	Cursor(u32),
	/// Cursor, then the Cross branch (the row's page opens).
	Row(u32),
	Back,
	Prev,
	Next,
}

const H_HELP: [(u32, u32); 4] = [(0x10, JAL), (0x24, JAL), (0x2c, JAL), (0x34, JAL)];
const S_HELP: [(u32, u32); 13] = [
	(4, 0x8f82_0000),
	(0x24, 0x3042_0000),
	(0x30, JAL),
	(0x44, 0x3083_0000),
	(0x4c, 0x3082_0000),
	(0x50, JAL),
	(0x74, JAL),
	(0x7c, JAL),
	(0x84, JAL),
	(0x94, 0x3082_0000),
	(0xac, JAL),
	(0xb4, JAL),
	(0xbc, JAL),
];
const S_HELP_MASKS: [(u32, u32); 4] = [(0x24, 0x40), (0x44, 0x910), (0x4c, 1), (0x94, 2)];
const H_SPECIAL: [(u32, u32); 4] = [(0xc, 0x8f90_0000), (0x3c, JAL), (0x98, JAL), (0xa4, JAL)];
const S_SPECIAL: [(u32, u32); 12] = [
	(0x14, 0x3202_0000),
	(0x20, 0x8f82_0000),
	(0x24, 0x3c03_0000),
	(0x28, 0x2465_0000),
	(0x70, 0x3202_0000),
	(0x7c, JAL),
	(0x84, JAL),
	(0x8c, JAL),
	(0xa0, 0x3042_0000),
	(0xac, JAL),
	(0xb4, JAL),
	(0xbc, JAL),
];
const S_SPECIAL_MASKS: [(u32, u32); 3] = [(0x14, 0x40), (0x70, 0x910), (0xa0, 1)];

/// (page handler offset from the root, INPUT handler offset from the page handler).
pub fn offsets(k: Kind) -> (u32, u32) {
	match k {
		Kind::Help => (0x2_1c60, 0x3a0),
		Kind::Special => (0x1_33a8, 0x288),
	}
}

pub fn input_of(k: Kind, root_h: u32) -> u32 {
	if root_h == 0 {
		0
	} else {
		root_h + offsets(k).0 + offsets(k).1
	}
}

/// (getter, copy, sub) offsets in H.
fn h_offs(k: Kind) -> (u32, u32, u32) {
	match k {
		Kind::Help => (0x10, 0x2c, 0x34),
		Kind::Special => (0x3c, 0x98, 0xa4),
	}
}

/// H and its sub S have their shapes (masks too). Pure over a reader.
pub fn shape_ok(rd: &impl Fn(u32) -> u32, k: Kind, h: u32) -> bool {
	let (hs, ss, sm): (&[(u32, u32)], &[(u32, u32)], &[(u32, u32)]) = match k {
		Kind::Help => (&H_HELP, &S_HELP, &S_HELP_MASKS),
		Kind::Special => (&H_SPECIAL, &S_SPECIAL, &S_SPECIAL_MASKS),
	};
	if !shape_at(rd, h, hs) {
		return false;
	}
	let s = jal_of(rd, h + h_offs(k).2);
	shape_at(rd, s, ss) && sm.iter().all(|&(o, m)| rd(s + o) & 0xffff == m)
}

static UP: AtomicBool = AtomicBool::new(false);
static PENDING: Mutex<Option<(Kind, Act)>> = Mutex::new(None);


fn lock<T>(m: &'static Mutex<T>) -> std::sync::MutexGuard<'static, T> {
	m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn set_up(on: bool) {
	UP.store(on, Ordering::Relaxed);
	if !on {
		lock(&PENDING).take();
	}
}

pub fn queue(k: Kind, a: Act) {
	*lock(&PENDING) = Some((k, a));
	if nh::log_on() {
		eprintln!("rac3: nm4: queued {k:?} {a:?}");
	}
}


fn hand_k(c: &mut Cpu, k: Kind) -> bool {
	if !UP.load(Ordering::Relaxed) {
		return false;
	}
	let page = c.g(4) as u32;
	let (h, ph) = {
		let rd = nh::reader(c);
		(rd(page.wrapping_add(0xc)), rd(page.wrapping_add(4)))
	};
	if ph.wrapping_add(offsets(k).1) != h || !shape_ok(&nh::reader(c), k, h) {
		return false;
	}
	if k == Kind::Special && c.mem.rd32(nh::gp_imm(c, h + 0xc)) != 0 {
		return false; // retail's own box is up
	}
	let Some((pk, a)) = *lock(&PENDING) else { return false };
	if pk != k {
		return false;
	}
	lock(&PENDING).take();
	let (r, pc, npc) = (c.r, c.pc, c.npc);
	let (go, gc, gs) = h_offs(k);
	let j = |c: &Cpu, at: u32| jal_of(&nh::reader(c), at);
	let s = j(c, h + gs);
	let set = |c: &mut Cpu, i: u32| {
		let fg = j(c, h + go);
		let w = nh::call(c, fg, &[0]);
		nh::set_list(c, w, i);
	};
	let tail = |c: &mut Cpu, v0: u32, o: u32| {
		let (f0, f1) = (j(c, s + o), j(c, s + o + 8));
		nh::call(c, f0, &[v0]);
		nh::call(c, f1, &[page]);
	};
	let ok = match (k, a) {
		(_, Act::Cursor(i)) => {
			set(c, i);
			true
		}
		(_, Act::Row(i)) => {
			set(c, i);
			let fc = j(c, h + gc);
			nh::call(c, fc, &[]);
			pick(c, k, s, page)
		}
		(_, Act::Back) => {
			let f = j(c, s + if k == Kind::Help { 0x50 } else { 0x7c });
			let v0 = nh::call(c, f, &[]);
			tail(c, v0, if k == Kind::Help { 0x7c } else { 0x84 });
			true
		}
		(_, Act::Prev) => {
			let f = j(c, s + if k == Kind::Help { 0x74 } else { 0xac });
			let v0 = nh::call(c, f, &[0]);
			tail(c, v0, if k == Kind::Help { 0x7c } else { 0xb4 });
			true
		}
		(Kind::Help, Act::Next) => {
			let f = j(c, s + 0xac);
			let v0 = nh::call(c, f, &[]);
			tail(c, v0, 0xb4);
			true
		}
		(Kind::Special, Act::Next) => false,
	};
	(c.r, c.pc, c.npc) = (r, pc, npc);
	if nh::log_on() {
		eprintln!("rac3: nm4: native {k:?} {a:?} {} (handler {h:08x})", if ok { "called the game's function" } else { "refused" });
	}
	matches!(a, Act::Row(_)) // a pick: H is done for this field (retail's H after its Cross); else H runs on with no input
}

/// S's Cross branch on the current row (`s` = S, `page` = the page record S got in a0). False = refused.
/// [b37 NM5] Help: the row opener jal(S+0x30) takes a0 = the page record (S calls it with its own a0 untouched; the opener keeps it
/// in s0 and ends with the page switch jal 0x4e66c8(s0)). NM4 called it with a stale a0: the switch got a wrong record and the
/// sub page opened ~30-40 fields late (run n_hp); with the record it opens in the field of the pick (run n_hp5).
fn pick(c: &mut Cpu, k: Kind, s: u32, page: u32) -> bool {
	match k {
		Kind::Help => {
			let cur = c.mem.rd32(nh::gp_imm(c, s + 4));
			if (cur as i32) >= 0 {
				let f = jal_of(&nh::reader(c), s + 0x30);
				nh::call(c, f, &[page]);
			}
			(cur as i32) >= 0
		}
		Kind::Special => {
			let cur = c.mem.rd32(nh::gp_imm(c, s + 0x20));
			let row = hi_lo(&nh::reader(c), s + 0x24, s + 0x28).wrapping_add(cur.wrapping_mul(0x10));
			let on = c.mem.ram.get(row.wrapping_add(4) as usize & 0x1ff_ffff).is_some_and(|&b| b != 0);
			let f = c.mem.rd32(row.wrapping_add(8));
			if on && f != 0 {
				nh::call(c, f, &[row]);
			}
			on && f != 0
		}
	}
}

fn hand_help(c: &mut Cpu) -> bool {
	hand_k(c, Kind::Help)
}
fn hand_special(c: &mut Cpu) -> bool {
	hand_k(c, Kind::Special)
}

/// nm2_pause.rs `flushed`: hook the Help / Special input handlers of each root found.
pub fn flushed(c: &mut Cpu, roots: &[u32]) {
	let set: [(Kind, &'static str, fn(&mut Cpu) -> bool); 2] = [(Kind::Help, "rc3_nm4_help", hand_help), (Kind::Special, "rc3_nm4_special", hand_special)];
	for &root in roots {
		for (k, name, f) in set {
			let at = input_of(k, crate::menu_sites::origin(&c.mem.ram, root, offsets(k).0));
			if shape_ok(&nh::reader(c), k, at) {
				nh::install(c, at, name, f);
			}
		}
	}
}

#[cfg(test)]
#[path = "nm4_list_tests.rs"]
mod tests;
