//! [PC] [b36 NM4] The NATIVE pause Weapons / Gadgets / Items grids and the Quick Select page's Back / Close
//! modern2_grid.rs keeps its own cursor and plays one tick per move; the grid's pad bits never reach
//! retail. A move / pick / back / tab is done by a hand from inside the page's own retail INPUT handler exactly as its branches do it:
//! the cursor words its Up / Down / Left / Right branches store (minus their sound), its Cross branch's own calls, its Triangle /
//! Start / L2 / R2 branches' calls. No pad pulses, no outside RAM writes.
//!
//! Facts [C]:
//! page record {+4 page handler, +8, +0xc INPUT handler}; Weapons W = root + 0x55d8 + 0x18e0 (0x4863d8), Gadgets G = root + 0x7638 +
//! 0xdd8 (0x487930), Items I = root + 0xcf80 + 0x10e8 (0x48d588), Quick Q = root + 0x8d28 + 0x1ad8 (0x489d20). Pad edge = +0x1c4.
//! - W: Start (andi 0x800 @+0x5c): jal(+0x68)() then the tail jal(+0x1dc)(v0); jal(+0x1e4)(page). Triangle (@+0x64): jal(+0x8c)(),
//!   tail. Up / Down: y = (y + 1) % 2 (y = [gp+imm(+0xc4)]), dirty byte [gp+imm(+0xcc)] = 1; Left / Right: x = (x -+ 1) mod 10
//!   (x = [gp+imm(+0x104)]), dirty = 1. Cross (@+0x120): item = jal(+0x160)(x, y); if owned byte [hi/lo(+0x168, +0x16c) + item]:
//!   jal(+0x198)(item) (else retail's error sound only). L2 (@+0x158): jal(+0x1d4)(), tail. R2 (@+0x1f4): jal(+0x20c)();
//!   jal(+0x214)(v0); jal(+0x21c)(page). The redraw after the branches recolours by cur vs prev words and refills texts on dirty.
//! - G: Start (@+0x64) jal(+0x70), Triangle (@+0x6c) jal(+0x94), tail jal(+0x324) / jal(+0x32c). x [gp+imm(+0xbc)], y [gp+imm(+0xc8)];
//!   a move ends with jal(+0x1f8)(lui(+0x1ec) | ori(+0x1f4), lui(+0x1f0) | ori(+0x1fc)). Cross (@+0x208): item = jal(+0x218)(x, y);
//!   ok = owned[hi/lo(+0x224, +0x228) + item] && item not in 2..=3, or item in 2..=3 && half [hi/lo(+0x258, +0x25c)] == 0; if ok:
//!   rec = hi/lo(+0x294, +0x29c) + 0xf0 * byte [hi/lo(+0x290, +0x298) + item]; if [rec + 8] == 1 && jal(+0x2c0)(1) == item:
//!   jal(+0x2d0)(imm(+0x2d4)) else jal(+0x2e0)(item). L2 (@+0x210) jal(+0x31c), tail; R2 (@+0x33c) jal(+0x358), +0x360, +0x368.
//! - I: cursor i (0..9, 5 x 2) = [gp+imm(+0x2c)] (read once at entry into s1: a move made before the handler is not recoloured by it,
//!   so the hand un-highlights the old plate itself as the handler does: jal(+0x1dc)(old + imm(+0x1d8), lui(+0x1d4) | ori(+0x1e0)).
//!   Start (@+0x24) jal(+0x30), Triangle (@+0x40) jal(+0x58), tail jal(+0x184) / jal(+0x18c); no Cross branch. L2 (@+0x164)
//!   jal(+0x17c), tail; R2 (@+0x16c) jal(+0x1b0)(0), jal(+0x1b8)(v0), jal(+0x1c0)(page).
//! - Q: Start / Select (andi 0x900 @+0xfc): jal(+0x108)(), jal(+0x110)(v0), jal(+0x118)(page); Triangle (@+0x104): jal(+0x13c)(),
//!   jal(+0x144)(v0), jal(+0x14c)(page). [?] its cursor / ring moves live in sub-functions (0x4895e8.., not decoded yet: retail keeps
//!   the player's own direction / Cross presses there).
use crate::nm3_hand::{self as nh, hi_lo, jal_of, shape_at, JAL};
use ee_oracle::cpu::Cpu;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
	Weapons,
	Gadgets,
	Items,
	Quick,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
	/// The cursor on (x, y) (Items: x = index, y = 0), as the direction branches store it.
	Cell(u32, u32),
	/// Cell, then the Cross branch.
	Pick(u32, u32),
	Back,
	Close,
	Prev,
	Next,
}

/// Page handler offset from the root handler, INPUT handler offset from the page handler.
pub fn offsets(k: Kind) -> (u32, u32) {
	match k {
		Kind::Weapons => (0x55d8, 0x18e0),
		Kind::Gadgets => (0x7638, 0xdd8),
		Kind::Items => (0xcf80, 0x10e8),
		Kind::Quick => (0x8d28, 0x1ad8),
	}
}

const ANDI: u32 = 0x3082_0000;
const W_SHAPE: [(u32, u32); 21] = [
	(0x5c, 0x3083_0000),
	(0x64, ANDI),
	(0x68, JAL),
	(0x8c, JAL),
	(0x9c, ANDI),
	(0xc4, 0x8f83_0000),
	(0xcc, 0xa382_0000),
	(0x104, 0x8f83_0000),
	(0x120, ANDI),
	(0x158, ANDI),
	(0x160, JAL),
	(0x168, 0x3c03_0000),
	(0x16c, 0x2463_0000),
	(0x198, JAL),
	(0x1d4, JAL),
	(0x1dc, JAL),
	(0x1e4, JAL),
	(0x1f4, ANDI),
	(0x20c, JAL),
	(0x214, JAL),
	(0x21c, JAL),
];
const W_MASKS: [(u32, u32); 6] = [(0x5c, 0x800), (0x64, 0x10), (0x9c, 0x1000), (0x120, 0x40), (0x158, 1), (0x1f4, 2)];
const G_SHAPE: [(u32, u32); 33] = [
	(0x64, 0x3083_0000),
	(0x6c, ANDI),
	(0x70, JAL),
	(0x94, JAL),
	(0xbc, 0x8f83_0000),
	(0xc8, 0x8f83_0000),
	(0x1ec, 0x3c04_0000),
	(0x1f0, 0x3c05_0000),
	(0x1f4, 0x3484_0000),
	(0x1f8, JAL),
	(0x1fc, 0x34a5_0000),
	(0x208, ANDI),
	(0x210, ANDI),
	(0x218, JAL),
	(0x224, 0x3c02_0000),
	(0x228, 0x2442_0000),
	(0x258, 0x3c02_0000),
	(0x25c, 0x8443_0000),
	(0x290, 0x3c02_0000),
	(0x294, 0x3c04_0000),
	(0x298, 0x2442_0000),
	(0x29c, 0x2484_0000),
	(0x2c0, JAL),
	(0x2d0, JAL),
	(0x2d4, 0x2404_0000),
	(0x2e0, JAL),
	(0x31c, JAL),
	(0x324, JAL),
	(0x32c, JAL),
	(0x33c, ANDI),
	(0x358, JAL),
	(0x360, JAL),
	(0x368, JAL),
];
const G_MASKS: [(u32, u32); 5] = [(0x64, 0x800), (0x6c, 0x10), (0x208, 0x40), (0x210, 1), (0x33c, 2)];
const I_SHAPE: [(u32, u32); 17] = [
	(0x24, 0x3083_0000),
	(0x2c, 0x8f91_0000),
	(0x30, JAL),
	(0x40, ANDI),
	(0x58, JAL),
	(0x164, ANDI),
	(0x16c, ANDI),
	(0x17c, JAL),
	(0x184, JAL),
	(0x18c, JAL),
	(0x1b0, JAL),
	(0x1b8, JAL),
	(0x1c0, JAL),
	(0x1d4, 0x3c05_0000),
	(0x1d8, 0x2624_0000),
	(0x1dc, JAL),
	(0x1e0, 0x34a5_0000),
];
const I_MASKS: [(u32, u32); 4] = [(0x24, 0x800), (0x40, 0x10), (0x164, 1), (0x16c, 2)];
const Q_SHAPE: [(u32, u32); 8] = [(0xfc, 0x3043_0000), (0x104, 0x3042_0000), (0x108, JAL), (0x110, JAL), (0x118, JAL), (0x13c, JAL), (0x144, JAL), (0x14c, JAL)];

/// Branch offsets per kind: (close jal, back jal, tail jal, prev jal, next jal).
fn branches(k: Kind) -> (u32, u32, u32, u32, u32) {
	match k {
		Kind::Weapons => (0x68, 0x8c, 0x1dc, 0x1d4, 0x20c),
		Kind::Gadgets => (0x70, 0x94, 0x324, 0x31c, 0x358),
		Kind::Items => (0x30, 0x58, 0x184, 0x17c, 0x1b0),
		Kind::Quick => (0x108, 0x13c, 0, 0, 0),
	}
}

/// The input handler `h` of kind `k` has its shape (andi masks too). Pure over a reader.
pub fn shape_ok(rd: &impl Fn(u32) -> u32, k: Kind, h: u32) -> bool {
	let masks: &[(u32, u32)] = match k {
		Kind::Weapons => &W_MASKS,
		Kind::Gadgets => &G_MASKS,
		Kind::Items => &I_MASKS,
		Kind::Quick => &[(0xfc, 0x900), (0x104, 0x10)],
	};
	let shape: &[(u32, u32)] = match k {
		Kind::Weapons => &W_SHAPE,
		Kind::Gadgets => &G_SHAPE,
		Kind::Items => &I_SHAPE,
		Kind::Quick => &Q_SHAPE,
	};
	shape_at(rd, h, shape) && masks.iter().all(|&(o, m)| rd(h + o) & 0xffff == m)
}

/// The INPUT handler of kind `k` under the root handler `root_h` (0: none).
pub fn input_of(k: Kind, root_h: u32) -> u32 {
	let (p, i) = offsets(k);
	if root_h == 0 {
		0
	} else {
		root_h + p + i
	}
}

/// Retail's grid size (cols, cells of row 0, cells of row 1).
pub fn dims(k: Kind) -> (u32, u32, u32) {
	match k {
		Kind::Weapons => (10, 10, 10),
		Kind::Gadgets => (5, 5, 4),
		Kind::Items => (5, 5, 5),
		Kind::Quick => (5, 5, 5),
	}
}

/// The cell a direction (pad bit) leads to from (x, y), wrapping inside the row like retail. Pure.
pub fn step(k: Kind, (x, y): (u32, u32), dir: u16) -> (u32, u32) {
	let (_, r0, r1) = dims(k);
	let len = |y: u32| if y == 0 { r0 } else { r1 };
	match dir {
		0x1000 | 0x4000 => {
			let ny = 1 - y.min(1);
			(x.min(len(ny) - 1), ny)
		}
		0x8000 => ((x + len(y) - 1) % len(y), y),
		0x2000 => ((x + 1) % len(y), y),
		_ => (x, y),
	}
}

static UP: AtomicBool = AtomicBool::new(false);
static PENDING: Mutex<Option<(Kind, Act)>> = Mutex::new(None);
/// Per kind: (x word << 32 | y word) of the cursor (Items: index word, y 0), decoded from the handler at its install.
static CURSOR: [AtomicU64; 4] = [AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0)];

fn lock<T>(m: &'static Mutex<T>) -> std::sync::MutexGuard<'static, T> {
	m.lock().unwrap_or_else(|e| e.into_inner())
}

fn ix(k: Kind) -> usize {
	k as usize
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


/// [b37 NM5] Weapons: retail's own cell -> item lookup L = jal(W+0x160) is `item = [tab + stride * (x * 2 + y)]`
/// (table, stride) decoded at
/// install so the modern page draws each plate with the weapon Cross on that cell equips.
static WTAB: AtomicU64 = AtomicU64::new(0);
const WL_SHAPE: [(u32, u32); 5] = [(0, 0x0004_0000), (4, 0x2403_0000), (0xc, 0x3c02_0000), (0x10, 0x0083_0000), (0x14, 0x2442_0000)];

/// (table, stride) of the Weapons lookup `l` when it has its shape. Pure over a reader.
pub fn weapons_lookup(rd: &impl Fn(u32) -> u32, l: u32) -> Option<(u32, u32)> {
	(shape_at(rd, l, &WL_SHAPE) && rd(l) == 0x0004_2040 && rd(l + 0x10) == 0x0083_2018)
		.then(|| (hi_lo(rd, l + 0xc, l + 0x14), rd(l + 4) & 0xffff))
}

/// The decoded Weapons table (None: not hooked / not decoded).
pub fn weapons_table() -> Option<(u32, u32)> {
	let v = WTAB.load(Ordering::Relaxed);
	(v != 0).then(|| ((v >> 32) as u32, v as u32))
}

/// The item retail's Weapons cell (x, y) holds (0..=0xff), read through the decoded table.
pub fn weapons_item(ram: &[u8], x: u32, y: u32) -> Option<u32> {
	let (t, s) = weapons_table()?;
	crate::pause_root::rd(ram, t.wrapping_add(s.wrapping_mul(x * 2 + y))).filter(|&v| v < 0x100)
}

/// The cursor words' addresses of kind `k` (x, y; 0 = not decoded yet).
pub fn cursor_words(k: Kind) -> (u32, u32) {
	let v = CURSOR[ix(k)].load(Ordering::Relaxed);
	((v >> 32) as u32, v as u32)
}

/// The retail cursor of kind `k` read from RAM (None: not decoded).
pub fn cursor(ram: &[u8], k: Kind) -> Option<(u32, u32)> {
	let (xa, ya) = cursor_words(k);
	if xa == 0 {
		return None;
	}
	let x = crate::pause_root::rd(ram, xa)?;
	let y = if ya == 0 { 0 } else { crate::pause_root::rd(ram, ya)? };
	if k == Kind::Items {
		return (x < 10).then_some((x % 5, x / 5));
	}
	let (c, _, _) = dims(k);
	(x < c && y < 2).then_some((x, y))
}

fn gimm(c: &Cpu, h: u32, o: u32) -> u32 {
	nh::gp_imm(c, h + o)
}

fn ori(rd: &impl Fn(u32) -> u32, lui: u32, ori: u32) -> u32 {
	((rd(lui) & 0xffff) << 16) | (rd(ori) & 0xffff)
}

/// The cursor words set as the direction branches store them (and what they do right after).
fn set_cell(c: &mut Cpu, k: Kind, h: u32, x: u32, y: u32) {
	match k {
		Kind::Weapons => {
			let (xa, ya, da) = (gimm(c, h, 0x104), gimm(c, h, 0xc4), gimm(c, h, 0xcc));
			if x < 10 && y < 2 {
				c.mem.wr32(xa, x);
				c.mem.wr32(ya, y);
				c.mem.wr8(da, 1);
			}
		}
		Kind::Gadgets => {
			let (xa, ya) = (gimm(c, h, 0xbc), gimm(c, h, 0xc8));
			if y < 2 && x < if y == 0 { 5 } else { 4 } {
				c.mem.wr32(xa, x);
				c.mem.wr32(ya, y);
				let (a0, a1, f) = {
					let rd = nh::reader(c);
					(ori(&rd, h + 0x1ec, h + 0x1f4), ori(&rd, h + 0x1f0, h + 0x1fc), jal_of(&rd, h + 0x1f8))
				};
				nh::call(c, f, &[a0, a1]);
			}
		}
		Kind::Items => {
			let a = gimm(c, h, 0x2c);
			let i = y * 5 + x;
			let old = c.mem.rd32(a);
			if i < 10 && old != i {
				c.mem.wr32(a, i);
				let (off, a1, f) = {
					let rd = nh::reader(c);
					(crate::nm2_pause::imm(rd(h + 0x1d8)), ori(&rd, h + 0x1d4, h + 0x1e0), jal_of(&rd, h + 0x1dc))
				};
				if old < 10 {
					nh::call(c, f, &[old.wrapping_add(off), a1]);
				}
			}
		}
		Kind::Quick => {}
	}
}

/// The Cross branch on the current cell. False = refused (nothing owned there).
fn cross(c: &mut Cpu, k: Kind, h: u32) -> bool {
	let rdb = |c: &Cpu, a: u32| c.mem.ram.get(a as usize & 0x1ff_ffff).copied().unwrap_or(0);
	match k {
		Kind::Weapons => {
			let (x, y) = (c.mem.rd32(gimm(c, h, 0x104)), c.mem.rd32(gimm(c, h, 0xc4)));
			let (fi, fe, own) = {
				let rd = nh::reader(c);
				(jal_of(&rd, h + 0x160), jal_of(&rd, h + 0x198), hi_lo(&rd, h + 0x168, h + 0x16c))
			};
			let item = nh::call(c, fi, &[x, y]);
			if rdb(c, own.wrapping_add(item)) == 0 {
				return false;
			}
			let item = nh::call(c, fi, &[x, y]);
			nh::call(c, fe, &[item]);
			true
		}
		Kind::Gadgets => {
			let (x, y) = (c.mem.rd32(gimm(c, h, 0xbc)), c.mem.rd32(gimm(c, h, 0xc8)));
			let (fi, own, half, slot, recs, fq, q, fe) = {
				let rd = nh::reader(c);
				(
				jal_of(&rd, h + 0x218),
				hi_lo(&rd, h + 0x224, h + 0x228),
				hi_lo(&rd, h + 0x258, h + 0x25c),
				hi_lo(&rd, h + 0x290, h + 0x298),
				hi_lo(&rd, h + 0x294, h + 0x29c),
				jal_of(&rd, h + 0x2c0),
				crate::nm2_pause::imm(rd(h + 0x2d4)),
				jal_of(&rd, h + 0x2e0),
				)
			};
			let item = nh::call(c, fi, &[x, y]);
			let special = item.wrapping_sub(2) < 2;
			let a1 = rdb(c, own.wrapping_add(item)) != 0 && !special;
			let v1 = special && c.mem.rd32(half & !3) >> ((half & 2) * 8) & 0xffff == 0;
			if !(a1 || v1) {
				return false;
			}
			let rec = recs.wrapping_add(0xf0 * u32::from(rdb(c, slot.wrapping_add(item))));
			let alt = c.mem.rd32(rec.wrapping_add(8)) == 1 && nh::call(c, fq, &[1]) == item;
			nh::call(c, fe, &[if alt { q } else { item }]);
			true
		}
		Kind::Items | Kind::Quick => false,
	}
}

/// Hand on a grid page's INPUT handler (a0 = the page record).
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
	let Some((pk, a)) = *lock(&PENDING) else { return false };
	if pk != k {
		return false;
	}
	lock(&PENDING).take();
	let (r, pc, npc) = (c.r, c.pc, c.npc);
	let (fclose, fback, tail, fprev, fnext) = branches(k);
	let j = |c: &Cpu, o: u32| jal_of(&nh::reader(c), h + o);
	let tail2 = |c: &mut Cpu, v0: u32, o: u32| {
		let (f0, f1) = (j(c, o), j(c, o + 8));
		nh::call(c, f0, &[v0]);
		nh::call(c, f1, &[page]);
	};
	let ok = match a {
		Act::Cell(x, y) => {
			set_cell(c, k, h, x, y);
			true
		}
		Act::Pick(x, y) => {
			set_cell(c, k, h, x, y);
			cross(c, k, h)
		}
		Act::Back | Act::Close => {
			let f = j(c, if a == Act::Back { fback } else { fclose });
			let v0 = nh::call(c, f, &[]);
			tail2(c, v0, if k == Kind::Quick { if a == Act::Back { 0x144 } else { 0x110 } } else { tail });
			true
		}
		Act::Prev if k != Kind::Quick => {
			let f = j(c, fprev);
			let v0 = nh::call(c, f, &[]);
			tail2(c, v0, tail);
			true
		}
		Act::Next if k != Kind::Quick => {
			let f = j(c, fnext);
			let v0 = nh::call(c, f, &[0]);
			tail2(c, v0, fnext + 8);
			true
		}
		Act::Prev | Act::Next => false,
	};
	(c.r, c.pc, c.npc) = (r, pc, npc);
	if nh::log_on() {
		eprintln!("rac3: nm4: native {k:?} {a:?} {} (handler {h:08x})", if ok { "called the game's function" } else { "refused" });
	}
	false
}

fn hand_w(c: &mut Cpu) -> bool {
	hand_k(c, Kind::Weapons)
}
fn hand_g(c: &mut Cpu) -> bool {
	hand_k(c, Kind::Gadgets)
}
fn hand_i(c: &mut Cpu) -> bool {
	hand_k(c, Kind::Items)
}
#[allow(dead_code)]
fn hand_q(c: &mut Cpu) -> bool {
	hand_k(c, Kind::Quick)
}

/// nm2_pause.rs `flushed`: hook the grid input handlers of each root found and decode their cursor words.
pub fn flushed(c: &mut Cpu, roots: &[u32]) {
	// [b37 NM5] Quick Select's Q carries the nm5_qs hand (the whole page); hand_q stays for reference / tests only.
	let set: [(Kind, &'static str, fn(&mut Cpu) -> bool); 3] =
		[(Kind::Weapons, "rc3_nm4_wp", hand_w), (Kind::Gadgets, "rc3_nm4_gd", hand_g), (Kind::Items, "rc3_nm4_it", hand_i)];
	for &root in roots {
		for (k, name, f) in set {
			let at = input_of(k, root);
			if !shape_ok(&nh::reader(c), k, at) {
				continue;
			}
			let (xo, yo) = match k {
				Kind::Weapons => (0x104, 0xc4),
				Kind::Gadgets => (0xbc, 0xc8),
				Kind::Items => (0x2c, 0),
				Kind::Quick => (0, 0),
			};
			if xo != 0 {
				let (xa, ya) = (gimm(c, at, xo), if yo == 0 { 0 } else { gimm(c, at, yo) });
				CURSOR[ix(k)].store(u64::from(xa) << 32 | u64::from(ya), Ordering::Relaxed);
			}
			if k == Kind::Weapons {
				let l = jal_of(&nh::reader(c), at + 0x160);
				if let Some((t, st)) = weapons_lookup(&nh::reader(c), l) {
					WTAB.store(u64::from(t) << 32 | u64::from(st), Ordering::Relaxed);
				}
			}
			nh::install(c, at, name, f);
		}
	}
}

#[cfg(test)]
#[path = "nm4_grid_tests.rs"]
mod tests;
