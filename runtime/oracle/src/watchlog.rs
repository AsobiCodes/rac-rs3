//! Find-out log: ORACLE_WATCHLOG=N prints the registers at the first N hits of the watched pcs (`Cpu::add_watch`: ORACLE_WATCH,
//! or a pack's own switch). Interpreted code only (the interpreter tests `stub_bits` at every step).
use std::sync::atomic::{AtomicI64, Ordering::Relaxed};

static LEFT: AtomicI64 = AtomicI64::new(-1);

fn left() -> i64 {
    let n = LEFT.load(Relaxed);
    if n != -1 {
        return n;
    }
    let n = std::env::var("ORACLE_WATCHLOG").ok().and_then(|v| v.trim().parse::<i64>().ok()).unwrap_or(0).max(0);
    LEFT.store(n, Relaxed);
    n
}

/// One line with all 32 registers (128 bits where the upper half is set) for a hit of the watched `pc`.
pub fn hit(c: &crate::cpu::Cpu, pc: u32) {
    if left() <= 0 {
        return;
    }
    LEFT.fetch_sub(1, Relaxed);
    let r = &c.core().r;
    let names = ["zr", "at", "v0", "v1", "a0", "a1", "a2", "a3", "t0", "t1", "t2", "t3", "t4", "t5", "t6", "t7", "s0", "s1", "s2", "s3", "s4", "s5", "s6", "s7", "t8", "t9", "k0", "k1", "gp", "sp", "fp", "ra"];
    let mut s = format!("watch {pc:08x}");
    for i in 1..32 {
        let (lo, hi) = (r[i] as u64, (r[i] >> 64) as u64);
        if hi != 0 {
            s += &format!(" {}={:x}:{:x}", names[i], hi, lo);
        } else {
            s += &format!(" {}={:x}", names[i], lo);
        }
    }
    eprintln!("{s}");
}
