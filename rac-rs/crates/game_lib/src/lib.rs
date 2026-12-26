//! `rac3_game.dll`: see Cargo.toml and GAME_LIBRARY.md. The VU1 files are the engine's own, compiled a second time beside the generated programs.
#![allow(dead_code, unused_imports)]
use ee_core::cpu::Cpu;
use ee_oracle::gamelib::{self, Offer, Set, Slow};
use std::sync::OnceLock;

pub mod gsfull {
	#[path = "../../../../src/engine/gsfull/vu1.rs"]
	pub mod vu1;
	#[path = "../../../../src/engine/gsfull/vu1_path.rs"]
	mod vu1_path;
	#[path = "../../../../src/engine/gsfull/vu1aot.rs"]
	pub mod vu1aot;
}

static SLOW: OnceLock<&'static Slow> = OnceLock::new();

/// Set before any recompiled function can run (`rac3_game_open`).
#[inline(always)]
fn slow() -> &'static Slow {
	SLOW.get().expect("the game library was not opened")
}

// ee-core's twelve slow paths (`extern "Rust"`): the exe's.
#[unsafe(no_mangle)]
fn ee_core_cold_entry(c: &mut Cpu, entry: u32) -> bool { (slow().cold_entry)(c, entry) }
#[unsafe(no_mangle)]
fn ee_core_run_hand(c: &mut Cpu, entry: u32) -> bool { (slow().run_hand)(c, entry) }
#[unsafe(no_mangle)]
fn ee_core_poll_slow(c: &mut Cpu, n: u64) -> bool { (slow().poll_slow)(c, n) }
#[unsafe(no_mangle)]
fn ee_core_hw(c: &mut Cpu, op: u32, pc: u32, n: u64, next: u32) { (slow().hw)(c, op, pc, n, next) }
#[unsafe(no_mangle)]
fn ee_core_slow(c: &mut Cpu, last: u32, brl: u32) -> bool { (slow().slow)(c, last, brl) }
#[unsafe(no_mangle)]
fn ee_core_call_dyn(c: &mut Cpu, t: u32, ret: u32) { (slow().call_dyn)(c, t, ret) }
#[unsafe(no_mangle)]
fn ee_core_tail(c: &mut Cpu) { (slow().tail)(c) }
#[unsafe(no_mangle)]
fn ee_core_vblank_hook(c: &mut Cpu) -> bool { (slow().vblank_hook)(c) }
#[unsafe(no_mangle)]
fn ee_core_exec(c: &mut Cpu, op: u32, pc: u32) { (slow().exec)(c, op, pc) }
#[unsafe(no_mangle)]
fn ee_core_cop2(c: &mut Cpu, op: u32, pc: u32, rs: usize, rt: usize, rd: usize) { (slow().cop2)(c, op, pc, rs, rt, rd) }
#[unsafe(no_mangle)]
fn ee_core_vcallms(c: &mut Cpu, a: u32, pc: u32) { (slow().vcallms)(c, a, pc) }
#[unsafe(no_mangle)]
fn ee_core_ff(c: &mut Cpu, kind: u32, pc: u32) -> bool { (slow().ff)(c, kind, pc) }

/// The one export. `disc`: the exe's `ver::disc()` number; this library only knows the R&C3 PAL disc and says so in `Offer::disc`.
///
/// # Safety
/// `s` is the table of an exe that stays loaded; nothing else of the library runs before the exe has checked the offer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn rac3_game_open(s: &'static Slow, _disc: u32) -> *const Offer {
	static OFFER: OnceLock<Offer> = OnceLock::new();
	let _ = SLOW.set(s);
	OFFER.get_or_init(|| {
		ee_oracle::ver::set_disc(ee_oracle::ver::Disc::Rc3);
		ee_game_rc3::register();
		let sets: &'static [Set] = gamelib::own_sets().leak();
		let (vu1, vu1_len) = gsfull::vu1aot::offer();
		Offer {
			magic: gamelib::MAGIC, abi: gamelib::ABI, disc: ee_oracle::ver::Disc::Rc3 as u32,
			rustc: gamelib::RUSTC.as_ptr(), rustc_len: gamelib::RUSTC.len(), shape: gamelib::shape(), sources: gamelib::SOURCES, vu1_shape: gsfull::vu1aot::shape(),
			sets: sets.as_ptr(), nsets: sets.len(),
			skin_ff: gamelib::skin_ff, vu0_exec: gamelib::vu0_exec, vu0_check: gamelib::vu0_check,
			vu1, vu1_len,
		}
	})
}
