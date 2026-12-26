//! [PC] [b35 NM3] Shared helpers of the native pause sub-page hands:
//! install a hand on a retail input handler once per code load, remember which handlers carry one (a native page acts / eats input
//! only when its handler is hooked: a failed shape check falls back to retail instead of a dead page), decode immediates / jal
//! targets, call a game function from inside a hand, and set a shared list widget's cursor as its own Up / Down code keeps it.
use ee_oracle::cpu::Cpu;
use std::sync::Mutex;

pub const JAL: u32 = 0x0c00_0000;
const SPAN: u32 = 0x40;

static KNOWN: Mutex<Vec<(u32, u64)>> = Mutex::new(Vec::new());

fn lock<T>(m: &'static Mutex<T>) -> std::sync::MutexGuard<'static, T> {
	m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The word matches `v`: a `jal` when `v` is JAL, else the top 16 bits (opcode + registers). Pure.
pub fn top_ok(w: u32, v: u32) -> bool {
	if v == JAL {
		w & 0xfc00_0000 == JAL
	} else {
		w & 0xffff_0000 == v
	}
}

/// Every (offset, top) of `shape` holds at `base`. Pure over a reader.
pub fn shape_at(rd: &impl Fn(u32) -> u32, base: u32, shape: &[(u32, u32)]) -> bool {
	base != 0 && shape.iter().all(|&(o, v)| top_ok(rd(base.wrapping_add(o)), v))
}

/// The target of the `jal` at `at` (reader). Pure.
pub fn jal_of(rd: &impl Fn(u32) -> u32, at: u32) -> u32 {
	crate::nm2_pause::jal_target(rd(at), at)
}

/// `lui hi` at `a` + signed immediate of the word at `b` (a table address). Pure.
pub fn hi_lo(rd: &impl Fn(u32) -> u32, a: u32, b: u32) -> u32 {
	((rd(a) & 0xffff) << 16).wrapping_add(crate::nm2_pause::imm(rd(b)))
}

/// A RAM reader for the shape checks.
pub fn reader(c: &Cpu) -> impl Fn(u32) -> u32 + '_ {
	move |a| crate::pause_root::rd(&c.mem.ram, a).unwrap_or(0)
}

fn sx(v: u32) -> u64 {
	v as i32 as i64 as u64
}

/// A nested call of the game's function `f` with a0.. = `args`; returns v0.
pub fn call(c: &mut Cpu, f: u32, args: &[u32]) -> u32 {
	for (i, a) in args.iter().enumerate() {
		c.s(4 + i, sx(*a));
	}
	c.call(f);
	c.g(2) as u32
}

/// gp + the immediate of the word at `at`.
pub fn gp_imm(c: &Cpu, at: u32) -> u32 {
	(c.g(28) as u32).wrapping_add(crate::nm2_pause::imm(crate::pause_root::rd(&c.mem.ram, at).unwrap_or(0)))
}

/// The shared list widget {+4 first shown row, +8 cursor in view, +0xc rows in view}: the cursor on row `i` the way its own
/// scroll code keeps it (the getter `0x498698` reads +4 + +8). Pure: returns the new (+4, +8).
pub fn list_cursor(top: u32, view: u32, i: u32) -> (u32, u32) {
	let view = view.max(1);
	if i < top {
		(i, 0)
	} else if i - top >= view {
		(i + 1 - view, view - 1)
	} else {
		(top, i - top)
	}
}

/// Sets the widget `w` (from the page's own getter) on row `i`.
pub fn set_list(c: &mut Cpu, w: u32, i: u32) {
	if !(0x10_0000..0x200_0000).contains(&w) {
		return;
	}
	let (top, view) = (c.mem.rd32(w + 4), c.mem.rd32(w + 0xc));
	let (t, k) = list_cursor(top, if view == 0 || view > 16 { 16 } else { view }, i);
	c.mem.wr32(w + 4, t);
	c.mem.wr32(w + 8, k);
}

/// Installs hand `f` at `at` (once per code image; head words as found).
pub fn install(c: &mut Cpu, at: u32, name: &'static str, f: fn(&mut Cpu) -> bool) -> bool {
	let hash = ee_oracle::rec::hash(&c.mem, at, at + SPAN);
	{
		let mut k = lock(&KNOWN);
		if k.contains(&(at, hash)) {
			return false;
		}
		k.retain(|e| e.0 != at);
		k.push((at, hash));
	}
	let head = [0, 1, 2, 3].map(|i| c.mem.rd32(at + 4 * i));
	let set: &'static [ee_oracle::rec::Hand] = Box::leak(Box::new([ee_oracle::rec::Hand { entry: at, end: at + SPAN, hash, est: 0, f }]));
	ee_oracle::rec::register_hand(set);
	c.add_host_stub(at, name, head, f);
	if log_on() {
		eprintln!("rac3: nm3: hand {name} at {at:08x}");
	}
	true
}

/// [b37 NM5] A hand is already installed at `at` on this very code image (same head hash): a caller can skip its decode.
pub fn known(c: &Cpu, at: u32) -> bool {
	let hash = ee_oracle::rec::hash(&c.mem, at, at + SPAN);
	lock(&KNOWN).contains(&(at, hash))
}

/// A hand is installed at `at` (game thread: the page acts / eats input only then).
pub fn hooked(at: u32) -> bool {
	at != 0 && lock(&KNOWN).iter().any(|e| e.0 == at)
}

/// nm2_opts / nm2_pause installs count too (their own lists): they note theirs here.
pub fn note(at: u32, hash: u64) {
	let mut k = lock(&KNOWN);
	if !k.contains(&(at, hash)) {
		k.retain(|e| e.0 != at);
		k.push((at, hash));
	}
}

pub fn log_on() -> bool {
	static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*ON.get_or_init(|| std::env::var_os("RAC3_LOG").is_some())
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn list_cursor_keeps_the_row_in_view() {
		assert_eq!(list_cursor(0, 7, 3), (0, 3));
		assert_eq!(list_cursor(2, 4, 1), (1, 0));
		assert_eq!(list_cursor(0, 4, 5), (2, 3));
	}

	#[test]
	fn tops_and_jals_match() {
		assert!(top_ok(0x0c12_0882, JAL) && !top_ok(0x2412_0882, JAL));
		assert!(top_ok(0x8f82_bae0, 0x8f82_0000) && !top_ok(0x8f83_bae0, 0x8f82_0000));
		let rd = |a: u32| if a == 0x10 { 0x3c02_002c } else { 0x2442_c7d0 };
		assert_eq!(hi_lo(&rd, 0x10, 0x14), 0x2b_c7d0);
	}
}
