//! Cover draws of the overlay. In overlay mode (`overlay.rs`) the native picture draws the water program's surfaces itself
//! (`water.rs`: R&C2's water, R&C3's water and its dust clouds), under the overlay. The PS2 blends such a surface over the effects
//! drawn before it: level 29 of R&C3 hides the lower part of a far beam of light (a PATH2 world layer) behind its dust clouds;
//! with the beam in the overlay, on top of the native clouds, it showed down to the ground [C: runs r29px1 / r29px2, RAC_GSPIX
//! 210,340: the PS2 lays about twenty cloud sprites (VU1 program 10, ALPHA 0x44, TEST 0x513f1) over the beam's two draws].
//!
//! With the switch on (`set_on`, a pack's choice; off for every other game) the water program also RUNS in overlay mode, as a
//! cover segment (`overlay::VifOverlay::exec`): its prims touch only the overlay pixels that hold an effect at or behind their
//! depth (the pixel's voted depth, `ovl_vote.rs`) and blend into them as on the PS2, with the source colour scaled by the pixel's
//! covered share; the see-through share and the depth stay (`Ctx::ocover`, gs_raster.rs). Why that is the PS2's result: with C
//! the pixel's premultiplied colour, T its see-through share and bg the native picture under it, the PS2 shows
//! blend(Cs, C + T bg) and the window shows C' + T blend(Cs, bg); every GS blend is linear in Cs and in Cd, so
//! C' = blend(Cs (1 - T), C). A prim is cut to the box of the effect prims drawn before it in the field (`Gs::cover_box`), so a
//! field without effects pays nothing for its clouds. The front layer (`gs_front.rs`) is not covered.
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

static ON: AtomicBool = AtomicBool::new(false);

/// The pack wants cover draws (R&C3). Find-out switch `RAC_OVLCOVER=0`: off.
pub fn set_on(on: bool) {
    ON.store(on && std::env::var("RAC_OVLCOVER").map_or(true, |v| v.trim() != "0"), Relaxed);
}

pub fn on() -> bool {
    ON.load(Relaxed)
}

/// [b75 GD2, G7] Does a cover prim with GS TEST `test` also cover an effect pixel IN FRONT of it? Yes for a fog sprite (alpha test NEVER,
/// AFAIL FB_ONLY: it draws colour and never Z): on the PS2 such a sprite is tested against the Z buffer only, and an effect drawn before
/// it without a Z write (an additive glow) does not stop it, so the PS2 lays the haze over the glow in draw order. The cover prim reaches
/// `cover_share` only after its own GS Z test against what DID write Z in the overlay (effects, the GS-drawn models, the front layer's
/// moby depth), so the voted depth no longer has to be in front of it. R&C3 level 9 skydive (q0032 field 30, 0x1e00 pixel 270,219): the
/// red glow (TEX0 0x800658a5993072c9, ALPHA 0x48, z 44275, no Z write) lies under two dive-haze sprites (TEX0 0x80065b25dd30b2dd,
/// TEST 0x513f1, z 13040 / 22247) that the voted-depth rule left out, so the glow showed as a saturated red disc over the native haze
/// [C: runs b75GD2_g7_0032_pyc / _pyn, RAC_GSPIX 270,219]. Only with cover draws on (R&C3); `RAC_COVER_FOG=0` = the voted-depth rule.
#[inline]
pub fn fog_over_fx(test: u64) -> bool {
    static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    test & 0xf == 1 && (test >> 12) & 3 == 1 && !*OFF.get_or_init(|| std::env::var("RAC_COVER_FOG").is_ok_and(|v| v.trim() == "0"))
}

/// The union of two pixel boxes (x0, y0, x1, y1 inclusive); None = no box yet.
pub fn join(a: Option<[i16; 4]>, b: [i16; 4]) -> [i16; 4] {
    a.map_or(b, |a| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])])
}

/// The part of box `b` inside `a`, None when they do not meet (or there is no `a`).
pub fn meet(a: Option<[i16; 4]>, b: [i16; 4]) -> Option<[i16; 4]> {
    let a = a?;
    let m = [a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])];
    (m[0] <= m[2] && m[1] <= m[3]).then_some(m)
}

/// Consecutive cover primitives can change RGB but never the voted
/// effect depth (gs_raster::cover_share). Avoid walking a water or cloud
/// triangle for every layer of an empty tile. A non-cover draw can add
/// new votes, so it ends the run even if it looks transparent.
#[derive(Default)]
pub(super) struct Tile {
    checked: usize,
    empty: bool,
}

impl Tile {
    /// Safety: a nonzero cover depth pointer is the start of the 1024²
    /// vote plane. The calling worker owns exactly this tile for this job.
    #[inline]
    pub(super) unsafe fn skip(&mut self, cover: bool, depth: usize, x: i32, y: i32) -> bool {
        if !cover {
            self.checked = 0;
            return false;
        }
        if depth == 0 { return true; }
        if depth != self.checked {
            self.checked = depth;
            self.empty = unsafe { empty_tile(depth as *const u32, x, y) };
        }
        self.empty
    }
}

unsafe fn empty_tile(depth: *const u32, x: i32, y: i32) -> bool {
    use super::{gs_raster::TS, ovl_vote::SPACE};
    debug_assert!((0..=1024-TS).contains(&x) && (0..=1024-TS).contains(&y));
    for row in y..y+TS {
        // Only borrow this worker's row span. Neighbouring tiles can still be writing.
        let votes = unsafe { std::slice::from_raw_parts(depth.add((row * 1024 + x) as usize), TS as usize) };
        if votes.iter().any(|&v| v != 0 && v < SPACE) { return false; }
    }
    true
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_empty_cover_tiles_skip_and_a_new_layer_ends_the_run() {
        use super::super::{gs_raster::TS, ovl_vote::{PLANE, SPACE}};
        let mut v = vec![0u32; PLANE];
        let last = PLANE - 1;
        v[last] = u32::MAX; // HUD
        v[last - 1] = SPACE;
        v[last - TS as usize] = 50; // adjacent tile
        let mut tile = super::Tile::default();
        let corner = 1024-TS;
        let z = v.as_ptr() as usize;
        unsafe {
            assert!(tile.skip(true, z, corner, corner));
            assert!(tile.skip(true, z, corner, corner));
            assert!(!tile.skip(false, z, corner, corner));
            v[last] = 1;
            assert!(!tile.skip(true, z, corner, corner));
            assert!(!tile.skip(false, 0, corner, corner));
        }
    }


    use super::*;

    #[test]
    fn boxes_join_and_meet() {
        assert_eq!(join(None, [3, 4, 5, 6]), [3, 4, 5, 6]);
        assert_eq!(join(Some([3, 4, 5, 6]), [0, 5, 4, 9]), [0, 4, 5, 9]);
        assert_eq!(meet(None, [0, 0, 9, 9]), None);
        assert_eq!(meet(Some([3, 4, 5, 6]), [0, 0, 9, 9]), Some([3, 4, 5, 6]));
        assert_eq!(meet(Some([3, 4, 5, 6]), [5, 6, 9, 9]), Some([5, 6, 5, 6]));
        assert_eq!(meet(Some([3, 4, 5, 6]), [6, 0, 9, 9]), None);
    }
}
