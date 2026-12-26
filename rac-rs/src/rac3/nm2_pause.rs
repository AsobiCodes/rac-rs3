//! [PC] [b34 NM2] The NATIVE pause root.
//! While the Modern 2.0 root is up, the game thread keeps its own cursor and plays its own ticks (nm1_hush.rs); the root's input
//! bits (Up / Down / Cross / Triangle / Start / Select) never reach retail, and retail's bank sounds are hushed. A pick or a back is
//! the game's own code, run from inside the root's own input handler by a hand, exactly as its Cross / Triangle branch does it:
//!
//! - The root page record {+0 active, +4 root handler (pause_root.rs SIG), +8, +0xc INPUT handler, ...}; the input handler is always
//!   root handler + 0x5a8 (Veldin 0x47fac8, 14 0x46a3e0, 22 0x486090, 28 0x4479b0), the same compiled code with level immediates.
//! - Its list: cursor gp+imm(h+0x60) (`lw v0,cur(gp)`), row table [gp+imm(h+0x54)], rows [gp+imm(h+0x4c)] (= pause_root.rs widget W
//!   {table, W-0x18, cursor, rows}); 20-byte rows {+8 enabled byte, +0xc action fn, +0x10 "close" byte}.
//! - Cross (pad +0x1c4 & 0x40): row enabled and fn != 0 -> `jalr fn` with a0 = the row table; then if row +0x10: jal(h+0x154)(a0 =
//!   the page record); then the sound 0x4aad58(4) (Veldin; not called here: our tick plays).
//! - Triangle / Start / Select (& 0x910): v0 = jal(h+0x180)(); jal(h+0x188)(v0); jal(h+0x190)(page record): the pause closes.
//! - Up 0x1000 / Down 0x4000 step the cursor over enabled rows, wrapping (our cursor does the same; retail's moves only with a pick).
pub mod challenge;
use ee_oracle::cpu::Cpu;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// Root input handler = root handler + this.
pub const INPUT_OFF: u32 = 0x5a8;
pub const INPUT_HEAD: [u32; 4] = [0x27bd_ffd0, 0xffb2_0010, 0xffb0_0000, 0x0080_902d];
/// (offset, instruction word with its immediate masked) of the shape the hand decodes.
pub const SHAPE: [(u32, u32); 6] = [(0x4c, 0x8f85_0000), (0x54, 0x8f88_0000), (0x60, 0x8f82_0000), (0x154, 0x0c00_0000), (0x180, 0x0c00_0000), (0x190, 0x0c00_0000)];
const SPAN: u32 = 0x40;
/// The pad bits the root's input handler reads.
pub const START: u16 = 0x800;
pub const SELECT: u16 = 0x100;
const PREV_TAB: u16 = crate::pause_root::UP | 0x8000 | 4;
const NEXT_TAB: u16 = crate::pause_root::DOWN | 0x2000 | 8;
pub const ROOT_BITS: u16 = PREV_TAB | NEXT_TAB | crate::pause_root::CROSS | crate::pause_root::TRIANGLE | START | SELECT;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
	Answer(bool),
	/// Pick root row r (its own action function).
	Row(u32),
	/// Back out of the pause (Triangle / Start).
	Back,
}

static UP: AtomicBool = AtomicBool::new(false);
static PENDING: Mutex<Option<Act>> = Mutex::new(None);
/// Buttons a native page took: still eaten (from every page, retail's too) until released, so a press that made a page change
/// never reaches the next page as a fresh edge [C run o_l1: the root's Cross picked Save on the new Options page a field later].
static EAT: std::sync::atomic::AtomicU16 = std::sync::atomic::AtomicU16::new(0);

/// A native page took these (held) buttons this field.
pub fn hold_eat(bits: u16) {
	EAT.fetch_or(bits, Ordering::Relaxed);
}

/// pause_root.rs `field`, first: the buttons still held since a native page took them are taken out (released ones are forgotten).
pub fn eat(buttons: &mut u16) {
	let e = EAT.load(Ordering::Relaxed) & *buttons;
	EAT.store(e, Ordering::Relaxed);
	*buttons &= !e;
}

fn lock<T>(m: &'static Mutex<T>) -> std::sync::MutexGuard<'static, T> {
	m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Game thread, each field: the native root is up (the hand acts only then).
pub fn set_up(on: bool) {
	UP.store(on, Ordering::Relaxed);
	if !on {
		lock(&PENDING).take();
	}
}

pub fn ready() -> bool {
	UP.load(Ordering::Relaxed) && !pending()
}

pub fn queue(a: Act) {
	*lock(&PENDING) = Some(a);
	if log_on() {
		eprintln!("rac3: nm2: queued root {a:?}");
	}
}

pub fn pending() -> bool {
	lock(&PENDING).is_some()
}

pub fn peek() -> Option<Act> {
	*lock(&PENDING)
}

/// The signed 16-bit immediate of an instruction word. Pure.
pub fn imm(w: u32) -> u32 {
	w as u16 as i16 as i32 as u32
}

/// The target of a `jal` at `at`. Pure.
pub fn jal_target(w: u32, at: u32) -> u32 {
	((w & 0x03ff_ffff) << 2) | (at.wrapping_add(4) & 0xf000_0000)
}

/// The words at `h` have the root input handler's shape. Pure over a reader.
pub fn shape_ok(rd: impl Fn(u32) -> u32, h: u32) -> bool {
	(0..4).all(|k| rd(h + 4 * k) == INPUT_HEAD[k as usize]) && SHAPE.iter().all(|&(o, v)| rd(h + o) & 0xffff_0000 & if v == 0x0c00_0000 { 0xfc00_0000 } else { 0xffff_ffff } == v)
}

/// The next enabled row from `cur` one step in `dir`, wrapping (retail's Up / Down loop). Pure.
pub fn step(cur: usize, dir: i32, on: &[bool]) -> usize {
	let n = on.len() as i32;
	if n == 0 {
		return 0;
	}
	let mut c = cur as i32;
	for _ in 0..n {
		c = (c + dir).rem_euclid(n);
		if on[c as usize] {
			return c as usize;
		}
	}
	cur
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

/// Hand on the root input handler (a0 = the root page record).
pub fn root_hand(c: &mut Cpu) -> bool {
	if !UP.load(Ordering::Relaxed) {
		return false;
	}
	let page = c.g(4) as u32;
	let h = c.mem.rd32(page.wrapping_add(0xc));
	let root = c.mem.rd32(page.wrapping_add(4));
	if root.wrapping_add(INPUT_OFF) != h || !shape_ok(|a| crate::pause_root::rd(&c.mem.ram, a).unwrap_or(0), h) {
		return false; // not the root's own record / code: leave it
	}
	let Some(a) = lock(&PENDING).take() else { return false };
	let (r, pc, npc) = (c.r, c.pc, c.npc);
	let gp = c.g(28) as u32;
	let ok = match a {
		Act::Answer(yes) => challenge::answer(c, h, gp, yes),
		Act::Row(i) => {
			let (i54, i4c, i60) = (c.mem.rd32(h + 0x54), c.mem.rd32(h + 0x4c), c.mem.rd32(h + 0x60));
			let table = c.mem.rd32(gp.wrapping_add(imm(i54)));
			let rows = c.mem.rd32(gp.wrapping_add(imm(i4c)));
			let cur = gp.wrapping_add(imm(i60));
			let row = table.wrapping_add(0x14 * i);
			let on = i < rows && c.mem.ram.get(row.wrapping_add(8) as usize).is_some_and(|&b| b != 0);
			let f = c.mem.rd32(row.wrapping_add(0xc));
			if i < rows {
				c.mem.wr32(cur, i); // the handler's own cursor word, as its Up / Down branches keep it
			}
			if on && f != 0 {
				call(c, f, &[table]);
				if c.mem.ram.get(row.wrapping_add(0x10) as usize).is_some_and(|&b| b != 0) {
					let close = jal_target(c.mem.rd32(h + 0x154), h + 0x154);
					call(c, close, &[page]);
				}
			}
			on && f != 0
		}
		Act::Back => {
			let w = |c: &mut Cpu, o: u32| jal_target(c.mem.rd32(h + o), h + o);
			let (f0, f1, f2) = (w(c, 0x180), w(c, 0x188), w(c, 0x190));
			let v0 = call(c, f0, &[]);
			call(c, f1, &[v0]);
			call(c, f2, &[page]);
			true
		}
	};
	(c.r, c.pc, c.npc) = (r, pc, npc);
	if log_on() {
		eprintln!("rac3: nm2: native root {a:?} {} (handler {h:08x})", if ok { "called the game's function" } else { "refused (row off)" });
	}
	false
}

/// nm1_native.rs `flushed` (each code load): hook the root input handler of every copy of the root (pause_root.rs SIG).
pub fn flushed(c: &mut Cpu, sites: &crate::code_sites::Sites) {
	static KNOWN: Mutex<Vec<(u32, u64)>> = Mutex::new(Vec::new());
	crate::nm2_opts::flushed(c, &sites.options); // the Options page's input handler (same code load)
	let roots = &sites.roots;
	crate::comic_pause::flushed(c, roots);
	crate::nm3_save::flushed(c, roots); // [b35 NM3] the Save / Load, Audio / Visual and Controls input handlers
	crate::nm3_av::flushed(c, roots);
	crate::nm3_ms::flushed(c, roots);
	crate::nm4_grid::flushed(c, roots); // [b36 NM4] the Weapons / Gadgets / Items / Quick Select input handlers
	crate::nm4_list::flushed(c, roots);
	crate::nm5_qs::flushed(c, roots); // [b37 NM5] the Quick Select input handler (whole page)
	crate::nm5_sp::flushed(c, roots); // [b37 NM5] Moves / Skill Points / Cinematics / Movies / Cheats / Help Log input handlers
	for &root in roots {
		let at = root + INPUT_OFF;
		if !shape_ok(|a| crate::pause_root::rd(&c.mem.ram, a).unwrap_or(0), at) {
			continue;
		}
		let h = ee_oracle::rec::hash(&c.mem, at, at + SPAN);
		let mut k = lock(&KNOWN);
		if k.contains(&(at, h)) {
			continue;
		}
		k.push((at, h));
		crate::nm3_hand::note(at, h); // [b35 NM3] the root page acts only when its handler is hooked
		let set: &'static [ee_oracle::rec::Hand] = Box::leak(Box::new([ee_oracle::rec::Hand { entry: at, end: at + SPAN, hash: h, est: 0, f: root_hand }]));
		ee_oracle::rec::register_hand(set);
		c.add_host_stub(at, "rc3_nm2_root", INPUT_HEAD, root_hand);
		if log_on() {
			eprintln!("rac3: nm2: hand on the pause root input handler at {at:08x}");
		}
	}
}

/// The game thread's root page: our cursor and the player's edges / window requests -> moves, picks, backs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Root {
	pub up: bool,
	pub sel: usize,
	prev: u16,
}

/// A player's request for the root.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
	Answer(bool),
	Row(usize, bool),
	Back,
}

impl Root {
	/// One field while the root is up: `on` = rows enabled, `retail_cur` = the game's cursor (taken when the page comes up).
	/// Takes the root's bits out of `buttons`. Returns the action to queue (if any). Ticks: one per move / pick / back.
	pub fn field(&mut self, on: &[bool], retail_cur: usize, buttons: &mut u16, ask: Option<Ask>, mut tick: impl FnMut(rac_engine::ui::UiSound)) -> Option<Act> {
		use crate::pause_root::{CROSS, TRIANGLE};
		use rac_engine::ui::UiSound;
		if !self.up {
			self.up = true;
			self.sel = retail_cur.min(on.len().saturating_sub(1));
			self.prev = *buttons; // held buttons (the Start that opened the pause) are not edges
		}
		let edge = *buttons & !self.prev;
		self.prev = *buttons;
		hold_eat(*buttons & ROOT_BITS);
		*buttons &= !ROOT_BITS;
		let ask = ask.or(if edge & NEXT_TAB != 0 {
			self.go(step(self.sel, 1, on), &mut tick);
			None
		} else if edge & PREV_TAB != 0 {
			self.go(step(self.sel, -1, on), &mut tick);
			None
		} else if edge & CROSS != 0 {
			Some(Ask::Row(self.sel, true))
		} else if edge & (TRIANGLE | START | SELECT) != 0 {
			Some(Ask::Back)
		} else {
			None
		});
		match ask {
			Some(Ask::Row(i, confirm)) if i < on.len() => {
				self.go(i, &mut tick);
				if !confirm {
					return None;
				}
				if !on[i] {
					tick(UiSound::Back);
					return None;
				}
				tick(UiSound::Select);
				Some(Act::Row(i as u32))
			}
			Some(Ask::Back) => {
				tick(UiSound::Back);
				Some(Act::Back)
			}
			_ => None,
		}
	}

	fn go(&mut self, i: usize, tick: &mut impl FnMut(rac_engine::ui::UiSound)) {
		if i != self.sel {
			self.sel = i;
			tick(rac_engine::ui::UiSound::Move);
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
	use crate::pause_root::{CROSS, DOWN, TRIANGLE, UP};

	#[test]
	fn immediates_and_jal_targets_decode_as_the_veldin_handler() {
		assert_eq!(imm(0x8f82_ba38), (-0x45c8i32) as u32);
		assert_eq!(jal_target(0x0c11_faf8, 0x47_fc48), 0x47_ebe0);
		assert_eq!(jal_target(0x0c14_5824, 0x47_fc1c), 0x51_6090);
	}

	#[test]
	fn the_shape_matches_the_root_input_handler_words() {
		let words = |a: u32| -> u32 {
			match a - 0x47_fac8 {
				0 => 0x27bd_ffd0,
				4 => 0xffb2_0010,
				8 => 0xffb0_0000,
				0xc => 0x0080_902d,
				0x4c => 0x8f85_ba3c,
				0x54 => 0x8f88_ba30,
				0x60 => 0x8f82_ba38,
				0x154 => 0x0c14_5824,
				0x180 => 0x0c11_faf8,
				0x190 => 0x0c14_5824,
				_ => 0,
			}
		};
		assert!(shape_ok(words, 0x47_fac8));
		assert!(!shape_ok(|a| if a == 0x47_fb14 { 0 } else { words(a) }, 0x47_fac8));
	}

	#[test]
	fn steps_skip_disabled_rows_and_wrap() {
		let on = [true, false, true, true];
		assert_eq!(step(0, 1, &on), 2);
		assert_eq!(step(0, -1, &on), 3);
		assert_eq!(step(3, 1, &on), 0);
	}

	#[test]
	fn one_tick_per_move_the_pad_never_reaches_retail_and_picks_are_actions() {
		let on = [true; 8];
		let mut r = Root::default();
		let mut ticks = 0;
		let mut b = 0x800u16; // Start still held from opening the pause
		assert_eq!(r.field(&on, 5, &mut b, None, |_| ticks += 1), None);
		assert_eq!((r.sel, b, ticks), (5, 0, 0), "retail's last row; the held Start is no edge and is taken out");
		let mut b = DOWN;
		r.field(&on, 5, &mut b, None, |_| ticks += 1);
		assert_eq!((r.sel, b, ticks), (6, 0, 1));
		let mut b = DOWN; // held: no edge
		r.field(&on, 5, &mut b, None, |_| ticks += 1);
		assert_eq!((r.sel, ticks), (6, 1));
		let mut b = 0;
		assert_eq!(r.field(&on, 5, &mut b, Some(Ask::Row(2, false)), |_| ticks += 1), None);
		assert_eq!((r.sel, ticks), (2, 2), "a mouse jump of 4 rows = one tick");
		let mut b = CROSS;
		assert_eq!(r.field(&on, 5, &mut b, None, |_| ticks += 1), Some(Act::Row(2)));
		let mut b = TRIANGLE;
		assert_eq!(r.field(&on, 5, &mut b, None, |_| ticks += 1), Some(Act::Back));
		let mut b = 8; // R1 moves right and is consumed by the tab bar.
		r.field(&on, 5, &mut b, None, |_| ticks += 1);
		assert_eq!((r.sel, b), (3, 0));
		let mut b = 4 | 2; // L1 moves left. R2 still passes through.
		r.field(&on, 5, &mut b, None, |_| ticks += 1);
		assert_eq!((r.sel, b), (2, 2));
	}
}
