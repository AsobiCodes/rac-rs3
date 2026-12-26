//! [b32 TB] The grabbed picture without what is drawn over it (game-neutral, opt-in: a pack calls `set_cut` / `set_area`; default off).
//!
//! A frozen-screen menu (grab.rs) is a picture the EE uploads into the draw buffer (IMAGE tags into the grab area), then the dimming
//! sprite and the menu drawn over it. R&C3's title is such a frame: the 3D tunnel is the upload, the retail menu is what follows. With the
//! cut set for a field the GS is fed up to the end of the LAST upload into the area only, so the picture is the backdrop alone.
use super::grab::Grab;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};

static RING: [AtomicU64; 64] = [const { AtomicU64::new(0) }; 64];
static NOW: AtomicBool = AtomicBool::new(false);
static AREA: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];

/// The area whose last upload ends the picture (a pack's `Grab`).
pub fn set_area(a: Grab) {
    AREA[0].store(a.base, Relaxed);
    AREA[1].store(a.blocks, Relaxed);
    AREA[2].store(a.psm, Relaxed);
}

/// EE field `field` (>= 1) is to be drawn without what follows the grab's upload (`on`) or not.
pub fn set_cut(field: u64, on: bool) {
    RING[(field % 64) as usize].store(field << 1 | on as u64, Relaxed);
}

/// The GS thread, before it draws EE field `field`.
pub fn apply(field: u64) {
    NOW.store(RING[(field % 64) as usize].load(Relaxed) == field << 1 | 1, Relaxed);
}

/// The qword index (exclusive) up to which this field is fed, when the cut is on for it and the field uploads into the area.
pub fn limit(qs: &[u128]) -> Option<usize> {
    if !NOW.load(Relaxed) {
        return None;
    }
    let area = Grab { base: AREA[0].load(Relaxed), blocks: AREA[1].load(Relaxed), psm: AREA[2].load(Relaxed) };
    last_upload_end(qs, &area)
}

/// The end (exclusive qword index) of the last IMAGE packet whose BITBLTBUF destination is in `area` (None = no such packet).
pub fn last_upload_end(qs: &[u128], area: &Grab) -> Option<usize> {
    let (mut i, mut bb, mut end) = (0usize, 0u64, None);
    while i < qs.len() {
        let (lo, hi) = (qs[i] as u64, (qs[i] >> 64) as u64);
        let nloop = (lo & 0x7fff) as usize;
        let flg = lo >> 58 & 3;
        let nreg = ((lo >> 60) & 15) as usize;
        let nreg = if nreg == 0 { 16 } else { nreg };
        let body = match flg {
            0 => nloop * nreg,
            1 => (nloop * nreg).div_ceil(2),
            _ => nloop,
        };
        if flg == 0 && (0..nreg).all(|r| hi >> (4 * r) & 15 == 14) {
            for k in 0..nloop * nreg {
                if let Some(q) = qs.get(i + 1 + k) {
                    if (*q >> 64) as u64 & 0xff == 0x50 {
                        bb = *q as u64; // BITBLTBUF
                    }
                }
            }
        }
        if flg == 2 && area.hit((bb >> 32 & 0x3fff) as u32, (bb >> 56 & 0x3f) as u32) {
            end = Some((i + 1 + body).min(qs.len()));
        }
        i += 1 + body;
    }
    end
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tag(nloop: u64, flg: u64, nreg: u64, regs: u64) -> u128 {
        ((regs as u128) << 64) | (nloop | 1 << 15 | flg << 58 | nreg << 60) as u128
    }
    fn bitbltbuf(dbp: u64, psm: u64) -> u128 {
        (0x50u128 << 64) | (dbp << 32 | psm << 56) as u128
    }

    #[test]
    fn cut_is_the_end_of_the_last_upload_into_the_area() {
        let a = Grab { base: 0x1e00, blocks: 0xe00, psm: 1 };
        let mut qs = vec![tag(1, 0, 1, 14), bitbltbuf(0x1e00, 1), tag(2, 2, 0, 0), 0, 0, tag(1, 0, 1, 14), bitbltbuf(0x3000, 1), tag(1, 2, 0, 0), 0, tag(1, 0, 1, 14), 0];
        assert_eq!(last_upload_end(&qs, &a), Some(5));
        qs[1] = bitbltbuf(0x1e00, 2);
        assert_eq!(last_upload_end(&qs, &a), None);
    }
}
