//! Modern Missions uses the original input handler for Back, Close and Next.
//! The Modern cursor updates the two list position words before that handler
//! selects the active mission. Physical scrolling remains available on other layouts.
//!
//! Facts [C]: page record {+0 1, +4 page handler = root +
//! 0xeba0 (Veldin 0x48e0c0), +8, +0xc INPUT handler M = page handler + 0xad0 (0x48eb90)}. M reads the pad edge (+0x1c4):
//! - Triangle (`andi 0x10` at M+0xa4; sound skipped, ours plays): if [gp+imm(M+0xbc)]: v0 = jal(M+0xfc)(); jal(M+0x104)(v0); else
//!   v0 = jal(M+0xc8)(); v0 = (v0 == 2) ? jal(M+0xdc)() : jal(M+0xec)(); jal(M+0x138)(v0); then jal(M+0x140)(page) (back to the root).
//! - Start / Select (`andi 0xd00` at M+0x114): if [gp+imm(M+0xbc)]: jal(M+0x128)([gp+imm(M+0x12c)]); v0 = jal(M+0x130)();
//!   jal(M+0x138)(v0); jal(M+0x140)(page) (the pause closes).
//! - [b36 NM4] R2 (`andi 2` at M+0x170, only when the flag is 0 and jal(M+0x158)() != 2): v0 = jal(M+0x188)() (the next page's
//!   record); jal(M+0x190)(v0); jal(M+0x198)(page). There is no L2 branch (Missions is the first tab).
use crate::nm3_hand::{self as nh, jal_of, shape_at, JAL};
use ee_oracle::cpu::Cpu;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

pub const INPUT_OFF: u32 = 0xad0;
const SHAPE: [(u32, u32); 14] = [
	(0, 0x27bd_0000),
	(0xa4, 0x3062_0000),
	(0xbc, 0x8f83_0000),
	(0xc8, JAL),
	(0xdc, JAL),
	(0xec, JAL),
	(0xfc, JAL),
	(0x104, JAL),
	(0x114, 0x3062_0000),
	(0x128, JAL),
	(0x12c, 0x8f84_0000),
	(0x130, JAL),
	(0x138, JAL),
	(0x140, JAL),
];
/// [b36 NM4] The R2 branch.
const NEXT_SHAPE: [(u32, u32); 5] = [(0x158, JAL), (0x170, 0x3042_0000), (0x188, JAL), (0x190, JAL), (0x198, JAL)];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
	Back,
	Close,
	/// [b36 NM4] R2: the next page.
	Next,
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
		eprintln!("rac3: nm3: queued missions {a:?}");
	}
}

pub fn pending() -> bool {
	lock(&PENDING).is_some()
}

pub fn input_of(root_h: u32) -> u32 {
	if root_h == 0 {
		0
	} else {
		root_h + crate::modern2_ms::MS_OFF + INPUT_OFF
	}
}

/// The Missions input handler's shape (with its two andi masks). Pure over a reader.
pub fn shape_ok(rd: &impl Fn(u32) -> u32, m: u32) -> bool {
	shape_at(rd, m, &SHAPE) && rd(m + 0xa4) & 0xffff == 0x10 && rd(m + 0x114) & 0xffff == 0xd00
}

/// [b36 NM4] The R2 branch is there. Pure over a reader.
pub fn next_ok(rd: &impl Fn(u32) -> u32, m: u32) -> bool {
	shape_at(rd, m, &NEXT_SHAPE) && rd(m + 0x170) & 0xffff == 2
}

/// Hand on the Missions input handler (a0 = the page record).
pub fn hand(c: &mut Cpu) -> bool {
	if !UP.load(Ordering::Relaxed) {
		return false;
	}
	let page = c.g(4) as u32;
	let (m, ph) = {
		let rd = nh::reader(c);
		(rd(page.wrapping_add(0xc)), rd(page.wrapping_add(4)))
	};
	if ph.wrapping_add(INPUT_OFF) != m || !shape_ok(&nh::reader(c), m) {
		return false;
	}
	let action = lock(&PENDING).take();
	let Some(a) = action else {
		crate::modern2_ms::cursor::apply(c, page);
		return false;
	};
	if a == Act::Next {
		return next(c, m, page);
	}
	let (r, pc, npc) = (c.r, c.pc, c.npc);
	let j = |c: &Cpu, o: u32| jal_of(&nh::reader(c), m + o);
	let flag = {
		let a = nh::gp_imm(c, m + 0xbc);
		nh::reader(c)(a) != 0
	};
	match a {
		Act::Back => {
			let v0 = if flag {
				let (f0, f1) = (j(c, 0xfc), j(c, 0x104));
				let v0 = nh::call(c, f0, &[]);
				nh::call(c, f1, &[v0]);
				None
			} else {
				let f0 = j(c, 0xc8);
				let k = nh::call(c, f0, &[]);
				let f1 = if k == 2 { j(c, 0xdc) } else { j(c, 0xec) };
				Some(nh::call(c, f1, &[]))
			};
			if let Some(v0) = v0 {
				let f = j(c, 0x138);
				nh::call(c, f, &[v0]);
			}
		}
		Act::Next => unreachable!(),
		Act::Close => {
			if flag {
				let f = j(c, 0x128);
				let arg = {
					let a = nh::gp_imm(c, m + 0x12c);
					nh::reader(c)(a)
				};
				nh::call(c, f, &[arg]);
			}
			let (f0, f1) = (j(c, 0x130), j(c, 0x138));
			let v0 = nh::call(c, f0, &[]);
			nh::call(c, f1, &[v0]);
		}
	}
	let f = j(c, 0x140);
	nh::call(c, f, &[page]);
	(c.r, c.pc, c.npc) = (r, pc, npc);
	if nh::log_on() {
		eprintln!("rac3: nm3: native missions {a:?} called the game's function (handler {m:08x})");
	}
	false
}

/// [b36 NM4] R2 as the handler's own branch (refused while its flag / mode says retail would not take it).
fn next(c: &mut Cpu, m: u32, page: u32) -> bool {
	if !next_ok(&nh::reader(c), m) {
		return false;
	}
	let (r, pc, npc) = (c.r, c.pc, c.npc);
	let j = |c: &Cpu, o: u32| jal_of(&nh::reader(c), m + o);
	let flag = {
		let a = nh::gp_imm(c, m + 0xbc);
		nh::reader(c)(a) != 0
	};
	let mode = if flag { 2 } else { let f = j(c, 0x158); nh::call(c, f, &[]) };
	let ok = mode != 2;
	if ok {
		let (f0, f1, f2) = (j(c, 0x188), j(c, 0x190), j(c, 0x198));
		let v0 = nh::call(c, f0, &[]);
		nh::call(c, f1, &[v0]);
		nh::call(c, f2, &[page]);
	}
	(c.r, c.pc, c.npc) = (r, pc, npc);
	if nh::log_on() {
		eprintln!("rac3: nm3: native missions Next {} (handler {m:08x})", if ok { "called the game's function" } else { "refused" });
	}
	false
}

/// nm2_pause.rs `flushed`: hook the Missions input handler of each root found.
pub fn flushed(c: &mut Cpu, roots: &[u32]) {
	for &root in roots {
		let at = input_of(root);
		if shape_ok(&nh::reader(c), at) {
			nh::install(c, at, "rc3_nm3_ms", hand);
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_veldin_missions_handler_has_the_shape() {
		let w = |a: u32| -> u32 {
			match a.wrapping_sub(0x48_eb90) {
				0 => 0x27bd_fff0,
				0xa4 => 0x3062_0010,
				0xbc => 0x8f83_c380,
				0xc8 => 0x0c11_f6d8,
				0xdc => 0x0c12_3ee6,
				0xec => 0x0c11_ff8a,
				0xfc => 0x0c12_280a,
				0x104 => 0x0c14_5dd2,
				0x114 => 0x3062_0d00,
				0x128 => 0x0c11_f6c2,
				0x12c => 0x8f84_8bac,
				0x130 => 0x0c11_faf8,
				0x138 => 0x0c14_5dd2,
				0x140 => 0x0c14_5824,
				0x158 => 0x0c11_f6d8,
				0x170 => 0x3042_0002,
				0x188 => 0x0c12_1a60,
				0x190 => 0x0c14_5dd2,
				0x198 => 0x0c14_5824,
				_ => 0,
			}
		};
		assert!(shape_ok(&w, 0x48_eb90));
		assert_eq!(input_of(0x47_f520), 0x48_eb90);
		assert!(!shape_ok(&|a| if a == 0x48_ec34 { 0x3062_0020 } else { w(a) }, 0x48_eb90));
		assert!(next_ok(&w, 0x48_eb90));
		assert!(!next_ok(&|a| if a == 0x48_ed00 { 0x3042_0001 } else { w(a) }, 0x48_eb90));
	}
}
