//! [b33 WATER2] VU1's EFU (elementary function unit) for the interpreter (child module of `vu1`): ESADD, ERSADD, ELENG, ERLENG,
//! EATANxy, EATANxz, ESUM, ERCPR, ESQRT, ERSQRT, ESIN, EATAN, EEXP start a computation whose result lands in the P register
//! (`vi[P]`) `latency` cycles later; a new EFU op and WAITP stall until the one in flight is done; MFP copies the last finished P
//! into a VF register (it does not wait). Semantics and latencies as PCSX2's VU interpreter (VUops.cpp `_vuESADD` ...).
//!
//! Why [C, R&C3 b33 WATER2]: Florana's lake (moby class 0xb37, draw 0x310838) is drawn by its own VU1 program (whole hash
//! 0xd1ee82734fee5a74, MSCAL 0) whose wave loop uses ESUM / ESADD / MFP; the interpreter stopped there with "unknown VU lower
//! 81e03f7e", so the program kicked only its first, empty tag and the lake was missing in the PS2 picture too.
//!
//! Off by default (a pack's choice, `set_on`): R&C1 / R&C2 keep their old behaviour bit for bit (an EFU op is an error there).
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

static ON: AtomicBool = AtomicBool::new(false);

/// The pack runs EFU ops (R&C3). Default off.
pub fn set_on(on: bool) {
    ON.store(on, Relaxed);
}

#[inline]
pub(super) fn on() -> bool {
    ON.load(Relaxed)
}

/// The P register's index in `Vu1::vi` (PCSX2 REG_P; Q is 22, I 21, R 20).
pub(super) const P: usize = 23;
/// Lower special op ids (`x` = bits 0..1 | bits 6..10 << 2 of a 0x40 op with bits 2..5 = 0xf).
pub(super) const MFP: u32 = 0x64;
pub(super) const WAITP: u32 = 0x7b;

/// Is special op `x` an EFU computation (reads fs, writes P later)?
#[inline]
pub(super) fn is_op(x: u32) -> bool {
    matches!(x, 0x70..=0x76 | 0x78..=0x7a | 0x7c..=0x7e)
}

/// The P result and the latency of EFU op `x` on `s` (fs; `fsf` the lane of the one-lane ops).
pub(super) fn eval(x: u32, s: [u32; 4], fsf: usize) -> (u32, u64) {
    let f = |l: usize| super::fz(s[l]);
    let sq3 = || f(0) * f(0) + f(1) * f(1) + f(2) * f(2);
    let (p, lat) = match x {
        0x70 => (sq3(), 11),
        0x71 => (inv(sq3()), 18),
        0x72 => (root(sq3()), 18),
        0x73 => (inv(root(sq3())), 24),
        0x74 => (if f(0) != 0.0 { f(1).atan2(f(0)) } else { 0.0 }, 54),
        0x75 => (if f(0) != 0.0 { f(2).atan2(f(0)) } else { 0.0 }, 54),
        0x76 => (f(3) + f(2) + f(1) + f(0), 12),
        0x78 => (root(f(fsf)), 12),
        0x79 => (inv(root(f(fsf))), 18),
        0x7a => (inv(f(fsf)), 12),
        0x7c => (f(fsf).sin(), 29),
        0x7d => (f(fsf).atan(), 54),
        _ => ((-f(fsf)).exp(), 44),
    };
    (super::fout(p), lat)
}

/// 1 / p, 0 stays 0 (PCSX2: `if (p != 0) p = 1 / p`).
fn inv(p: f32) -> f32 {
    if p != 0.0 { 1.0 / p } else { p }
}

/// sqrt of p >= 0, a negative p stays (PCSX2: `if (p >= 0) p = sqrt(p)`).
fn root(p: f32) -> f32 {
    if p >= 0.0 { p.sqrt() } else { p }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(v: f32) -> u32 {
        v.to_bits()
    }

    #[test]
    fn efu_esum_esadd_values() {
        let s = [w(1.0), w(2.0), w(3.0), w(4.0)];
        assert_eq!(eval(0x76, s, 0), (w(10.0), 12));
        assert_eq!(eval(0x70, s, 0), (w(14.0), 11));
        assert_eq!(eval(0x7a, s, 1), (w(0.5), 12));
        assert_eq!(eval(0x7a, [0; 4], 0).0, 0);
        assert_eq!(eval(0x78, s, 3), (w(2.0), 12));
    }

    #[test]
    fn efu_ops_set() {
        assert!(is_op(0x70) && is_op(0x76) && is_op(0x7e));
        assert!(!is_op(0x77) && !is_op(WAITP) && !is_op(0x7f) && !is_op(MFP) && !is_op(0x6c));
    }
}
