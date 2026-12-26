//! Debug only (R&C3 R3G): RAC_GS_TRXLOG=1 prints every TRXDIR 1 / 2 transfer (and a count of TRXDIR 0 per picture) and, once per
//! picture and key, each textured prim's TEX0 / FRAME / ALPHA pair: which buffer a frame-grab effect reads and where it draws.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

#[inline]
pub(super) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("RAC_GS_TRXLOG").is_some())
}

static UPS: AtomicU64 = AtomicU64::new(0);
static SEEN: Mutex<(u64, Vec<(u64, u64, u64, u64)>)> = Mutex::new((0, Vec::new()));

fn frame() -> u64 {
    super::primlog::frame_now()
}

pub(super) fn trx(dir: u64, bb: u64, pos: u64, rr: u64) {
    if dir == 0 {
        UPS.fetch_add(1, Relaxed);
        return;
    }
    eprintln!(
        "trxlog f{} dir {dir} sbp {:#x} sbw {} spsm {:#x} dbp {:#x} dbw {} dpsm {:#x} s({},{}) d({},{}) {}x{} ups {}",
        frame(),
        bb & 0x3fff,
        (bb >> 16) & 0x3f,
        (bb >> 24) & 0x3f,
        (bb >> 32) & 0x3fff,
        (bb >> 48) & 0x3f,
        (bb >> 56) & 0x3f,
        pos & 0x7ff,
        (pos >> 16) & 0x7ff,
        (pos >> 32) & 0x7ff,
        (pos >> 48) & 0x7ff,
        rr & 0xfff,
        (rr >> 32) & 0xfff,
        UPS.load(Relaxed)
    );
}

/// An upload gave a download back (gs/download.rs); printed for the first 64 only.
pub(super) fn restore(bb: u64) {
    static N: AtomicU64 = AtomicU64::new(0);
    if N.fetch_add(1, Relaxed) < 64 {
        eprintln!("trxlog f{} restore dbp {:#x} dbw {} dpsm {:#x}", frame(), (bb >> 32) & 0x3fff, (bb >> 48) & 0x3f, (bb >> 56) & 0x3f);
    }
}

pub(super) fn prim(tex0: u64, frame_reg: u64, alpha: u64, at: u64, xy: (u16, u16)) {
    let Ok(mut s) = SEEN.lock() else { return };
    let f = frame();
    if s.0 != f {
        s.0 = f;
        s.1.clear();
    }
    let k = (if at & 0x10 != 0 { tex0 & 0x3_ffff_ffff } else { u64::MAX }, frame_reg, alpha, at & 0x7ff);
    if s.1.len() < 200 && !s.1.contains(&k) {
        s.1.push(k);
        eprintln!("trxlog f{f} prim at {:#x} tex0 {:#x} frame {frame_reg:#x} alpha {alpha:#x} xy0 ({},{})", at & 0x7ff, k.0, xy.0 >> 4, xy.1 >> 4);
    }
}
