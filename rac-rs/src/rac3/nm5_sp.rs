//! [PC] [b37 NM5] The NATIVE read-only pause sub pages Moves, Skill Points, Cinematics, Movies, Cheats and Help Log (standing rule
//! "everything native"). modern2_sp.rs keeps its own cursor and plays one tick per move; the page's pad bits never reach retail (except
//! the presses a page's own code is not decoded for, see `pass`). A move / back is done by a hand from inside the page's own retail INPUT
//! handler: the shared list widget's cursor (getter jal(h+g)(0), `nm3_hand::set_list`; the handler's own refresh then runs as after a
//! retail Up / Down) and the page's own Back branch. No pad pulses, no outside RAM writes.
//!
//! Facts [C]:
//! every page's INPUT handler (page handler + 0x228 Moves / + 0x548 Skills / + 0x228 Cinema / + 0x2c8 Movies / + 0x690 Cheats / + 0x30
//! Log) starts with `jal G; move a0,zero` (G = the shared widget getter 0x46ed18) then `jal MV` (the shared widget mover 0x46f7b0, a1 =
//! pad). Its Back branch is, in the handler or one of its direct callees: `andi mask` (mask & 0x10), ..., `jal F; ..; jal T1; move a0,v0;
//! jal T2` with T1 / T2 = the page-switch pair every pause page's Back ends with (Quick Select's Q+0x110 / +0x118: 0x4e7d80, 0x4e66c8):
//! Moves F 0x477830 mask 0x910, Skills 0x468f78 / 0x10, Cinema 0x468f78 / 0x910, Movies 0x471c58 / 0x910, Log 0x477830 / 0x910,
//! Cheats 0x468f78 / 0x10 (its andi sits 0xc0 before the jal, after the inline Cross toggle). Picks (Cinematics / Movies play,
//! Cheats toggle) are not decoded [?]: Cross stays the player's own press there.
use crate::nm3_hand::{self as nh, jal_of};
use ee_oracle::cpu::Cpu;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

pub use crate::modern2_sp::Kind;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
	/// The widget cursor on absolute row i.
	Cursor(u32),
	Back,
}

/// Decoded handler: the getter jal's offset, the Back function and its pad mask (F 0: none found).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Sp {
	pub getter_at: u32,
	pub back_f: u32,
	pub back_mask: u32,
}

/// INPUT handler offset from the page handler (Skins: none).
pub fn input_off(k: Kind) -> Option<u32> {
	match k {
		Kind::Moves => Some(0x228),
		Kind::Skills => Some(0x548),
		Kind::Cinema => Some(0x228),
		Kind::Movies => Some(0x2c8),
		Kind::Cheats => Some(0x690),
		Kind::Log => Some(0x30),
		Kind::Skins => None,
	}
}

pub fn input_of(k: Kind, root_h: u32) -> u32 {
	match input_off(k) {
		Some(o) if root_h != 0 => root_h + k.offset() + o,
		_ => 0,
	}
}

fn is_jal(w: u32) -> bool {
	w >> 26 == 3
}

const RET: u32 = 0x03e0_0008;
const MOVE_A0_V0: u32 = 0x0040_202d;
const MOVE_A0_ZERO: u32 = 0x0000_202d;

/// The Back branch inside the function at `f` (scan to its first `jr ra`). Pure over a reader.
fn back_in(rd: &impl Fn(u32) -> u32, f: u32, t1: u32, t2: u32) -> Option<(u32, u32)> {
	for a in (f..f + 0x200).step_by(4) {
		if is_jal(rd(a)) && jal_of(rd, a + 8) == t1 && is_jal(rd(a + 8)) && rd(a + 0xc) == MOVE_A0_V0 && is_jal(rd(a + 0x10)) && jal_of(rd, a + 0x10) == t2 {
			let mask = (1..=0x40u32).map(|k| rd(a.wrapping_sub(4 * k))).find(|&x| x >> 26 == 0xc && x & 0x10 != 0)?;
			return Some((jal_of(rd, a), mask & 0xffff));
		}
		if rd(a) == RET {
			return None;
		}
	}
	None
}

/// Decodes a sub page's INPUT handler `h` (t1 / t2 = the page-switch pair). None: not this shape (no getter / mover). Pure.
pub fn decode(rd: &impl Fn(u32) -> u32, h: u32, t1: u32, t2: u32) -> Option<Sp> {
	if h == 0 || t1 == 0 || t2 == 0 {
		return None;
	}
	let g = (h..h + 0x40).step_by(4).find(|&a| is_jal(rd(a)) && rd(a + 4) == MOVE_A0_ZERO)?;
	let mv = (g + 8..g + 0x24).step_by(4).find(|&a| is_jal(rd(a)))?;
	let (gt, mvt) = (jal_of(rd, g), jal_of(rd, mv));
	let mut back = back_in(rd, h, t1, t2);
	if back.is_none() {
		for a in (h..h + 0x100).step_by(4) {
			if rd(a) == RET {
				break;
			}
			if !is_jal(rd(a)) || a == g || a == mv {
				continue;
			}
			let t = jal_of(rd, a);
			if [t1, t2, gt, mvt].contains(&t) {
				continue;
			}
			back = back_in(rd, t, t1, t2);
			if back.is_some() {
				break;
			}
		}
	}
	let (back_f, back_mask) = back.unwrap_or((0, 0));
	Some(Sp { getter_at: g - h, back_f, back_mask })
}

/// The pad bits that stay the player's own presses to retail on page `k` (what is not decoded). Pure.
pub fn pass(k: Kind, sp: &Sp) -> u16 {
	let mut p = 0u16;
	if matches!(k, Kind::Cinema | Kind::Movies | Kind::Cheats) {
		p |= 0x40;
	}
	if sp.back_f == 0 {
		p |= 0x910;
	}
	p
}

static HANDS: Mutex<Vec<(u32, Sp)>> = Mutex::new(Vec::new());
static PENDING: Mutex<Option<(u32, Act)>> = Mutex::new(None);
static UP: AtomicU32 = AtomicU32::new(0);
static WIDGET: AtomicU32 = AtomicU32::new(0);
static PAIR: Mutex<(u32, u32)> = Mutex::new((0, 0));

fn lock<T>(m: &'static Mutex<T>) -> std::sync::MutexGuard<'static, T> {
	m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The decoded handler at `h` when it carries the hand.
pub fn hooked(h: u32) -> Option<Sp> {
	if !nh::hooked(h) {
		return None;
	}
	lock(&HANDS).iter().find(|e| e.0 == h).map(|e| e.1)
}

/// The handler `h` whose page is up natively (0: none).
pub fn set_up(h: u32) {
	if UP.swap(h, Ordering::Relaxed) != h {
		lock(&PENDING).take();
		WIDGET.store(0, Ordering::Relaxed);
	}
}

pub fn queue(h: u32, a: Act) {
	*lock(&PENDING) = Some((h, a));
	if nh::log_on() {
		eprintln!("rac3: nm5: queued sub page {h:08x} {a:?}");
	}
}

/// The shared widget the up page's getter returned (0: not seen yet); the absolute row = [w + 4] + [w + 8].
pub fn widget() -> u32 {
	WIDGET.load(Ordering::Relaxed)
}

fn hand(c: &mut Cpu) -> bool {
	let up = UP.load(Ordering::Relaxed);
	if up == 0 {
		return false;
	}
	let page = c.g(4) as u32;
	let h = nh::reader(c)(page.wrapping_add(0xc));
	if h != up {
		return false;
	}
	let Some(sp) = lock(&HANDS).iter().find(|e| e.0 == h).map(|e| e.1) else { return false };
	let (r, pc, npc) = (c.r, c.pc, c.npc);
	let g = jal_of(&nh::reader(c), h + sp.getter_at);
	let w = nh::call(c, g, &[0]);
	WIDGET.store(w, Ordering::Relaxed);
	let a = lock(&PENDING).take().filter(|(ph, _)| *ph == h).map(|e| e.1);
	match a {
		Some(Act::Cursor(i)) => nh::set_list(c, w, i),
		Some(Act::Back) if sp.back_f != 0 => {
			let (t1, t2) = *lock(&PAIR);
			let v0 = nh::call(c, sp.back_f, &[page]);
			nh::call(c, t1, &[v0]);
			nh::call(c, t2, &[page]);
		}
		_ => {}
	}
	(c.r, c.pc, c.npc) = (r, pc, npc);
	if let (Some(a), true) = (a, nh::log_on()) {
		eprintln!("rac3: nm5: native sub page {a:?} called the game's function (handler {h:08x})");
	}
	false
}

/// nm2_pause.rs `flushed`: hook the sub pages' input handlers of each root (after nm5_qs: the page-switch pair comes from Q).
pub fn flushed(c: &mut Cpu, roots: &[u32]) {
	for &root in roots {
		let q = crate::nm5_qs::input_of(root);
		let (t1, t2) = {
			let rd = nh::reader(c);
			if crate::nm5_qs::words_of(q).is_none() {
				continue; // Q decoded (nm5_qs::flushed runs first): its page-switch pair is valid
			}
			(jal_of(&rd, q + 0x110), jal_of(&rd, q + 0x118))
		};
		*lock(&PAIR) = (t1, t2);
		for k in crate::modern2_sp::ALL {
			let h = input_of(k, crate::menu_sites::origin(&c.mem.ram, root, k.offset()));
			if h == 0 || nh::known(c, h) && hooked(h).is_some() {
				continue; // decode once per code image
			}
			let Some(sp) = decode(&nh::reader(c), h, t1, t2) else { continue };
			{
				let mut v = lock(&HANDS);
				v.retain(|e| e.0 != h);
				v.push((h, sp));
			}
			nh::install(c, h, "rc3_nm5_sp", hand);
			if nh::log_on() {
				eprintln!("rac3: nm5: sub page {k:?} handler {h:08x} {sp:x?}");
			}
		}
	}
}

#[cfg(test)]
#[path = "nm5_sp_tests.rs"]
mod tests;
