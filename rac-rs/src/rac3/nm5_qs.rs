//! [PC] [b37 NM5] The NATIVE pause Quick Select page. The page keeps its own
//! cursor and plays one tick per move; none of its pad bits reach retail. A move / slot step / ring toggle / assignment / page change is
//! done by a hand from inside the page's own retail INPUT handler Q exactly as Q's sub-functions do it (their sound calls left out).
//! No pad pulses, no outside RAM writes.
//!
//! Facts [C]:
//! Q = root + 0x8d28 + 0x1ad8 (0x460428). Q first recolours the cell named by its "previous" words when they differ from the cursor
//! words (x, y, grid) and copies them, then: Start / Select (andi 0x900 @+0xfc) jal(+0x108)(), jal(+0x110)(v0), jal(+0x118)(page);
//! Triangle (@+0x104) jal(+0x13c)(), jal(+0x144)(v0), jal(+0x14c)(page); then E = jal(+0x154) and D = jal(+0x15c) every field.
//! - E (0x45fcf0), pad edge word +0x1c4: L1 (andi 4 @+0x14) slot -= 1; R1 (andi 8 @+0x3c) slot += 1 (slot = [gp+imm(+0x2c)]);
//!   Cross (andi 0x40 @+0x44) A = jal(+0x78); Square (andi 0x80 @+0x88) ring sel = 1 - sel (sel = [gp+imm(+0xa0)]); L2 (andi 1 @+0x90)
//!   v0 = jal(+0xcc)(); jal(+0xd4)(v0); v0 = jal(+0xdc)(); jal(+0xe4)(v0); R2 (andi 2 @+0xf4) the same with +0x108 / +0x110 / +0x118 /
//!   +0x120. Each branch first plays its sound (jal 0x481460(3 or 4, 0, 0)). Its tail, every field: slot < 0 -> 7, slot > 7 -> 0.
//! - A (0x45fc00): item = L(grid [gp+imm(+8)], x [gp+imm(+4)], y [gp+imm(+0xc)]) (L = jal(+0x14)); if item != 0 and owned byte
//!   0x142ca0 + item: every ring word equal to item -> 0, ring[slot] = item, slot += 1. Ring = gp + imm(+0x58) (sel 0) or
//!   gp + imm(+0xa4) (sel 1), 8 words each: the page's working copy, copied to the player's rings 0x1d4c60 when the page is left.
//! - L (0x45e680): grid 0 (5 x 4) item = [hi/lo(+0x1c, +0x24) + 4 * (x * 4 + y)]; grid 1 (4 x 2) item = [gp + imm(+0x38) + 4 * (x * 2 + y)].
//! - D (0x460370): grid 0 -> M0 = jal(+0x24), grid 1 -> M1 = jal(+0x34). M0: Up y = (y + 3) % 4, Down (y + 1) % 4, Left x - 1, at -1:
//!   y < 2 -> x = 4 else (grid 1, x 3, y - 2); Right x + 1, at 5: x = 0 and y >= 2 -> (grid 1, y - 2). M1: Up / Down y wraps in 0..1,
//!   Left x - 1, at -1 -> (grid 0, x 4, y + 2); Right x + 1, at 4 -> (grid 0, x 0, y + 2). A move ends with 0x4e76f0 calls (M0 two:
//!   lui/ori pairs at +0xd0..+0xf4; M1 one at +0xb8..+0xc8).
use crate::nm3_hand::{self as nh, hi_lo, jal_of, shape_at, JAL};
use ee_oracle::cpu::Cpu;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;

/// Page handler offset from the root handler, INPUT handler offset from the page handler.
pub const OFFSETS: (u32, u32) = (0x8d28, 0x1ad8);
/// Cells of grid 0 (5 x 4) then grid 1 (4 x 2): the modern page's plate index.
pub const CELLS: usize = 28;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
	/// The cursor on (grid, x, y), as the direction branches store it.
	Cell(u32, u32, u32),
	/// Cell, then the Cross branch (assign the cell's item to the ring slot).
	Pick(u32, u32, u32),
	/// The ring slot word (L1 / R1), already wrapped.
	Slot(u32),
	/// Square: the other ring.
	Ring,
	Back,
	Close,
	Prev,
	Next,
}

const ANDI_A0: u32 = 0x3082_0000;
const Q_SHAPE: [(u32, u32); 10] =
	[(0xfc, 0x3043_0000), (0x104, 0x3042_0000), (0x108, JAL), (0x110, JAL), (0x118, JAL), (0x13c, JAL), (0x144, JAL), (0x14c, JAL), (0x154, JAL), (0x15c, JAL)];
const Q_MASKS: [(u32, u32); 2] = [(0xfc, 0x900), (0x104, 0x10)];
const E_SHAPE: [(u32, u32); 17] = [
	(0x14, 0x3083_0000),
	(0x2c, 0x8f83_0000),
	(0x3c, ANDI_A0),
	(0x44, ANDI_A0),
	(0x78, JAL),
	(0x88, ANDI_A0),
	(0x90, ANDI_A0),
	(0xa0, 0x8f83_0000),
	(0xcc, JAL),
	(0xd4, JAL),
	(0xdc, JAL),
	(0xe4, JAL),
	(0xf4, ANDI_A0),
	(0x108, JAL),
	(0x110, JAL),
	(0x118, JAL),
	(0x120, JAL),
];
const E_MASKS: [(u32, u32); 6] = [(0x14, 4), (0x3c, 8), (0x44, 0x40), (0x88, 0x80), (0x90, 1), (0xf4, 2)];
const A_SHAPE: [(u32, u32); 7] = [(0x4, 0x8f85_0000), (0x8, 0x8f84_0000), (0xc, 0x8f86_0000), (0x14, JAL), (0x1c, 0x8f83_0000), (0x58, 0x2786_0000), (0xa4, 0x2786_0000)];
const L_SHAPE: [(u32, u32); 3] = [(0x1c, 0x3c02_0000), (0x24, 0x2442_0000), (0x38, 0x2784_0000)];
const D_SHAPE: [(u32, u32); 2] = [(0x24, JAL), (0x34, JAL)];
const M0_SHAPE: [(u32, u32); 10] = [
	(0xd0, 0x3c04_0000),
	(0xd4, 0x3c05_0000),
	(0xd8, 0x3484_0000),
	(0xdc, JAL),
	(0xe0, 0x34a5_0000),
	(0xe4, 0x3c04_0000),
	(0xe8, 0x3c05_0000),
	(0xec, 0x3484_0000),
	(0xf0, JAL),
	(0xf4, 0x34a5_0000),
];
const M1_SHAPE: [(u32, u32); 5] = [(0xb8, 0x3c04_0000), (0xbc, 0x3c05_0000), (0xc0, 0x3484_0000), (0xc4, JAL), (0xc8, 0x34a5_0000)];

/// The decoded functions of one Q.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Funcs {
	pub q: u32,
	pub e: u32,
	pub a: u32,
	pub l: u32,
	pub m0: u32,
	pub m1: u32,
}

/// Q at `q` and every sub-function it calls have their shapes. Pure over a reader.
pub fn decode(rd: &impl Fn(u32) -> u32, q: u32) -> Option<Funcs> {
	let masks = |b: u32, m: &[(u32, u32)]| m.iter().all(|&(o, v)| rd(b + o) & 0xffff == v);
	if !shape_at(rd, q, &Q_SHAPE) || !masks(q, &Q_MASKS) {
		return None;
	}
	let (e, d) = (jal_of(rd, q + 0x154), jal_of(rd, q + 0x15c));
	if !shape_at(rd, e, &E_SHAPE) || !masks(e, &E_MASKS) || !shape_at(rd, d, &D_SHAPE) {
		return None;
	}
	let (a, m0, m1) = (jal_of(rd, e + 0x78), jal_of(rd, d + 0x24), jal_of(rd, d + 0x34));
	if !shape_at(rd, a, &A_SHAPE) || !shape_at(rd, m0, &M0_SHAPE) || !shape_at(rd, m1, &M1_SHAPE) {
		return None;
	}
	let l = jal_of(rd, a + 0x14);
	shape_at(rd, l, &L_SHAPE).then_some(Funcs { q, e, a, l, m0, m1 })
}

/// The page's RAM words (absolute), decoded at install: x, y, grid, slot, sel, ring 0, ring 1, grid 0 table, grid 1 table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Words {
	pub x: u32,
	pub y: u32,
	pub grid: u32,
	pub slot: u32,
	pub sel: u32,
	pub ring0: u32,
	pub ring1: u32,
	pub tab0: u32,
	pub tab1: u32,
}

/// The words of `f` under `gp`. Pure over a reader.
pub fn words(rd: &impl Fn(u32) -> u32, f: &Funcs, gp: u32) -> Words {
	let g = |at: u32| gp.wrapping_add(crate::nm2_pause::imm(rd(at)));
	Words {
		x: g(f.a + 4),
		y: g(f.a + 0xc),
		grid: g(f.a + 8),
		slot: g(f.e + 0x2c),
		sel: g(f.e + 0xa0),
		ring0: g(f.a + 0x58),
		ring1: g(f.a + 0xa4),
		tab0: hi_lo(rd, f.l + 0x1c, f.l + 0x24),
		tab1: g(f.l + 0x38),
	}
}

/// Plate index of (grid, x, y): grid 0 = y * 5 + x, grid 1 = 20 + y * 4 + x. Pure.
pub fn index(g: u32, x: u32, y: u32) -> Option<usize> {
	match g {
		0 if x < 5 && y < 4 => Some((y * 5 + x) as usize),
		1 if x < 4 && y < 2 => Some((20 + y * 4 + x) as usize),
		_ => None,
	}
}

/// (grid, x, y) of plate `i`. Pure.
pub fn cell_of(i: usize) -> Option<(u32, u32, u32)> {
	let i = i as u32;
	match i {
		0..20 => Some((0, i % 5, i / 5)),
		20..28 => Some((1, (i - 20) % 4, (i - 20) / 4)),
		_ => None,
	}
}

/// Retail's item table slot of (grid, x, y) (L: column major). Pure.
pub fn table_slot(g: u32, x: u32, y: u32) -> u32 {
	if g == 0 { x * 4 + y } else { x * 2 + y }
}

/// The cell a direction (pad bit) leads to: M0 / M1 above. Pure.
pub fn step((g, x, y): (u32, u32, u32), dir: u16) -> (u32, u32, u32) {
	let (x, y) = (x as i32, y as i32);
	let (g, x, y) = if g == 0 {
		match dir {
			0x1000 => (0, x, (y + 3) % 4),
			0x4000 => (0, x, (y + 1) % 4),
			0x8000 if x > 0 => (0, x - 1, y),
			0x8000 if y < 2 => (0, 4, y),
			0x8000 => (1, 3, y - 2),
			0x2000 if x < 4 => (0, x + 1, y),
			0x2000 if y < 2 => (0, 0, y),
			0x2000 => (1, 0, y - 2),
			_ => (0, x, y),
		}
	} else {
		match dir {
			0x1000 | 0x4000 => (1, x, 1 - y.clamp(0, 1)),
			0x8000 if x > 0 => (1, x - 1, y),
			0x8000 => (0, 4, y + 2),
			0x2000 if x < 3 => (1, x + 1, y),
			0x2000 => (0, 0, y + 2),
			_ => (1, x, y),
		}
	};
	(g, x as u32, y as u32)
}

/// [b159 P12a-1] `step`, or the next line of the list when the page draws one (Modern 3.0; modern2_grid.rs `drawn_step`).
fn walk(cur: (u32, u32, u32), dir: u16) -> (u32, u32, u32) {
	index(cur.0, cur.1, cur.2)
		.and_then(|i| crate::modern2_grid::drawn_step(crate::modern2_grid::Kind::Quick, i, dir))
		.and_then(cell_of)
		.unwrap_or_else(|| step(cur, dir))
}

static UP: AtomicBool = AtomicBool::new(false);
static PENDING: Mutex<Option<Act>> = Mutex::new(None);
static WORDS: Mutex<Option<(u32, Words)>> = Mutex::new(None);
static PREV: AtomicU32 = AtomicU32::new(0);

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
		eprintln!("rac3: nm5: queued Quick {a:?}");
	}
}

/// The decoded words of the Q at `q` (None: not hooked / not decoded).
pub fn words_of(q: u32) -> Option<Words> {
	lock(&WORDS).filter(|(at, _)| *at == q && q != 0).map(|(_, w)| w)
}

/// The QS input handler under root handler `root_h` (0: none).
pub fn input_of(root_h: u32) -> u32 {
	if root_h == 0 { 0 } else { root_h + OFFSETS.0 + OFFSETS.1 }
}

/// The page state read from RAM: (grid, x, y), slot, sel, the working ring of sel, and the item of every plate (0 = none / not owned).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct View {
	pub cur: (u32, u32, u32),
	pub slot: u32,
	pub sel: u32,
	pub ring: Vec<u32>,
	pub items: Vec<u32>,
}

pub fn view(ram: &[u8], w: &Words) -> Option<View> {
	let rd = |a: u32| crate::pause_root::rd(ram, a);
	let owned = |i: u32| i != 0 && i < 0x100 && ram.get(0x14_2ca0 + i as usize).copied().unwrap_or(0) != 0;
	let cur = (rd(w.grid)?, rd(w.x)?, rd(w.y)?);
	let sel = rd(w.sel)?;
	let rb = if sel == 1 { w.ring1 } else { w.ring0 };
	let ring = (0..8).map(|k| rd(rb + 4 * k).unwrap_or(0)).collect();
	let items = (0..CELLS)
		.map(|i| {
			let (g, x, y) = cell_of(i).unwrap_or_default();
			let t = if g == 0 { w.tab0 } else { w.tab1 };
			rd(t + 4 * table_slot(g, x, y)).filter(|&v| owned(v)).unwrap_or(0)
		})
		.collect();
	Some(View { cur, slot: rd(w.slot)?.min(7), sel, ring, items })
}

fn call_pair(c: &mut Cpu, rd_base: u32, lui0: u32) {
	let (a0, a1, f) = {
		let rd = nh::reader(c);
		let o = |l: u32, r: u32| ((rd(l) & 0xffff) << 16) | (rd(r) & 0xffff);
		(o(rd_base + lui0, rd_base + lui0 + 8), o(rd_base + lui0 + 4, rd_base + lui0 + 0x10), jal_of(&rd, rd_base + lui0 + 0xc))
	};
	nh::call(c, f, &[a0, a1]);
}

/// The cursor words set as the mover of the current grid stores them, then its own closing calls.
fn set_cell(c: &mut Cpu, f: &Funcs, w: &Words, (g, x, y): (u32, u32, u32)) {
	if index(g, x, y).is_none() {
		return;
	}
	let from = c.mem.rd32(w.grid);
	c.mem.wr32(w.x, x);
	c.mem.wr32(w.y, y);
	c.mem.wr32(w.grid, g);
	if from == 0 {
		call_pair(c, f.m0, 0xd0);
		call_pair(c, f.m0, 0xe4);
	} else {
		call_pair(c, f.m1, 0xb8);
	}
}

/// Hand on Q (a0 = the page record).
fn hand(c: &mut Cpu) -> bool {
	if !UP.load(Ordering::Relaxed) {
		return false;
	}
	let page = c.g(4) as u32;
	let (h, ph) = {
		let rd = nh::reader(c);
		(rd(page.wrapping_add(0xc)), rd(page.wrapping_add(4)))
	};
	if ph.wrapping_add(OFFSETS.1) != h {
		return false;
	}
	let Some(f) = decode(&nh::reader(c), h) else { return false };
	let Some(w) = words_of(h) else { return false };
	let Some(a) = lock(&PENDING).take() else { return false };
	let (r, pc, npc) = (c.r, c.pc, c.npc);
	let j = |c: &Cpu, at: u32| jal_of(&nh::reader(c), at);
	let chain = |c: &mut Cpu, base: u32| {
		let v0 = nh::call(c, j(c, base), &[]);
		nh::call(c, j(c, base + 8), &[v0]);
		let v0 = nh::call(c, j(c, base + 0x10), &[]);
		nh::call(c, j(c, base + 0x18), &[v0]);
	};
	match a {
		Act::Cell(g, x, y) => set_cell(c, &f, &w, (g, x, y)),
		Act::Pick(g, x, y) => {
			set_cell(c, &f, &w, (g, x, y));
			nh::call(c, f.a, &[]);
		}
		Act::Slot(s) => c.mem.wr32(w.slot, s & 7),
		Act::Ring => {
			let s = c.mem.rd32(w.sel);
			c.mem.wr32(w.sel, u32::from(s == 0));
		}
		Act::Back | Act::Close => {
			let o = if a == Act::Back { 0x13c } else { 0x108 };
			let v0 = nh::call(c, j(c, h + o), &[]);
			nh::call(c, j(c, h + o + 8), &[v0]);
			nh::call(c, j(c, h + o + 0x10), &[page]);
		}
		Act::Prev => chain(c, f.e + 0xcc),
		Act::Next => chain(c, f.e + 0x108),
	}
	(c.r, c.pc, c.npc) = (r, pc, npc);
	if nh::log_on() {
		eprintln!("rac3: nm5: native Quick {a:?} called the game's function (handler {h:08x})");
	}
	false
}

/// nm2_pause.rs `flushed`: hook Q of each root found and decode its words.
pub fn flushed(c: &mut Cpu, roots: &[u32]) {
	for &root in roots {
		let at = input_of(root);
		if at == 0 || nh::known(c, at) && words_of(at).is_some() {
			continue; // flushed runs many times per field: decode once per code image
		}
		let Some(f) = decode(&nh::reader(c), at) else { continue };
		let w = words(&nh::reader(c), &f, c.g(28) as u32);
		*lock(&WORDS) = Some((at, w));
		nh::install(c, at, "rc3_nm5_qs", hand);
		if nh::log_on() {
			eprintln!("rac3: nm5: Quick words {w:x?}");
		}
	}
}

/// The page's input while Q is hooked (modern2_grid.rs): our cursor moves (one tick each), picks / slot / ring / tabs queued for the
/// hand; every pad bit is eaten. `req` = a mouse request (plate index, pick) or Back / Tab. Not hooked: retail keeps the input.
pub fn input(ram: &[u8], root_h: u32, shut: bool, buttons: &mut u16, req: Option<crate::modern2_grid::Req>) -> Option<View> {
	use crate::modern2_grid::Req;
	use rac_engine::ui::UiSound;
	let q = input_of(root_h);
	let w = if shut || !crate::nm3_hand::hooked(q) { None } else { words_of(q) };
	let ok = w.is_some() && decode(&|a| crate::pause_root::rd(ram, a).unwrap_or(0), q).is_some();
	set_up(ok);
	let v = w.and_then(|w| view(ram, &w));
	let (Some(v), true) = (v.clone(), ok) else { return v };
	crate::nm1_hush::hold(2);
	let prev = PREV.swap(u32::from(*buttons), Ordering::Relaxed) as u16;
	let edge = *buttons & !prev;
	crate::nm2_pause::hold_eat(*buttons);
	*buttons = 0;
	let cur = v.cur;
	let act = match req {
		Some(Req::Slot(i)) => (i < 8 && i != v.slot as usize).then_some(Act::Slot(i as u32)),
		Some(Req::Ring) => Some(Act::Ring),
		Some(Req::Cell(i, pick)) => cell_of(i).and_then(|(g, x, y)| if pick { Some(Act::Pick(g, x, y)) } else { Some(Act::Cell(g, x, y)).filter(|_| (g, x, y) != cur) }),
		Some(Req::Back) => Some(Act::Back),
		Some(Req::Tab(t)) => {
			crate::modern2_optlist::set_pending_tab(t);
			Some(Act::Back)
		}
		None if edge & 0x10 != 0 => Some(Act::Back),
		None if edge & 0x900 != 0 => Some(Act::Close),
		None if edge & 0x40 != 0 => Some(Act::Pick(cur.0, cur.1, cur.2)),
		None if edge & 0x80 != 0 => Some(Act::Ring),
		None if edge & 4 != 0 => Some(Act::Slot((v.slot + 7) % 8)),
		None if edge & 8 != 0 => Some(Act::Slot((v.slot + 1) % 8)),
		None if edge & 1 != 0 => Some(Act::Prev),
		None if edge & 2 != 0 => Some(Act::Next),
		None => [0x1000u16, 0x4000, 0x8000, 0x2000].into_iter().find(|d| edge & d != 0).map(|d| walk(cur, d)).filter(|&c| c != cur).map(|(g, x, y)| Act::Cell(g, x, y)),
	};
	if let Some(a) = act {
		crate::nm1_hush::tick(match a {
			Act::Pick(..) => UiSound::Select,
			Act::Back | Act::Close => UiSound::Back,
			_ => UiSound::Move,
		});
		queue(a);
	}
	Some(v)
}

#[cfg(test)]
#[path = "nm5_qs_tests.rs"]
mod tests;
