//! Mod hooks at functions that are NOT compiled. A mod's hook is a relocatable hand (hooks.rs), and `Table::build` binds those only at the entry of
//! a compiled function whose span has (nearly) the spec's length. A player's game library holds only part of the functions, the rest is interpreted,
//! so a hook there would never run. This file puts the same hand there the way the exe puts its own (`Cpu::add_host_stub`).
//!
//! `tick` is called once per logic tick with the number of loaded mods; with none it returns at its first test and nothing here ever runs.
//! With mods: when the code changed (a table build, a level change done, title in or out, a mod switched), every hook in use is searched by its spec, and
//! - not compiled: a host stub at the entry (it checks the first four code words itself, so it sleeps while other code is there);
//! - compiled, but no hand bound (another span length): a plain hand for exactly this code, then one table build;
//! - compiled and bound: nothing, the table has it.
//! Another stub of the exe at the same entry is never replaced: the hook stays silent on that map and the run log says so.
//! The hook works from the first tick after a load on; calls the game makes while it still loads are not seen.

use super::hooks::{self, MAX_HOOKS};
use ee_oracle::cpu::Cpu;
use ee_oracle::hs_reloc::Reloc;
use ee_oracle::rec::{self, Hand, Table};
use std::cell::RefCell;
use std::sync::atomic::Ordering;
use std::sync::Mutex;

const NAME: &str = "omni mod hook";
type HandFn = fn(&mut Cpu) -> bool;

#[derive(Clone, Copy)]
struct At {
	entry: u32,
	hand: HandFn,
	reloc: &'static Reloc,
	/// A stub of ours sits there; `had_bit`: the entry's stub bit was set before.
	stub: bool,
	had_bit: bool,
}

type Key = (u64, u64, bool, i32);

struct State {
	/// (table builds, hooks in use, title, level word) the answer below belongs to.
	key: Key,
	at: Vec<At>,
	/// (entry, code hash) of the plain hands registered so far (they live as long as the process).
	hands: Vec<(u32, u64)>,
}

static STATE: Mutex<State> = Mutex::new(State { key: (u64::MAX, 0, false, 0), at: Vec::new(), hands: Vec::new() });
thread_local! { static INSIDE: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) }; }

fn state() -> std::sync::MutexGuard<'static, State> {
	STATE.lock().unwrap_or_else(|e| e.into_inner())
}

fn set_bit(c: &mut Cpu, at: u32, on: bool) -> bool {
	let i = ((at & 0x01ff_ffff) >> 2) as usize;
	let (word, bit) = (&mut c.stub_bits[i >> 6], 1 << (i & 63));
	let had = *word & bit != 0;
	*word = if on { *word | bit } else { *word & !bit };
	had
}

/// The hooks mods use now: (id, spec, hand).
fn in_use() -> Vec<(&'static str, &'static Reloc, HandFn)> {
	let hands = rec::reloc_hands();
	(0..MAX_HOOKS)
		.map(hooks::slot)
		.filter(|s| s.active.load(Ordering::Relaxed))
		.filter_map(|s| {
			let id = s.id.get()?.as_str();
			Some((id, s.reloc.get()?, hands.iter().find(|h| h.name == id)?.f))
		})
		.collect()
}

fn use_key() -> u64 {
	(0..MAX_HOOKS).filter(|&n| hooks::slot(n).active.load(Ordering::Relaxed)).fold(1, |h, n| (h ^ n as u64).wrapping_mul(0x100_0000_01b3))
}

/// Where a function can begin: up to three pad words behind `jr ra` or `j` and the delay slot, or behind a zero word.
pub fn starts(ram: &[u8]) -> Vec<u32> {
	let hi = if ee_oracle::ver::rc3() { 0x70_0000 } else { 0x50_0000 };
	let w = |a: usize| ram.get(a..a + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
	(0x10_0020..hi).step_by(4).filter(|&a| w(a) != 0 && (w(a - 4) == 0 || w(a - 8) == 0x03e0_0008 || w(a - 8) >> 26 == 2)).map(|a| a as u32).collect()
}

/// Once per logic tick (mod.rs `tick`). `mods` = how many mods are loaded, `loading` = a level change is under way (its end is a new search:
/// between two maps without a game library no table build tells it).
pub fn tick(c: &mut Cpu, mods: usize, title: bool, level: i32, loading: bool) {
	if mods == 0 {
		return;
	}
	if loading {
		state().key.0 = u64::MAX;
		return;
	}
	let key = (rec::builds(), use_key(), title, level);
	if state().key == key || (1..=6).contains(&rec::loader(&c.mem)) || std::env::var("ORACLE_HAND").is_ok_and(|v| v == "0") {
		return;
	}
	super::layer_rebuilt(); // not every pack hands the table builds on
	refresh(c, title, level);
	state().key = (rec::builds(), key.1, title, level);
}

fn refresh(c: &mut Cpu, title: bool, level: i32) {
	let mut st = state();
	for a in std::mem::take(&mut st.at).into_iter().filter(|a| a.stub) {
		if c.stubs.get(&a.entry).is_some_and(|s| s.name == NAME) {
			c.stubs.remove(&a.entry);
			if !a.had_bit && !c.watch.contains(&a.entry) {
				set_bit(c, a.entry, false);
			}
		}
	}
	if title || c.rec.as_ref().is_some_and(|t| t.front_in_use()) {
		return; // as in Table::build: no mod hook in the title's code
	}
	let starts = starts(&c.mem.ram);
	let mut build = false;
	for (id, reloc, hand) in in_use() {
		let found: Vec<u32> = starts.iter().copied().filter(|&a| reloc.matches(&c.mem, a)).collect();
		if found.is_empty() {
			eprintln!("omni: hook {id}: map {level} does not have this function");
		}
		for entry in found {
			if st.at.iter().any(|a| a.entry == entry) {
				eprintln!("omni: hook {id}: map {level} {entry:#x} is taken by another mod hook, this one is silent");
				continue;
			}
			let mut a = At { entry, hand, reloc, stub: false, had_bit: false };
			let how = if c.rec.as_ref().is_some_and(|t| t.get(entry).is_some()) {
				if c.rec.as_ref().is_some_and(|t| t.has_real_hand(entry)) {
					"compiled"
				} else {
					let (end, hash) = (entry + reloc.len, rec::hash(&c.mem, entry, entry + reloc.len));
					if !st.hands.contains(&(entry, hash)) {
						st.hands.push((entry, hash));
						rec::register_hand(Box::leak(Box::new([Hand { entry, end, hash, est: ee_oracle::hs::EXACT, f: compiled_call }])));
					}
					build = true;
					"compiled, bound by its own code"
				}
			} else if c.stubs.contains_key(&entry) {
				eprintln!("omni: hook {id}: map {level} {entry:#x} has a hook of the PC version, this one is silent");
				continue;
			} else {
				let w = |k: u32| c.mem.ram[(entry + 4 * k) as usize..][..4].try_into().map_or(0, u32::from_le_bytes);
				let sig = [w(0), w(1), w(2), w(3)];
				a.had_bit = set_bit(c, entry, true);
				a.stub = true;
				c.add_host_stub(entry, NAME, sig, stub_call);
				"interpreted"
			};
			eprintln!("omni: hook {id}: map {level} {entry:#x} {how}");
			st.at.push(a);
		}
	}
	drop(st);
	if build && c.rec.is_some() {
		// Same sets, one more hand: the compiled frames below stay valid.
		c.rec = Some(Box::new(Table::build(&c.mem, rec::level_key(&c.mem))));
	}
}

/// The mod's hand for the function at the PC. False: the game's own code runs.
fn dispatch(c: &mut Cpu) -> bool {
	let entry = c.pc;
	let (at, current) = {
		let st = state();
		(st.at.iter().find(|a| a.entry == entry).copied(), st.key.0 == rec::builds())
	};
	// Between a code load and the next tick the entry may hold another map's function.
	let Some(at) = at.filter(|a| current || a.reloc.matches(&c.mem, entry)) else { return false };
	// The hand's `original` comes in here again, and layer.rs may then find `compiled_call` as the hand under the hook: the third time is retail.
	if INSIDE.with_borrow(|v| v.iter().filter(|&&e| e == entry).count() >= 2) {
		return false;
	}
	struct Leave;
	impl Drop for Leave {
		fn drop(&mut self) {
			INSIDE.with_borrow_mut(|v| v.pop()); // also when the oracle unwinds the game thread
		}
	}
	INSIDE.with_borrow_mut(|v| v.push(entry));
	let _leave = Leave;
	(at.hand)(c)
}

/// At a compiled entry: a hand that sets the PC itself.
fn compiled_call(c: &mut Cpu) -> bool {
	dispatch(c)
}

/// At an interpreted entry. `Cpu::stub` returns to r31 after this, whatever the PC is, so a function left at a frame wait is run to its end here.
fn stub_call(c: &mut Cpu) -> bool {
	let (ra, sp) = (c.g(31), c.g(29) as u32);
	let (keep_r, keep_f) = (c.r, c.f);
	if !dispatch(c) {
		return false;
	}
	if c.pc != ra as u32 {
		while !(c.pc == ra as u32 && c.g(29) as u32 == sp) {
			// Inside another hook's `original` nobody ends the field: the rest of this function is lost (not seen so far).
			if c.pc == c.vblank_pc && c.vblank_cb.is_none() {
				eprintln!("omni: a hooked function waits for a frame inside another hook, its rest is skipped");
				// The caller needs its stack and its saved registers back: the function's own end did not run.
				for k in (16..=23).chain(28..=30) {
					c.r[k] = keep_r[k];
				}
				c.f[20..].copy_from_slice(&keep_f[20..]);
				break;
			}
			if c.stop.is_some() || c.quit.load(Ordering::Relaxed) != 0 {
				break;
			}
			c.step_rec();
		}
	}
	if c.g(31) != ra {
		c.s(31, ra);
	}
	true
}
