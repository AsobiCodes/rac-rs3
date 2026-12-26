//! The true frame alpha under the HUD part of an overlay field (the "mask plane"), for a screen wipe built from
//! destination-alpha passes. The overlay keeps an overlay pixel's see-through share where the PS2 keeps the frame's alpha
//! (`gs_raster.rs overlay_px`), so a pass that READS the frame alpha as a mask cannot be drawn from it; R&C2's only such pair (the
//! hover-board flame) is left out (`zlayer::is_dst_alpha_pass`).
//!
//! R&C3 level 35 (a Qwark vid-comic) closes a scene with a wipe in the shape of Qwark's head, three PATH2 draws at GS Z 33345
//! [C: runs l35w1g / l35w4g / l35w5g, RAC_GSPIX 20,300 / 150,400 / 250,200]:
//!   1. ALPHA 0x4a, TEST 0x31001, the whole screen: colour unchanged, frame alpha 0x80;
//!   2. ALPHA 0x44, TEST 0x31001, TEX0 0x80062ec62131317a, a square in the middle: black with alpha 0x80 outside the head, alpha 0
//!      (colour unchanged) inside it;
//!   3. ALPHA 0x54 = (Cs - Cd) Ad + Cd, TEST 0x53001 (colour only), black, the whole screen: black where the alpha is 0x80.
//! With 1 and 3 left out the native picture was black only inside the square of draw 2, the level showed left and right of it
//! [C: run l35w1n, native shot 88].
//!
//! With the switch on (`set_on`, a pack's choice; off for every other game) the HUD-class draws of an overlay field keep the alpha
//! the PS2's frame would hold in a plane of their own (0 = not written this field), a mask pass is drawn (it changes that plane
//! only) and a BLACK colour pass darkens the overlay pixel by that alpha: colour and see-through share x (1 - Ad). Black only: the
//! pass's texture is then no factor, so a pass that samples a copy of the frame (which the overlay does not hold) stays left out,
//! and so does a pixel whose alpha no draw of the field wrote.
//!
//! The LIT pass, Cs x Ad + Cd (ALPHA (0, 2, 1, 1)), reads the same alpha and is drawn from the plane for every overlay draw, an
//! effect's too. R&C3's Holoshield Glove draws each shield quad twice [C: Veldin, state l1_2640_w2, runs w2k_n2 (RAC2_OVLKIND) and
//! w2px_n2 (RAC_GSPIX 262,268)]: a mask pass (ALPHA 0x6a = (2, 2, 2, 1), TEST 0x51001, TEX0 0x80064c0599307264: colour unchanged,
//! frame alpha = texel alpha x vertex alpha, 0 outside the round dome) and the lit pass over the same vertices (ALPHA 0x58, TEX0
//! 0x80064e8599307278). Taken from the see-through share (255 over an empty pixel) the lit pass added Cs x 255 / 128 over the whole
//! quad: pink squares at twice the strength in place of the dome (0x00af5426 -> 0x14f85433 where the PS2 adds nothing). A pixel
//! whose alpha no draw of the field wrote holds the world's, which the game's alpha floor keeps at 0x80 (`our notes`).
use super::gs_raster::{atst_pass, Ctx};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

static ON: AtomicBool = AtomicBool::new(false);

/// A pack switches the mask plane on (R&C3).
pub fn set_on(on: bool) {
    ON.store(on, Relaxed);
}

pub(super) fn on() -> bool {
    ON.load(Relaxed)
}

static WORLD_FOG: AtomicBool = AtomicBool::new(false);

/// [b72 D] A pack (R&C3) switches on the world's fog register in an overlay field (`gs_overlay.rs set_seg`): the GS fog factor F of
/// a prim sent with XYZ2 (no F of its own) is the FOG register as the last XYZF2 left it, on the PS2 the last vertex of the world
/// programs; in an overlay field those programs never run, so F kept a stale 0 and every fogged (FGE) prim of the 3D part came out
/// fogged to black. Blackwater City's blast smoke (TEX0 0x8006a405dd30b524, AT 0x7c, ALPHA 0x8000000044, TEST 0x513f1) thus drew
/// Cs 0 over the fire where the PS2 draws vertex x texel (F ~255): the PS2's blue-grey haze over the fire was missing and the fire
/// showed as an opaque white disc [C: q103, runs b72D_cp / b72D_p11, RAC_GSPIX 150,263: PS2 0x01aeffff -> 0x19b0e3de, overlay
/// 0x80030303 -> 0x1b020202]. Off for R&C1 / R&C2.
pub fn set_world_fog(on: bool) {
    WORLD_FOG.store(on, Relaxed);
}

pub(super) fn world_fog() -> bool {
    WORLD_FOG.load(Relaxed)
}

/// The colour half of a destination-alpha pair: (Cs - Cd) Ad + Cd.
fn colour_pass(cx: &Ctx, abe: bool) -> bool {
    abe && (cx.ba, cx.bb, cx.bc, cx.bd) == (0, 1, 1, 1)
}

/// The lit half of a mask pair: Cs x Ad + Cd.
fn lit_pass(cx: &Ctx, abe: bool) -> bool {
    abe && (cx.ba, cx.bb, cx.bc, cx.bd) == (0, 2, 1, 1)
}

/// An overlay pixel with the mask plane on (`Ctx::om`; but for a lit pass an effect pixel is not its business). `c`: the source
/// colour and alpha, `old`: the overlay pixel, `v`: the pixel `shade` made. None = the pixel is not drawn; else the pixel to write
/// and, for a colour or lit pass, the frame alpha its see-through share follows (`ovl_keep`'s Ad).
#[inline]
pub(super) unsafe fn px(cx: &Ctx, abe: bool, c: [i32; 4], x: u32, y: u32, old: u32, v: u32) -> Option<(u32, Option<i32>)> {
    if lit_pass(cx, abe) && x < 1024 && y < 1024 {
        let p = (cx.om as *mut u16).add(y as usize * 1024 + x as usize);
        let ad = alpha_of(*p);
        let rgb_only = cx.ate && cx.afail == 3 && !atst_pass(cx, c[3]);
        let out = lit(old, v, c, ad, cx.fpsm == 0 && cx.fbmsk >> 24 == 0 && !rgb_only);
        *p = after(*p, cx.fpsm, cx.fbmsk, rgb_only, out);
        return Some((out, Some(ad)));
    }
    if cx.ozfx {
        // [b13 E3] An effect pixel is drawn by `shade` (its Ad already from the plane: `frame_alpha`), but the alpha it writes is
        // the frame's as for any draw: a later pass that reads Ad (an effect's mask + colour pair, a HUD wipe) sees it.
        if x < 1024 && y < 1024 {
            let p = (cx.om as *mut u16).add(y as usize * 1024 + x as usize);
            *p = after(*p, cx.fpsm, cx.fbmsk, cx.ate && cx.afail == 3 && !atst_pass(cx, c[3]), v);
        }
        return Some((v, None));
    }
    let colour = colour_pass(cx, abe);
    if x >= 1024 || y >= 1024 {
        return (!colour).then_some((v, None));
    }
    let p = (cx.om as *mut u16).add(y as usize * 1024 + x as usize);
    let (out, ad) = if colour {
        if *p == 0 || c[0] | c[1] | c[2] != 0 {
            return None;
        }
        let ad = dark(*p);
        (darken(old, v, ad), Some(ad))
    } else {
        (v, None)
    };
    *p = after(*p, cx.fpsm, cx.fbmsk, cx.ate && cx.afail == 3 && !atst_pass(cx, c[3]), out);
    Some((out, ad))
}

/// The frame alpha of a plane entry: the alpha a draw of the field wrote, else the world's 0x80 (the game's alpha floor).
fn alpha_of(entry: u16) -> i32 {
    if entry == 0 { 0x80 } else { entry as i32 - 1 }
}

/// [b13 E3] The frame alpha Ad that an overlay draw's blend and DATE read at (x, y) with the mask plane on: the plane's (the alpha a
/// draw of the field wrote there, else the world's 0x80). None without the plane (every game but R&C3) or outside it: the caller
/// keeps the see-through share T as before. Taken from T (255 over an empty pixel) an effect's (Cs - Cd) Ad + Cd drew 2 Cs - Cd
/// with T 0, an opaque near-white quad over its whole bounding box [I: the R3-7 white boxes] where the PS2 blends by the alpha its
/// frame holds. The blend is linear in Cd = P + T N (`gs_raster.rs ovl_keep`), so with the true Ad the overlay pixel is exact.
#[inline]
pub(super) unsafe fn frame_alpha(cx: &Ctx, x: u32, y: u32) -> Option<i32> {
    if cx.om == 0 || x >= 1024 || y >= 1024 {
        return None;
    }
    Some(alpha_of(*(cx.om as *const u16).add(y as usize * 1024 + x as usize)))
}

/// The plane's entry (alpha + 1) as the factor of a colour pass: 0..=128 (0x80 = all of the source).
fn dark(entry: u16) -> i32 {
    (entry as i32 - 1).min(128)
}

/// The overlay pixel `old` (premultiplied colour) after a black colour pass of strength `ad`; the top byte is `v`'s.
fn darken(old: u32, v: u32, ad: i32) -> u32 {
    let k = |s: u32| (((old >> s) & 0xff) as i32 * (128 - ad) >> 7) as u32;
    (v & 0xff00_0000) | k(0) | k(8) << 8 | k(16) << 16
}

/// The overlay pixel `old` after a lit pass of source `c` under the frame alpha `ad`: each channel gains Cs x Ad / 128. The top byte
/// is the alpha the PS2 writes (As x Ad / 128 + Ad) when the pass writes one (`alpha`), else `v`'s.
fn lit(old: u32, v: u32, c: [i32; 4], ad: i32, alpha: bool) -> u32 {
    let k = |s: u32, c: i32| (((old >> s) & 0xff) as i32 + (c * ad >> 7)).clamp(0, 255) as u32;
    let top = if alpha { ((c[3] * ad >> 7) + ad).clamp(0, 255) as u32 } else { v >> 24 };
    top << 24 | k(0, c[0]) | k(8, c[1]) << 8 | k(16, c[2]) << 16
}

/// The plane's entry after a pixel `v` was written into a frame of format `fpsm` under FBMSK `fbmsk`; `rgb_only`: the alpha test
/// failed with AFAIL RGB_ONLY. A PSMCT24 frame, a masked top byte and an RGB-only write leave the alpha; a partly masked top byte
/// makes it unknown.
fn after(entry: u16, fpsm: u32, fbmsk: u32, rgb_only: bool, v: u32) -> u16 {
    match fbmsk >> 24 {
        _ if fpsm != 0 || rgb_only => entry,
        0 => (v >> 24) as u16 + 1,
        0xff => entry,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cx(alpha: (u8, u8, u8, u8), plane: &mut [u16]) -> Ctx {
        Ctx { ovl: true, ba: alpha.0, bb: alpha.1, bc: alpha.2, bd: alpha.3, om: plane.as_mut_ptr() as usize, ..Default::default() }
    }

    /// Level 35's wipe at one pixel: the mask pass, the head's square (outside the head, then inside it), the black pass.
    #[test]
    fn the_wipe_darkens_by_the_alpha_the_frame_would_hold() {
        let mut plane = vec![0u16; 1024 * 1024];
        let (mask, over, colour) = ((2, 2, 0, 1), (0, 1, 0, 1), (0, 1, 1, 1));
        let old = 0x00_40_80_c0;
        unsafe {
            // No draw wrote the alpha yet: the colour pass is not drawn.
            assert_eq!(px(&cx(colour, &mut plane), true, [0, 0, 0, 128], 5, 7, old, old), None);
            // The mask pass: the pixel as it was, the alpha is known.
            assert_eq!(px(&cx(mask, &mut plane), true, [128, 128, 128, 128], 5, 7, old, 0x8000_0000 | old), Some((0x8000_0000 | old, None)));
            assert_eq!(plane[7 * 1024 + 5], 0x81);
            // Black with the mask's 0x80: opaque black, the see-through share follows Ad = 128. An RGB-only write keeps the alpha.
            let mut c = cx(colour, &mut plane);
            (c.ate, c.afail, c.atst) = (true, 3, 0);
            assert_eq!(px(&c, true, [0, 0, 0, 128], 5, 7, old, 0x1200_0000), Some((0x1200_0000, Some(128))));
            assert_eq!(plane[7 * 1024 + 5], 0x81);
            // Inside the head the square wrote alpha 0: the colour pass leaves the pixel.
            assert_eq!(px(&cx(over, &mut plane), true, [10, 20, 30, 0], 5, 7, old, old), Some((old, None)));
            assert_eq!(plane[7 * 1024 + 5], 1);
            assert_eq!(px(&c, true, [0, 0, 0, 128], 5, 7, old, old), Some((old, Some(0))));
            // A colour pass with a colour of its own (a sampled frame copy) is not drawn.
            assert_eq!(px(&c, true, [9, 0, 0, 128], 5, 7, old, old), None);
            // An effect pixel is not the plane's business.
            let mut fx = cx(colour, &mut plane);
            fx.ozfx = true;
            assert_eq!(px(&fx, true, [9, 0, 0, 128], 5, 7, old, 77), Some((77, None)));
        }
    }

    /// The Holoshield's pair at one pixel: outside the dome the mask wrote alpha 0 and the lit pass adds nothing; inside it adds
    /// Cs x Ad / 128; with no mask this field the world's 0x80 counts: Cs once, for an effect draw too.
    #[test]
    fn a_lit_pass_adds_by_the_alpha_the_frame_would_hold() {
        let mut plane = vec![0u16; 1024 * 1024];
        let (mask, lit) = ((2, 2, 2, 1), (0, 2, 1, 1));
        let (old, src) = (0x14_10_20_30, [0x20, 0x40, 0xf0, 0x40]);
        unsafe {
            let mut fx = cx(lit, &mut plane);
            fx.ozfx = true;
            assert_eq!(px(&fx, true, src, 5, 7, old, 0x99_ff_ff_ff), Some((0xc0_ff_60_50, Some(0x80))), "no mask: the world's 0x80");
            assert_eq!(plane[7 * 1024 + 5], 0xc1);
            assert_eq!(px(&cx(mask, &mut plane), true, [0, 0, 0, 0], 5, 7, old, 0x00_10_20_30), Some((0x00_10_20_30, None)));
            assert_eq!(px(&fx, true, src, 5, 7, 0x00_10_20_30, 0x99_ff_ff_ff), Some((0x00_10_20_30, Some(0))), "outside the dome");
            assert_eq!(px(&cx(mask, &mut plane), true, [0, 0, 0, 0x40], 5, 7, old, 0x40_10_20_30), Some((0x40_10_20_30, None)));
            assert_eq!(px(&fx, true, src, 5, 7, 0x40_10_20_30, 0x99_ff_ff_ff), Some((0x60_88_40_40, Some(0x40))), "half a mask");
            // The top byte masked: the pass keeps `v`'s byte and the plane's entry.
            let mut keep = cx(lit, &mut plane);
            keep.fbmsk = 0xff00_0000;
            assert_eq!(px(&keep, true, src, 5, 7, 0x60_88_40_40, 0x60_00_00_00), Some((0x60_ff_70_58, Some(0x60))));
            assert_eq!(plane[7 * 1024 + 5], 0x61);
            // Outside the plane the pixel is `shade`'s.
            assert_eq!(px(&fx, true, src, 1024, 7, old, 77), Some((77, None)));
        }
    }

    #[test]
    fn half_a_mask_darkens_by_half() {
        assert_eq!(dark(0x41), 64);
        assert_eq!(darken(0x00_40_80_c0, 0xaa00_0000, 64), 0xaa_20_40_60);
        assert_eq!(dark(0x100), 128, "an alpha above 0x80 is all of the source");
    }

    #[test]
    fn the_alpha_follows_the_writes_that_reach_it() {
        assert_eq!(after(9, 0, 0, false, 0x4000_0000), 0x41);
        assert_eq!(after(9, 0, 0, true, 0x4000_0000), 9, "RGB only");
        assert_eq!(after(9, 1, 0, false, 0x4000_0000), 9, "PSMCT24");
        assert_eq!(after(9, 0, 0xff00_0000, false, 0x4000_0000), 9, "the top byte masked");
        assert_eq!(after(9, 0, 0x0f00_0000, false, 0x4000_0000), 0, "partly masked: unknown");
    }
}
