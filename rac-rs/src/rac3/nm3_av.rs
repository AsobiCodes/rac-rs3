//! [PC] [b35 NM3] The NATIVE pause Audio / Visual and Controls pages (standing rule "everything native"). modern2_audio.rs /
//! modern2_ctl.rs keep their own cursor and ticks; the page's pad bits never reach retail; a toggle, a slider step, a back or a close
//! is the game's own code (the row's own setter), run by a hand from inside the page's own input handler as its branches do it.
//!
//! - A/V page record {+0 1, +4 page handler = root + 0x106d0, +8, +0xc INPUT handler H = page handler + 0x460 (Veldin 0x490050)}.
//!   H: state word [gp+imm(H+4)], switch (table hi/lo(H+0x2c, H+0x34)); state 0 = case C: getter jal(C+0xc)(0) -> the list widget,
//!   list Up / Down jal(C+0x18)(w, pad), cursor copy [gp+imm(C+0x30)] = jal(C+0x28)(w), then the row action A = jal(C+0x38)(page,
//!   pad) (Veldin 0x490970): Left / Right / Cross (0xa040) -> row table hi/lo(A+0x20, A+0x28) + 12 * cursor, `jalr [row+4]` with a0
//!   = the pad bits = the row's own setter (Sound, Subtitles, Music, Effects, 16:9, Helpdesk text / voice). Triangle: v0 =
//!   jal(A+0x68)(); v0 = jal(A+0x70)(v0); jal(A+0x78)(v0); jal(A+0x80)(page). Start / Select unless byte [gp+imm(A+0x98)]: v0 =
//!   jal(A+0xb4)(); jal(A+0xbc)(v0); jal(A+0xc4)(page).
//! - Controls page record: page handler = root + 0x1fda8, INPUT handler K = page handler + 0x4d0 (Veldin 0x49f798): getter
//!   jal(K+0x40)(0), list jal(K+0x4c)(w, pad), row action R = jal(K+0x54)(page) (Veldin 0x4a0430) reads the pad itself: F =
//!   jal(R+0x20)(pad) (the Rotation speed slider's Left / Right, row 3), then if pad & 0xa040: G = jal(R+0x34)(page) (the toggles:
//!   the cursor row's value steps / wraps; row 3 skipped). Triangle / Start / Select (0x910): v0 = jal(R+0x58)(0); jal(R+0x60)(v0);
//!   jal(R+0x68)(page) (back to Options).
use crate::nm3_hand::{self as nh, hi_lo, jal_of, shape_at, JAL};
use ee_oracle::cpu::Cpu;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

pub const AV_INPUT: u32 = 0x460;
pub const CTL_INPUT: u32 = 0x4d0;
pub const LEFT: u16 = 0x8000;
pub const RIGHT: u16 = 0x2000;
pub const CROSS: u16 = 0x40;
const AV_H: [(u32, u32); 4] = [(0, 0x27bd_0000), (4, 0x8f83_0000), (0x2c, 0x3c02_0000), (0x34, 0x2442_0000)];
const AV_C: [(u32, u32); 5] = [(0xc, JAL), (0x18, JAL), (0x28, JAL), (0x30, 0xaf82_0000), (0x38, JAL)];
const AV_A: [(u32, u32); 14] = [
	(4, 0x30a2_0000),
	(0x18, 0x8f84_0000),
	(0x20, 0x3c03_0000),
	(0x28, 0x2466_0000),
	(0x40, 0x0040_0000),
	(0x68, JAL),
	(0x70, JAL),
	(0x78, JAL),
	(0x80, JAL),
	(0x98, 0x9382_0000),
	(0xb4, JAL),
	(0xbc, JAL),
	(0xc4, JAL),
	(0xc8, 0x0200_0000),
];
const CTL_K: [(u32, u32); 4] = [(0, 0x27bd_0000), (0x40, JAL), (0x4c, JAL), (0x54, JAL)];
const CTL_R: [(u32, u32); 7] = [(0x20, JAL), (0x28, 0x3202_0000), (0x30, 0x3202_0000), (0x34, JAL), (0x58, JAL), (0x60, JAL), (0x68, JAL)];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
	Av,
	Ctl,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
	/// Row i with the pad bit (Left / Right / Cross): the row's own setter.
	Row(u32, u16),
	Back,
	Close,
}

static UP: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(false)];
static PENDING: [Mutex<Option<Act>>; 2] = [Mutex::new(None), Mutex::new(None)];

fn ix(w: Which) -> usize {
	w as usize
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
	m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn set_up(w: Which, on: bool) {
	UP[ix(w)].store(on, Ordering::Relaxed);
	if !on {
		lock(&PENDING[ix(w)]).take();
	}
}

pub fn queue(w: Which, a: Act) {
	*lock(&PENDING[ix(w)]) = Some(a);
	if nh::log_on() {
		eprintln!("rac3: nm3: queued {w:?} {a:?}");
	}
}

pub fn pending(w: Which) -> bool {
	lock(&PENDING[ix(w)]).is_some()
}

/// The input handler of a page of the root `root_h`.
pub fn input_of(w: Which, root_h: u32) -> u32 {
	match (w, root_h) {
		(_, 0) => 0,
		(Which::Av, r) => r + crate::modern2_audio::AV_BACK + AV_INPUT,
		(Which::Ctl, r) => r + crate::modern2_ctl::CTL_OFF + CTL_INPUT,
	}
}

/// A/V: (state case C, row action A) of the input handler `h`. Pure over a reader.
pub fn decode_av(rd: &impl Fn(u32) -> u32, h: u32) -> Option<(u32, u32)> {
	if !shape_at(rd, h, &AV_H) {
		return None;
	}
	let c = rd(hi_lo(rd, h + 0x2c, h + 0x34));
	if !shape_at(rd, c, &AV_C) {
		return None;
	}
	let a = jal_of(rd, c + 0x38);
	shape_at(rd, a, &AV_A).then_some((c, a))
}

/// Controls: the row action R of the input handler `k`. Pure over a reader.
pub fn decode_ctl(rd: &impl Fn(u32) -> u32, k: u32) -> Option<u32> {
	if !shape_at(rd, k, &CTL_K) {
		return None;
	}
	let r = jal_of(rd, k + 0x54);
	(shape_at(rd, r, &CTL_R) && rd(r + 0x28) & 0xffff == 0xa040 && rd(r + 0x30) & 0xffff == 0x0910).then_some(r)
}

/// Pure over a reader.
pub fn speed_addr(rd: &impl Fn(u32) -> u32, root_h: u32) -> Option<u32> {
	let r = decode_ctl(rd, input_of(Which::Ctl, root_h))?;
	let f = jal_of(rd, r + 0x20);
	let shape = [(0x34, 0x3c08_0000), (0x38, 0x3c03_0000), (0x3c, 0x8c63_0000), (0x40, 0x2502_0000), (0x48, 0x2442_0000), (0x4c, 0x0003_0000)];
	if !shape_at(rd, f, &shape) || rd(f + 0x4c) != 0x0003_1900 {
		return None;
	}
	let idx = rd(hi_lo(rd, f + 0x38, f + 0x3c));
	(idx < 8).then(|| hi_lo(rd, f + 0x34, f + 0x40).wrapping_add(crate::nm2_pause::imm(rd(f + 0x48))).wrapping_add(0x10 * idx))
}

fn take(w: Which, c: &Cpu, off: u32) -> Option<(u32, Act)> {
	if !UP[ix(w)].load(Ordering::Relaxed) {
		return None;
	}
	let page = c.g(4) as u32;
	let rd = nh::reader(c);
	let h = rd(page.wrapping_add(0xc));
	if rd(page.wrapping_add(4)).wrapping_add(off) != h {
		return None;
	}
	let a = lock(&PENDING[ix(w)]).take()?;
	Some((page, a))
}

fn done(w: Which, a: Act, ok: bool, h: u32) {
	if nh::log_on() {
		eprintln!("rac3: nm3: native {w:?} {a:?} {} (handler {h:08x})", if ok { "called the game's function" } else { "refused" });
	}
}

/// Hand on the A/V input handler (a0 = the page record).
pub fn av_hand(c: &mut Cpu) -> bool {
	let h = c.mem.rd32((c.g(4) as u32).wrapping_add(0xc));
	let Some((cc, aa)) = decode_av(&nh::reader(c), h) else { return false };
	if c.mem.rd32(nh::gp_imm(c, h + 4)) != 0 {
		return false; // not the list state: leave it
	}
	let Some((page, a)) = take(Which::Av, c, AV_INPUT) else { return false };
	let (r, pc, npc) = (c.r, c.pc, c.npc);
	let j = |c: &Cpu, at: u32| jal_of(&nh::reader(c), at);
	let ok = match a {
		Act::Row(i, bit) if i < crate::modern2_audio::ROWS => {
			let get = j(c, cc + 0xc);
			let w = nh::call(c, get, &[0]);
			nh::set_list(c, w, i);
			let cur = nh::gp_imm(c, cc + 0x30);
			c.mem.wr32(cur, i); // the cursor copy the row action reads, as the handler stores it
			let row = hi_lo(&nh::reader(c), aa + 0x20, aa + 0x28).wrapping_add(12 * i);
			let f = c.mem.rd32(row.wrapping_add(4));
			if f != 0 {
				nh::call(c, f, &[bit as u32]);
			}
			f != 0
		}
		Act::Row(..) => false,
		Act::Back => {
			let (f0, f1, f2, f3) = (j(c, aa + 0x68), j(c, aa + 0x70), j(c, aa + 0x78), j(c, aa + 0x80));
			let v0 = nh::call(c, f0, &[]);
			let v0 = nh::call(c, f1, &[v0]);
			nh::call(c, f2, &[v0]);
			nh::call(c, f3, &[page]);
			true
		}
		Act::Close => {
			let flag = nh::gp_imm(c, aa + 0x98);
			if c.mem.ram.get(flag as usize).copied().unwrap_or(0) != 0 {
				false
			} else {
				let (f0, f1, f2) = (j(c, aa + 0xb4), j(c, aa + 0xbc), j(c, aa + 0xc4));
				let v0 = nh::call(c, f0, &[]);
				nh::call(c, f1, &[v0]);
				nh::call(c, f2, &[page]);
				true
			}
		}
	};
	(c.r, c.pc, c.npc) = (r, pc, npc);
	done(Which::Av, a, ok, h);
	false
}

/// Hand on the Controls input handler (a0 = the page record).
pub fn ctl_hand(c: &mut Cpu) -> bool {
	let k = c.mem.rd32((c.g(4) as u32).wrapping_add(0xc));
	let Some(rr) = decode_ctl(&nh::reader(c), k) else { return false };
	let Some((page, a)) = take(Which::Ctl, c, CTL_INPUT) else { return false };
	let (r, pc, npc) = (c.r, c.pc, c.npc);
	let j = |c: &Cpu, at: u32| jal_of(&nh::reader(c), at);
	let ok = match a {
		Act::Row(i, bit) if i < crate::modern2_ctl::ROWS => {
			let get = j(c, k + 0x40);
			let w = nh::call(c, get, &[0]);
			nh::set_list(c, w, i);
			let (f, g) = (j(c, rr + 0x20), j(c, rr + 0x34));
			nh::call(c, f, &[bit as u32]);
			if bit & 0xa040 != 0 {
				nh::call(c, g, &[page]);
			}
			true
		}
		Act::Row(..) => false,
		Act::Back | Act::Close => {
			let (f0, f1, f2) = (j(c, rr + 0x58), j(c, rr + 0x60), j(c, rr + 0x68));
			let v0 = nh::call(c, f0, &[0]);
			nh::call(c, f1, &[v0]);
			nh::call(c, f2, &[page]);
			true
		}
	};
	(c.r, c.pc, c.npc) = (r, pc, npc);
	done(Which::Ctl, a, ok, k);
	false
}

/// nm2_pause.rs `flushed`: hook both pages' input handlers of each root found.
pub fn flushed(c: &mut Cpu, roots: &[u32]) {
	for &root in roots {
		let at = input_of(Which::Av, root);
		if decode_av(&nh::reader(c), at).is_some() {
			nh::install(c, at, "rc3_nm3_av", av_hand);
		}
		let at = input_of(Which::Ctl, crate::menu_sites::origin(&c.mem.ram, root, crate::modern2_ctl::CTL_OFF));
		if decode_ctl(&nh::reader(c), at).is_some() {
			nh::install(c, at, "rc3_nm3_ctl", ctl_hand);
		}
	}
}

/// The page's own cursor (game thread), shared by A/V and Controls. Pure over its inputs; ticks through `tick`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct List {
	pub up: bool,
	pub sel: usize,
	prev: u16,
	held: u32,
}

pub const UP_B: u16 = 0x1000;
pub const DOWN_B: u16 = 0x4000;
pub const TRIANGLE: u16 = 0x10;
pub const START: u16 = 0x800;
pub const SELECT: u16 = 0x100;
pub const BITS: u16 = UP_B | DOWN_B | LEFT | RIGHT | CROSS | TRIANGLE | START | SELECT;
/// A held Left / Right steps again after this many fields, then every REPEAT_EVERY.
const REPEAT_AFTER: u32 = 15;
const REPEAT_EVERY: u32 = 4;

/// A player request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
	/// Go to the row; `confirm`: Cross on it.
	Row(usize, bool),
	/// One Left / Right step on the row (a slider drag, one per field).
	Step(usize, u16),
	Back,
}

impl List {
	/// One field: `n` rows, `retail_cur` (taken when the page comes up). Takes the page's bits out of `buttons`.
	pub fn field(&mut self, n: usize, retail_cur: usize, buttons: &mut u16, ask: Option<Ask>, pending: bool, mut tick: impl FnMut(rac_engine::ui::UiSound)) -> Option<Act> {
		use rac_engine::ui::UiSound;
		let n = n.max(1);
		if !self.up {
			*self = List { up: true, sel: retail_cur.min(n - 1), prev: *buttons, held: 0 };
		}
		let b = *buttons;
		let edge = b & !self.prev;
		self.prev = b;
		*buttons &= !BITS;
		let lr = b & (LEFT | RIGHT);
		self.held = if lr != 0 { self.held + 1 } else { 0 };
		if pending {
			return None;
		}
		let repeat = self.held > REPEAT_AFTER && (self.held - REPEAT_AFTER) % REPEAT_EVERY == 0;
		match ask {
			Some(Ask::Row(i, c)) if i < n => {
				self.go(i, &mut tick);
				return c.then(|| {
					tick(UiSound::Select);
					Act::Row(i as u32, CROSS)
				});
			}
			Some(Ask::Step(i, bit)) if i < n => {
				self.go(i, &mut tick);
				return Some(Act::Row(i as u32, bit));
			}
			Some(Ask::Back) => {
				tick(UiSound::Back);
				return Some(Act::Back);
			}
			_ => {}
		}
		if edge & DOWN_B != 0 {
			self.go((self.sel + 1) % n, &mut tick);
		} else if edge & UP_B != 0 {
			self.go((self.sel + n - 1) % n, &mut tick);
		} else if edge & CROSS != 0 {
			tick(UiSound::Select);
			return Some(Act::Row(self.sel as u32, CROSS));
		} else if edge & (LEFT | RIGHT) != 0 || (repeat && lr != 0) {
			tick(UiSound::Move);
			let bit = if lr & LEFT != 0 { LEFT } else { RIGHT };
			return Some(Act::Row(self.sel as u32, bit));
		} else if edge & TRIANGLE != 0 {
			tick(UiSound::Back);
			return Some(Act::Back);
		} else if edge & (START | SELECT) != 0 {
			tick(UiSound::Back);
			return Some(Act::Close);
		}
		None
	}

	fn go(&mut self, i: usize, tick: &mut impl FnMut(rac_engine::ui::UiSound)) {
		if i != self.sel {
			self.sel = i;
			tick(rac_engine::ui::UiSound::Move);
		}
	}
}

#[cfg(test)]
#[path = "nm3_av_tests.rs"]
mod tests;
