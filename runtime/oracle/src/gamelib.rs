//! The game's own code as a library made from the player's disc (GAME_LIBRARY.md; the public exe holds none of it). Both sides are built from
//! this file with exactly the same compiler: the library (feature `library`) fills `Offer`, the exe (feature `split`) checks and adopts it. What
//! crosses: the recompiled sets (called by pointer as ever), three functions of `Cpu` (the skinning loop, a VU0 run, the check of its micro memory),
//! the VU1 table (the engine's type, passed as an address) and, the other way, the twelve slow paths of `ee-core`.
use crate::cpu::Cpu;
use crate::mem::Mem;
use std::sync::OnceLock;

pub const MAGIC: u64 = 0x3142_494c_3343_4152; // "RAC3LIB1"
/// Goes up whenever the meaning of something that crosses changes without its size changing.
pub const ABI: u32 = 1;
/// The compiler and target of this side, given by whoever builds (`EE_RUSTC="<release> <commit> <target>"`, the lines of `rustc -vV`). Both halves
/// of a split build must name it; everything else needs no name.
#[cfg(any(feature = "split", feature = "library"))]
pub const RUSTC: &str = env!("EE_RUSTC", "name the compiler for a split build (GAME_LIBRARY.md)");
#[cfg(not(any(feature = "split", feature = "library")))]
pub const RUSTC: &str = "";

/// FNV-1a over a source text without its carriage returns, made by the compiler: the text itself does not go into the program.
pub const fn text_mark(mut h: u64, t: &[u8]) -> u64 {
    let mut i = 0;
    while i < t.len() {
        if t[i] != 13 {
            h = (h ^ t[i] as u64).wrapping_mul(0x100_0000_01b3);
        }
        i += 1;
    }
    h
}

/// The sources that say what crosses and what it means. Another text on one side = the library is made again (its 873 crates only when ee-core is
/// among the changed ones). Not in it: files the library alone runs, except where they hold a type of the exe's (`vu0aot.rs`, `skinff.rs`).
#[allow(long_running_const_eval)]
pub const SOURCES: u64 = {
    let mut h = 0xcbf2_9ce4_8422_2325;
    h = text_mark(h, include_bytes!("../core/src/cpu.rs"));
    h = text_mark(h, include_bytes!("../core/src/mem.rs"));
    h = text_mark(h, include_bytes!("../core/src/rec.rs"));
    h = text_mark(h, include_bytes!("../core/src/fpu.rs"));
    h = text_mark(h, include_bytes!("../core/src/vu.rs"));
    h = text_mark(h, include_bytes!("gamelib.rs"));
    h = text_mark(h, include_bytes!("cpu.rs"));
    h = text_mark(h, include_bytes!("mem.rs"));
    h = text_mark(h, include_bytes!("vu0aot.rs"));
    text_mark(h, include_bytes!("skinff.rs"))
};

/// Sizes and places of what both sides read and write.
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Shape(pub [usize; 14]);

pub fn shape() -> Shape {
    use std::mem::{align_of, offset_of, size_of};
    Shape([
        size_of::<Cpu>(), align_of::<Cpu>(), size_of::<Mem>(), offset_of!(Cpu, mem), offset_of!(Cpu, stop), offset_of!(Cpu, rec), offset_of!(Cpu, vu0_aot), offset_of!(Cpu, skinff),
        offset_of!(Mem, limit), offset_of!(Mem, vu0m_gen), size_of::<crate::vu0aot::Vu0Aot>(), size_of::<crate::skinff::SkinFf>(), size_of::<crate::rec::Fn>(), size_of::<Result<u64, String>>(),
    ])
}

/// The twelve functions of ee-core's `extern "Rust"` block, in its order.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Slow {
    pub cold_entry: fn(&mut ee_core::cpu::Cpu, u32) -> bool,
    pub run_hand: fn(&mut ee_core::cpu::Cpu, u32) -> bool,
    pub poll_slow: fn(&mut ee_core::cpu::Cpu, u64) -> bool,
    pub hw: fn(&mut ee_core::cpu::Cpu, u32, u32, u64, u32),
    pub slow: fn(&mut ee_core::cpu::Cpu, u32, u32) -> bool,
    pub call_dyn: fn(&mut ee_core::cpu::Cpu, u32, u32),
    pub tail: fn(&mut ee_core::cpu::Cpu),
    pub vblank_hook: fn(&mut ee_core::cpu::Cpu) -> bool,
    pub exec: fn(&mut ee_core::cpu::Cpu, u32, u32),
    pub cop2: fn(&mut ee_core::cpu::Cpu, u32, u32, usize, usize, usize),
    pub vcallms: fn(&mut ee_core::cpu::Cpu, u32, u32),
    pub ff: fn(&mut ee_core::cpu::Cpu, u32, u32) -> bool,
}

/// One recompiled set: the level it belongs to (`u32::MAX`: none) and its functions.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Set {
    pub level: u32,
    pub len: usize,
    pub fns: *const crate::rec::Fn,
}

/// What the library hands out. Read `magic`, `abi`, the texts and `shape` first; the rest only when they are right.
#[repr(C)]
pub struct Offer {
    pub magic: u64,
    pub abi: u32,
    pub disc: u32,
    pub rustc: *const u8,
    pub rustc_len: usize,
    pub shape: Shape,
    pub sources: u64,
    /// The engine's own mark for the shape and the text of its VU1 types.
    pub vu1_shape: usize,
    pub sets: *const Set,
    pub nsets: usize,
    pub skin_ff: fn(&mut Cpu, u32) -> bool,
    pub vu0_exec: fn(&mut Cpu, usize) -> Result<u64, String>,
    pub vu0_check: fn(&mut Cpu),
    pub vu1: *const u8,
    pub vu1_len: usize,
}
// SAFETY: plain addresses of statics.
unsafe impl Sync for Offer {}
unsafe impl Send for Offer {}

/// The library's one export, `rac3_game_open`: the exe's slow paths and its disc go in, the offer comes out.
pub type Open = unsafe extern "C" fn(&'static Slow, u32) -> *const Offer;
pub const OPEN: &[u8] = b"rac3_game_open\0";

static LOADED: OnceLock<&'static Offer> = OnceLock::new();

#[inline(always)]
pub(crate) fn loaded() -> Option<&'static Offer> {
    if cfg!(feature = "split") { LOADED.get().copied() } else { None }
}

/// The exe's side: checks the offer and registers its sets. `vu1_shape`: the engine's mark. Err: the reason, for the player's box.
///
/// # Safety
/// `o` is null or what `Open` of a library gave that stays loaded for good.
pub unsafe fn adopt(o: *const Offer, vu1_shape: usize) -> Result<&'static Offer, String> {
    // SAFETY: the caller's; the first four fields have a fixed form in every version.
    let o: &'static Offer = unsafe { o.as_ref() }.ok_or("the library gave nothing")?;
    if o.magic != MAGIC || o.abi != ABI {
        return Err(format!("it is of another version ({:#x}, {})", o.magic, o.abi));
    }
    // SAFETY: a static text of the library.
    let rustc = unsafe { std::slice::from_raw_parts(o.rustc, o.rustc_len.min(400)) };
    if rustc != RUSTC.as_bytes() {
        return Err(format!("it was made with another compiler: {} (this game: {RUSTC})", String::from_utf8_lossy(rustc)));
    }
    if o.shape != shape() || o.sources != SOURCES || o.vu1_shape != vu1_shape {
        return Err("it belongs to an older or newer version of the game".into());
    }
    if o.disc != crate::ver::disc() as u32 {
        return Err("it was made from another disc".into());
    }
    // SAFETY: checked above; statics of a library that stays loaded.
    for s in unsafe { std::slice::from_raw_parts(o.sets, o.nsets) } {
        let fns: &'static [crate::rec::Fn] = unsafe { std::slice::from_raw_parts(s.fns, s.len) };
        crate::rec::register_at((s.level != u32::MAX).then_some(s.level), fns);
    }
    let _ = LOADED.set(o);
    Ok(o)
}

/// The library's side: this crate's sets (after the facade's `register()`) as rows.
pub fn own_sets() -> Vec<Set> {
    crate::rec::all_sets().into_iter().map(|(l, f)| Set { level: l.unwrap_or(u32::MAX), len: f.len(), fns: f.as_ptr() }).collect()
}

pub fn skin_ff(c: &mut Cpu, pc: u32) -> bool {
    c.skin_ff(pc)
}
pub fn vu0_exec(c: &mut Cpu, pc: usize) -> Result<u64, String> {
    c.vu0_exec(pc)
}
pub fn vu0_check(c: &mut Cpu) {
    c.vu0_aot_check()
}

/// The exe's twelve slow paths.
#[cfg(not(feature = "library"))]
pub static SLOW: Slow = {
    use crate::rec::*;
    Slow {
        cold_entry: ee_core_cold_entry, run_hand: ee_core_run_hand, poll_slow: ee_core_poll_slow, hw: ee_core_hw, slow: ee_core_slow, call_dyn: ee_core_call_dyn, tail: ee_core_tail,
        vblank_hook: ee_core_vblank_hook, exec: ee_core_exec, cop2: ee_core_cop2, vcallms: ee_core_vcallms, ff: ee_core_ff,
    }
};
