//! R&C3 movies: the host's FlushCache callback. Every R&C3 code image (the front end and EACH level) carries its own copy of the
//! movie player (our notes), at a different address per image. The pack finds the copies when code is made runnable:
//! FlushCache / iFlushCache (hle.rs) calls `flushed` before the oracle rebuilds its table, so a hook the pack registers there is
//! installed with the code that just arrived (rac-rs/src/rac3/movie.rs).
//!
//! b74 V gate: R&C3 calls FlushCache ~17 times per field to write data back for DMA (mode 0), and the pack's search (all its hook
//! finders) ran at each (15.6 % of Aquatos' busy ee time with the table check). New code becomes runnable only through an
//! instruction-cache flush (mode != 0: the loader's), so the search runs at every flush with mode != 0, at the first flush after
//! every table build (`rec::builds`: overlay loads, state starts) and at the first flush of the process; a data-only flush of the
//! same code image skips it. A state start calls the pack directly (rac3/game.rs). RAC3_FLUSH_GATE=0 = the search at every flush
//! (build 73); RAC3_FLUSH_GATE=log prints the gate's counts per mode at the pack's exit report (`report`).
use crate::cpu::Cpu;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

static ON_FLUSH: std::sync::OnceLock<fn(&mut Cpu)> = std::sync::OnceLock::new();

/// Sets the FlushCache callback (once per process; only the R&C3 pack sets one).
pub fn on_flush(f: fn(&mut Cpu)) {
    let _ = ON_FLUSH.set(f);
}

/// 0 = off (search at every flush), 1 = on, 2 = on with counts.
fn gate() -> u8 {
    static G: std::sync::OnceLock<u8> = std::sync::OnceLock::new();
    *G.get_or_init(|| match std::env::var("RAC3_FLUSH_GATE").as_deref() {
        Ok("0") | Ok("off") => 0,
        Ok("log") => 2,
        _ => 1,
    })
}

/// `rec::builds` at the last search + 1 (0: no search yet).
static LAST_BUILD: AtomicU64 = AtomicU64::new(0);
/// Counts: [flushes, searches] per mode 0 / 1 / 2 / other.
static COUNTS: [[AtomicU64; 2]; 4] = [const { [const { AtomicU64::new(0) }; 2] }; 4];

/// FlushCache / iFlushCache ran (hle.rs) with cache mode `mode`: the host's callback, if any (gated, see the module doc).
pub(crate) fn flushed(c: &mut Cpu, mode: u32) {
    let Some(f) = ON_FLUSH.get() else { return };
    let g = gate();
    let b = crate::rec::builds() + 1;
    let run = g == 0 || mode != 0 || LAST_BUILD.load(Relaxed) != b;
    if g == 2 {
        let k = (mode as usize).min(3);
        COUNTS[k][0].fetch_add(1, Relaxed);
        if run {
            COUNTS[k][1].fetch_add(1, Relaxed);
        }
    }
    if run {
        LAST_BUILD.store(b, Relaxed);
        f(c);
    }
}

/// RAC3_FLUSH_GATE=log: the counts as one line (empty otherwise).
pub fn report() -> String {
    if gate() != 2 {
        return String::new();
    }
    let n = |k: usize, i: usize| COUNTS[k][i].load(Relaxed);
    format!("rac3 flush gate: mode 0 {} flushes / {} searches, mode 1 {} / {}, mode 2 {} / {}, other {} / {}", n(0, 0), n(0, 1), n(1, 0), n(1, 1), n(2, 0), n(2, 1), n(3, 0), n(3, 1))
}
