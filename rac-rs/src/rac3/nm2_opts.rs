//! [PC] [b34 NM2] The NATIVE pause Options list (Save / Load / Controls / Audio-Visual / Quit Game; standing rule "everything native").
//! modern2_optlist.rs keeps its own cursor and plays its own ticks; the list's pad bits never reach retail; a pick, a back or the
//! Quit is the game's own code, run by a hand from inside the Options page's own input handler exactly as its branches do it.
//!
//! - Options page record {+0 active, +4 page handler OH (modern_open.rs SIG), +8, +0xc INPUT handler h = OH + 0x308, ...}.
//! - h (Veldin 0x491938): mode = [gp+imm(h+0xc)] (0 = the list, 1 = retail's Quit box); in mode 0 it calls the list widget (getter
//!   jal(h+0x3c)(0)), the widget's Up / Down, the cursor copy, then sub = jal(h+0x5c)(page, pad edge) (Veldin 0x491e68).
//! - sub: rows = table (lui sub+0x28 / addiu sub+0x34; Veldin 0x2eb2e8) + 0x10 * cursor {+4 enabled byte, +8 callback}; the cursor
//!   per depth = [gp+imm(sub+0x2c) + 4 * depth()], depth() = jal(sub+0x30). Cross: `jalr callback` (a0 = 5); the callbacks
//!   (Save 0x492688, Load 0x4926e0, Controls 0x492738, A/V 0x492788) push their page themselves. Triangle: v0 = jal(sub+0xd4)(), then
//!   the Start tail below from jal(sub+0x110) on = back to the root. Start / Select (unless byte [gp+imm(sub+0xec)]): v0 = jal(sub+0x108)(); jal(sub+0x110)(v0); v0 = jal(sub+0x118)(0);
//!   jal(sub+0x120)(v0) = the pause closes.
//! - Quit row (callback 0x4927e0) only opens retail's Yes / No box (mode 1); its Yes is, in h: mode = 0, jal(h+0x94)(-1, 1),
//!   jal(h+0x9c)(8) (the game leaves to the title). The modern page asks its own Yes / No first, then the hand does that Yes.
use crate::nm2_pause::{imm, jal_target};
use ee_oracle::cpu::Cpu;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

pub const INPUT_OFF: u32 = 0x308;
const HEAD3: [u32; 3] = [0x27bd_ffe0, 0xffb0_0000, 0xffb1_0008];
const SPAN: u32 = 0x40;
const JAL: u32 = 0x0c00_0000;
/// (offset in h, top 16 bits or JAL) and (offset in sub, ...).
const H_SHAPE: [(u32, u32); 5] = [(0xc, 0x8f90_0000), (0x3c, JAL), (0x5c, JAL), (0x94, JAL), (0x9c, JAL)];
const SUB_SHAPE: [(u32, u32); 11] =
	[(0, 0x27bd_0000), (0x28, 0x3c02_0000), (0x2c, 0x2791_0000), (0x30, JAL), (0x34, 0x2452_0000), (0xd4, JAL), (0xec, 0x9382_0000), (0x108, JAL), (0x110, JAL), (0x118, JAL), (0x120, JAL)];
const LR_SHAPE: [(u32, u32); 8] = [(0x13c, 0x3043_0000), (0x154, JAL), (0x15c, JAL), (0x164, JAL), (0x174, 0x3042_0000), (0x18c, JAL), (0x194, JAL), (0x19c, JAL)];

/// The L2 / R2 branches are there (their andi immediates 1 / 2 too). Pure over a reader.
pub fn lr_ok(rd: impl Fn(u32) -> u32, sub: u32) -> bool {
	LR_SHAPE.iter().all(|&(o, v)| top_ok(rd(sub + o), v)) && rd(sub + 0x13c) & 0xffff == 1 && rd(sub + 0x174) & 0xffff == 2
}
pub const ROWS: u32 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
	/// Rows 0..3 (Save, Load, Controls, Audio / Visual): the row's own callback.
	Row(u32),
	/// Quit Game, already answered Yes on the modern page: retail's Yes.
	Quit,
	/// Triangle: back to the root.
	Back,
	/// Start: close the pause.
	Close,
	/// [b35 NM3] L2 / R2: the neighbour page (the sub-handler's own L2 / R2 branches).
	Prev,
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
	if log_on() {
		eprintln!("rac3: nm2: queued options {a:?}");
	}
}

pub fn pending() -> bool {
	lock(&PENDING).is_some()
}

fn top_ok(w: u32, v: u32) -> bool {
	if v == JAL {
		w & 0xfc00_0000 == JAL
	} else {
		w & 0xffff_0000 == v
	}
}

/// `h` is the Options input handler and `sub` its list sub-handler. Pure over a reader.
pub fn shape_ok(rd: impl Fn(u32) -> u32, h: u32) -> bool {
	if (0..3).any(|k| rd(h + 4 * k) != HEAD3[k as usize]) || !H_SHAPE.iter().all(|&(o, v)| top_ok(rd(h + o), v)) {
		return false;
	}
	let sub = jal_target(rd(h + 0x5c), h + 0x5c);
	SUB_SHAPE.iter().all(|&(o, v)| top_ok(rd(sub + o), v))
}

fn sx(v: u32) -> u64 {
	v as i32 as i64 as u64
}

fn call(c: &mut Cpu, f: u32, args: &[u32]) -> u32 {
	for (i, a) in args.iter().enumerate() {
		c.s(4 + i, sx(*a));
	}
	c.call(f);
	c.g(2) as u32
}

fn jal_at(c: &mut Cpu, at: u32) -> u32 {
	let w = c.mem.rd32(at);
	jal_target(w, at)
}

/// Hand on the Options input handler (a0 = the Options page record).
pub fn opts_hand(c: &mut Cpu) -> bool {
	if !UP.load(Ordering::Relaxed) {
		return false;
	}
	let page = c.g(4) as u32;
	let h = c.mem.rd32(page.wrapping_add(0xc));
	let oh = c.mem.rd32(page.wrapping_add(4));
	if oh.wrapping_add(INPUT_OFF) != h || !shape_ok(|a| crate::pause_root::rd(&c.mem.ram, a).unwrap_or(0), h) {
		return false;
	}
	let gp = c.g(28) as u32;
	let mode_w = c.mem.rd32(h + 0xc);
	let mode = c.mem.rd32(gp.wrapping_add(imm(mode_w)));
	if mode != 0 {
		return false; // retail's own Quit box is up (never ours): leave it
	}
	let Some(a) = lock(&PENDING).take() else { return false };
	let (r, pc, npc) = (c.r, c.pc, c.npc);
	let sub = jal_at(c, h + 0x5c);
	let ok = match a {
		Act::Row(i) => {
			let (hi, lo) = (c.mem.rd32(sub + 0x28), c.mem.rd32(sub + 0x34));
			let table = ((hi & 0xffff) << 16).wrapping_add(imm(lo));
			let row = table.wrapping_add(0x10 * i);
			let on = i < ROWS - 1 && c.mem.ram.get(row.wrapping_add(4) as usize).is_some_and(|&b| b != 0);
			let f = c.mem.rd32(row.wrapping_add(8));
			if on && f != 0 {
				// The cursor words as the list keeps them: the widget's (+8) and the per-depth copy the sub-handler reads.
				let get = jal_at(c, h + 0x3c);
				let w = call(c, get, &[0]);
				if (0x10_0000..0x200_0000).contains(&w) {
					c.mem.wr32(w + 8, i);
				}
				let depth_f = jal_at(c, sub + 0x30);
				let d = call(c, depth_f, &[]);
				let arr = gp.wrapping_add(imm(c.mem.rd32(sub + 0x2c)));
				if d < 8 {
					c.mem.wr32(arr + 4 * d, i);
				}
				call(c, f, &[5]);
			}
			on && f != 0
		}
		Act::Quit => {
			let (q0, q1) = (jal_at(c, h + 0x94), jal_at(c, h + 0x9c));
			call(c, q0, &[u32::MAX, 1]);
			call(c, q1, &[8]);
			true
		}
		Act::Back => {
			// Triangle: v0 = jal(sub+0xd4)(), then the same tail as Start's (the `b 0x491f78` after it)
			let (f0, f1, f2, f3) = (jal_at(c, sub + 0xd4), jal_at(c, sub + 0x110), jal_at(c, sub + 0x118), jal_at(c, sub + 0x120));
			let v0 = call(c, f0, &[]);
			call(c, f1, &[v0]);
			let v0 = call(c, f2, &[0]);
			call(c, f3, &[v0]);
			true
		}
		Act::Prev | Act::Next => {
			let o = if a == Act::Prev { 0x154 } else { 0x18c };
			if lr_ok(|x| crate::pause_root::rd(&c.mem.ram, x).unwrap_or(0), sub) {
				let (f0, f1, f2) = (jal_at(c, sub + o), jal_at(c, sub + o + 8), jal_at(c, sub + o + 0x10));
				let v0 = call(c, f0, &[]);
				call(c, f1, &[v0]);
				call(c, f2, &[page]);
				true
			} else {
				false
			}
		}
		Act::Close => {
			let flag = gp.wrapping_add(imm(c.mem.rd32(sub + 0xec)));
			if c.mem.ram.get(flag as usize).copied().unwrap_or(0) != 0 {
				false
			} else {
				let (f0, f1, f2, f3) = (jal_at(c, sub + 0x108), jal_at(c, sub + 0x110), jal_at(c, sub + 0x118), jal_at(c, sub + 0x120));
				let v0 = call(c, f0, &[]);
				call(c, f1, &[v0]);
				let v0 = call(c, f2, &[0]);
				call(c, f3, &[v0]);
				true
			}
		}
	};
	(c.r, c.pc, c.npc) = (r, pc, npc);
	if log_on() {
		eprintln!("rac3: nm2: native options {a:?} {} (handler {h:08x})", if ok { "called the game's function" } else { "refused" });
	}
	false
}

/// nm1_native.rs `flushed`: hook the Options input handler of every copy of the Options page handler (modern_open.rs SIG).
pub fn flushed(c: &mut Cpu, ohs: &[u32]) {
	static KNOWN: Mutex<Vec<(u32, u64)>> = Mutex::new(Vec::new());
	for &oh in ohs {
		let at = oh + INPUT_OFF;
		if !shape_ok(|a| crate::pause_root::rd(&c.mem.ram, a).unwrap_or(0), at) {
			continue;
		}
		let hash = ee_oracle::rec::hash(&c.mem, at, at + SPAN);
		let mut k = lock(&KNOWN);
		if k.contains(&(at, hash)) {
			continue;
		}
		k.push((at, hash));
		crate::nm3_hand::note(at, hash); // [b35 NM3] the Options list acts only when its handler is hooked
		let head = [0, 1, 2, 3].map(|i| crate::pause_root::rd(&c.mem.ram, at + 4 * i).unwrap_or(0));
		let set: &'static [ee_oracle::rec::Hand] = Box::leak(Box::new([ee_oracle::rec::Hand { entry: at, end: at + SPAN, hash, est: 0, f: opts_hand }]));
		ee_oracle::rec::register_hand(set);
		c.add_host_stub(at, "rc3_nm2_opts", head, opts_hand);
		if log_on() {
			eprintln!("rac3: nm2: hand on the Options input handler at {at:08x}");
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
	fn the_veldin_options_handler_has_the_shape() {
		let w = |a: u32| -> u32 {
			match a {
				0x49_1938 => 0x27bd_ffe0,
				0x49_193c => 0xffb0_0000,
				0x49_1940 => 0xffb1_0008,
				0x49_1944 => 0x8f90_c570,
				0x49_1974 => 0x0c12_6184,
				0x49_1994 => 0x0c12_479a,
				0x49_19cc => 0x0c10_68fc,
				0x49_19d4 => 0x0c04_f4f0,
				0x49_1e68 => 0x27bd_ffd0,
				0x49_1e90 => 0x3c02_002f,
				0x49_1e94 => 0x2791_c538,
				0x49_1e98 => 0x0c14_5da2,
				0x49_1e9c => 0x2452_b2e8,
				0x49_1f3c => 0x0c11_ff8a,
				0x49_1f54 => 0x9382_9e7c,
				0x49_1f70 => 0x0c11_faf8,
				0x49_1f78 => 0x0c14_5dd2,
				0x49_1f80 => 0x0c12_4534,
				0x49_1f88 => 0x0c14_5824,
				_ => 0,
			}
		};
		assert!(shape_ok(w, 0x49_1938));
		assert_eq!(jal_target(w(0x49_1994), 0x49_1994), 0x49_1e68);
		assert_eq!(((0x3c02_002fu32 & 0xffff) << 16).wrapping_add(imm(0x2452_b2e8)), 0x2e_b2e8, "the row table");
		assert!(!shape_ok(|a| if a == 0x49_1f3c { 0 } else { w(a) }, 0x49_1938));
		let lr = |a: u32| -> u32 {
			match a - 0x49_1e68 {
				0x13c => 0x3043_0001,
				0x154 => 0x0c12_3636,
				0x15c => 0x0c14_5dd2,
				0x164 => 0x0c14_5824,
				0x174 => 0x3042_0002,
				0x18c => 0x0c12_844a,
				0x194 => 0x0c14_5dd2,
				0x19c => 0x0c14_5824,
				_ => 0,
			}
		};
		assert!(lr_ok(lr, 0x49_1e68), "the L2 / R2 branches [C f_cv ram_200]");
		assert!(!lr_ok(|a| if a == 0x49_1fa4 { 0x3043_0002 } else { lr(a) }, 0x49_1e68));
	}
}
