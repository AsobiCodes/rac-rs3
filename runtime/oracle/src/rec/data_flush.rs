//! [b159 R2-2] FlushCache(0) = the data cache is written back before a DMA transfer. It announces no code, so it starts no check of the
//! recompiled table (hle.rs). ORACLE_REC_CHECK=1 (test only) proves that: every data flush compares the table with RAM by the
//! definition (`Table::stale_ref`, slow, changes nothing).
//!
//! A stale table at ONE data flush is right: the program loop of the games copies the next program, then calls FlushCache(0),
//! FlushCache(2) and jumps (R&C1 0x12d9d8, R&C2 0x131df8). Still stale at the NEXT data flush, with no code flush between, is looked at
//! closer: a rebuild that would change the sets or hands in use means that code came in unannounced: panic. Plain data on the
//! place of another level's function entry makes the table stale too, but changes nothing.
use super::{level_key, loader, rebuild_check, Table};
use crate::cpu::Cpu;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// icount + 1 of the first data flush that found the table stale, 0 = none. Used only with ORACLE_REC_CHECK=1.
static OWED: AtomicU64 = AtomicU64::new(0);

/// A code flush was checked (`Cpu::rec_flushed`): nothing is owed.
#[inline]
pub(super) fn code_checked() {
    OWED.store(0, Relaxed);
}

impl Cpu {
    /// FlushCache(0) ran. Nothing to do outside the check run.
    #[inline]
    pub(crate) fn rec_data_flushed(&mut self) {
        if rebuild_check() {
            self.data_flush_proof();
        }
    }

    #[inline(never)]
    fn data_flush_proof(&self) {
        let Some(t) = self.rec.as_ref() else { return };
        // A level or loader change not yet seen is the vblank callback's rebuild (lib.rs), as in `rec_flushed`.
        if t.level != level_key(&self.mem) || t.loader != loader(&self.mem) || !t.stale_ref(&self.mem) {
            OWED.store(0, Relaxed);
            return;
        }
        let first = OWED.swap(self.icount + 1, Relaxed);
        if first == 0 {
            return;
        }
        let n = Table::build(&self.mem, level_key(&self.mem));
        if n.level != t.level || n.loader != t.loader {
            return;
        }
        if let Some(d) = t.check_diff(&n) {
            panic!(
                "rec_check: code changed without a code flush: stale at the data flushes of icount {} and {}, ra {:#x}, level {} loader {}: {d}; {}",
                first - 1,
                self.icount,
                self.g(31) as u32,
                t.level,
                t.loader,
                t.stale_report(&self.mem)
            );
        }
    }
}
