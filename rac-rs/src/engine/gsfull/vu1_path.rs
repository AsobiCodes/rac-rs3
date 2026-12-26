//! Find-out trace of the VU1 interpreter (no effect unless set): `RAC_VU1PATH=50` (hex start address) with `VU1AOT=0` prints one
//! line per run that starts there: the number of XGKICKs and the taken-branch targets in order of first use with their counts.
//! `RAC_VU1PATH_MAX=N` caps the lines (default 400). Two runs of the same model that differ in what they draw differ in this line.
use std::cell::RefCell;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::OnceLock;

fn start_addr() -> Option<usize> {
    static A: OnceLock<Option<usize>> = OnceLock::new();
    *A.get_or_init(|| std::env::var("RAC_VU1PATH").ok().and_then(|v| usize::from_str_radix(v.trim(), 16).ok()))
}

thread_local! {
    static PATH: RefCell<Option<Vec<(usize, u32)>>> = const { RefCell::new(None) };
}

/// A run starts at `start`: traced when it is the asked address.
pub(super) fn begin(start: usize) {
    if start_addr() == Some(start) {
        PATH.with(|p| *p.borrow_mut() = Some(Vec::new()));
    }
}

/// A branch to `target` was taken.
#[inline]
pub(super) fn note(target: usize) {
    if start_addr().is_none() {
        return;
    }
    PATH.with(|p| {
        if let Some(v) = p.borrow_mut().as_mut() {
            match v.iter_mut().find(|e| e.0 == target) {
                Some(e) => e.1 += 1,
                None => v.push((target, 1)),
            }
        }
    });
}

/// The run ended after `kicks` XGKICKs; `vi` = the integer registers at the end.
pub(super) fn end(start: usize, kicks: u64, vi: &[u32; 32]) {
    let Some(v) = PATH.with(|p| p.borrow_mut().take()) else { return };
    static N: AtomicU32 = AtomicU32::new(0);
    static MAX: OnceLock<u32> = OnceLock::new();
    let max = *MAX.get_or_init(|| std::env::var("RAC_VU1PATH_MAX").ok().and_then(|v| v.parse().ok()).unwrap_or(400));
    if N.fetch_add(1, Ordering::Relaxed) >= max {
        return;
    }
    let path: Vec<String> = v.iter().map(|(t, n)| format!("{t:04x}x{n}")).collect();
    eprintln!("vu1path start {start:04x} kicks {kicks} vi10 {:04x} vi08 {:04x}: {}", vi[10] & 0xffff, vi[8] & 0xffff, path.join(" "));
}
