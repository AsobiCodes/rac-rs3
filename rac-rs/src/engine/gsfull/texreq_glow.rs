//! [b14 G] The RAW texel alpha of the textures texreq reads, for a pack whose game marks its glow sources by texel alpha above
//! 0x80 (R&C3: rac3/glow.rs, our notes "The retail glow (bloom) chain"; Clank's eyes are moby texels above 0x80). `read` keeps
//! alpha doubled and clamped (0x80 = 255), so "above 0x80" is lost there; this keeps the plane next to it. Off unless a pack calls
//! `set_on(true)` (R&C1 / R&C2 never do: no cost, no change).
use super::super::gs_mem::{clut_read, luts, rd_px, unpack_col};
use super::HAVE;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

static ON: AtomicBool = AtomicBool::new(false);
/// TEX0 -> (`raw_hash` of the read, its raw alpha plane when a texel is above 0x80).
static GLOW: Mutex<Option<HashMap<u64, (u64, Option<Arc<Vec<u8>>>)>>> = Mutex::new(None);

/// Keeps the raw alpha plane of every texture read from now on (a pack switch).
pub fn set_on(on: bool) {
    ON.store(on, Ordering::Relaxed);
}

#[inline]
pub(super) fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// A new level: every plane is forgotten (as the held textures).
pub(super) fn clear() {
    if let Ok(mut g) = GLOW.lock() {
        *g = None;
    }
}

/// The raw texel alpha of `t` (as the GS reads it: 0x80 = opaque) when any texel is above 0x80 and the held texture is the read
/// this plane came from; None otherwise.
pub fn alpha(t: u64) -> Option<Arc<Vec<u8>>> {
    let raw = HAVE.lock().ok()?.as_ref()?.get(&t)?.raw;
    GLOW.lock().ok()?.as_ref()?.get(&t).filter(|e| e.0 == raw)?.1.clone()
}

/// Stores the plane of a fresh decode of `t` (VRAM bytes hash `raw`). SAFETY: as `texreq::read`.
pub(super) unsafe fn note(m: *const u8, t: u64, raw: u64) {
    // SAFETY: the caller's contract (as `texreq::read`).
    let plane = unsafe { read_alpha(m, t) }.filter(|a| a.iter().any(|&x| x > 0x80)).map(Arc::new);
    if let Ok(mut g) = GLOW.lock() {
        g.get_or_insert_with(HashMap::new).insert(t, (raw, plane));
    }
}

/// The raw alpha byte of every texel of `t` (`texreq::read`'s formats; TCC 0 or another format: None, no texel alpha reaches the
/// frame). SAFETY: as `texreq::read`.
unsafe fn read_alpha(m: *const u8, t: u64) -> Option<Vec<u8>> {
    let f = |sh: u32, bits: u32| ((t >> sh) & ((1 << bits) - 1)) as u32;
    let (tbp, tbw, psm) = (f(0, 14), f(14, 6), f(20, 6));
    let (w, h) = (1u32 << f(26, 4).min(10), 1u32 << f(30, 4).min(10));
    let (tcc, cbp, cpsm, csa) = (f(34, 1), f(37, 14), f(51, 4), f(56, 5));
    if tcc == 0 || !matches!(psm, 0x00 | 0x13 | 0x14 | 0x1b | 0x24 | 0x2c) {
        return None;
    }
    let t4 = matches!(psm, 0x14 | 0x24 | 0x2c);
    let mut clut = [[0u8; 4]; 512];
    let texa = 0x80 | 0x80 << 32;
    if psm != 0x00 {
        // SAFETY: the caller's contract (as `texreq::read`).
        unsafe { clut_read(m, &mut clut, cbp, if cpsm & 2 != 0 { 0x02 } else { 0x00 }, t4, csa as usize * 16, texa) };
    }
    let l = luts();
    let mut out = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        for x in 0..w {
            // SAFETY: the caller's contract (as `texreq::read`); PSMCT32's psm is 0.
            let px = unsafe { rd_px(m, l, psm, tbp, tbw, x, y) };
            out.push(match psm {
                0x00 => unpack_col(0, px, texa)[3],
                0x13 | 0x1b => clut[px as usize & 0xff][3],
                _ => clut[csa as usize * 16 + (px as usize & 0xf)][3],
            });
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A PSMCT32 texture in VRAM: `read_alpha` gives the raw alpha byte of each texel; TCC 0 gives none.
    #[test]
    fn read_alpha_gives_the_raw_bytes() {
        let mut vram = vec![0u8; super::super::super::gs_mem::VRAM_SIZE];
        // TEX0: TBP 0x3f00 (far from other tests' words), TBW 1, PSMCT32, 2 x 1 (TW 1, TH 0), TCC 1.
        let t: u64 = 0x3f00 | 1 << 14 | 1 << 26 | 1 << 34;
        let l = luts();
        for (x, a) in [(0u32, 0x80u32), (1, 0x90)] {
            // SAFETY: the buffer is the whole VRAM.
            unsafe { super::super::super::gs_mem::wr_px(vram.as_mut_ptr(), l, 0, 0x3f00, 1, x, 0, a << 24 | 0x30_20_10) };
        }
        // SAFETY: the buffer is the whole VRAM.
        let a = unsafe { read_alpha(vram.as_ptr(), t) }.unwrap();
        assert_eq!(a, vec![0x80, 0x90]);
        // SAFETY: as above.
        assert_eq!(unsafe { read_alpha(vram.as_ptr(), t & !(1 << 34)) }, None, "TCC 0");
    }
}
