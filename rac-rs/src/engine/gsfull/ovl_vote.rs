//! Which effect's depth an overlay pixel keeps (R&C2 overlay mode, `gs_raster::overlay_px`). The overlay holds ONE depth per pixel,
//! but a pixel can be drawn by several effects at different depths: a faint glow in the room and a fire behind the wall. Keeping the
//! NEAREST depth (what this did before) let the far fire pass the window's wall test because of the near glow
//! Now the pixel keeps the depth of the effect that contributed most to its colour:
//! a running vote over the draws of the field (Boyer-Moore: draws within ~6 % of the kept depth add to its weight, a draw at another
//! depth takes weight off it and takes the pixel over when it outweighs it). The weight lives in the second plane of the overlay
//! depth buffer (`PLANE` u32 after the depth plane). The GS never draws retail's world in overlay mode (the world programs are
//! skipped, `overlay.rs`), so there is no GS Z buffer of the world to test against [C: `VifOverlay::exec`].
//! Known trade-off of one depth per pixel (review B3/4 N2): a faint near effect over a dominant far one that is behind a wall is dropped in
//! the shared pixels (the whole pixel takes the far depth); the real fix is a second overlay layer (near / far split). Also known (N1): the
//! kept depth of one effect ratchets nearer by up to 1/16 per draw (`z.max`), so a long particle column can end at its near end's depth.

/// Element offset of the weight plane in `GsOvl::z` (the depth plane is 1024 x 1024 u32).
pub const PLANE: usize = 1024 * 1024;

// Keep the classification with the winning depth, never with the last
// primitive. The upper bit is available in the weight plane (31 bits
// still allow over a million maximum-contrast writes to one pixel).
const MASK_LIGHT: u32 = 1 << 31;

#[inline]
pub(super) fn masked_light(w: u32) -> bool { w & MASK_LIGHT != 0 }

#[inline]
pub(super) fn overlay_vote(z: u32, w: u32, nz: u32, c: u32, light: bool) -> (u32,u32) {
    if c == 0 { return (z,w); }
    let (kept, weight) = vote(z, w & !MASK_LIGHT, nz, c);
    // At equal depths keep the class of the first contributor unless
    // its weight was exhausted. A nearer vote within a group takes over.
    let keep_light = if kept != z || w & !MASK_LIGHT == 0 { light } else { masked_light(w) };
    (kept, weight.min(MASK_LIGHT - 1) | if keep_light { MASK_LIGHT } else { 0 })
}

/// [b75 GD2] Does an effect pixel that a draw REPLACED (none of the old pixel kept: `ovl_keep` of 255 is 0, RGB not masked) restart the
/// vote with that draw alone? The earlier draws no longer show in the pixel, so their depth must not stay: a bright far world sprite
/// under the GS-drawn cockpit call kept the depth of the dark fists drawn over it (R&C3 level 12 q0112: zv ~9100 under fists at z
/// 531790), and the window hid them behind the native hangar wall [C: runs b75GD2_o12_px (RAC_GSPIX 190,300) / _fp (RAC_FRONTPIX)].
/// Only while a pack feeds the orphan rule (R&C3, `orphan::on`); `RAC_VOTE_RESTART=0` = off (the plain vote).
#[inline]
pub(super) fn restart_on() -> bool {
    static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    super::orphan::on() && !*OFF.get_or_init(|| std::env::var("RAC_VOTE_RESTART").is_ok_and(|v| v.trim() == "0"))
}

/// [b75 GD2] The (depth, weight) of a pixel a draw of GS Z `nz` replaced (`restart_on`): that draw alone, its class bit with it.
#[inline]
pub(super) fn restart(nz: u32, c: u32, light: Option<bool>) -> (u32, u32) {
    (nz, c.clamp(1, MASK_LIGHT - 1) | if light == Some(true) { MASK_LIGHT } else { 0 })
}

/// [b46 fix round] The depth word of a pixel the flight's cosmos coloured (`Ctx::ozfar`): no GS Z, the picture's lowest layer (u32::MAX = HUD,
/// in front). The window draws these pixels first, under the whole native scene (`viewer/gpu/ov_depth.rs` backdrop).
pub const SPACE: u32 = u32::MAX - 1;
/// `SPACE` in the depth plane handed to the window (metres; no effect is that far).
pub const SPACE_M: f32 = 1.0e9;

/// How much a draw changed an overlay pixel: the summed byte differences of the packed pixel (premultiplied rgb and the see-through
/// byte), 0 = it left the pixel as it was.
pub fn contribution(old: u32, new: u32) -> u32 {
    (0..4).map(|k| ((old >> (8 * k)) & 0xff).abs_diff((new >> (8 * k)) & 0xff)).sum()
}

/// The (GS Z, weight) a pixel keeps after a draw of GS Z `nz` that contributed `c`; `z` 0 = no effect yet. GS Z grows towards the eye.
pub fn vote(z: u32, w: u32, nz: u32, c: u32) -> (u32, u32) {
    if c == 0 {
        return (z, w);
    }
    if z == 0 || w == 0 {
        return (nz, c);
    }
    // Same effect: depths within 1/16 of each other (view depth = 524288 / (Z + 480)).
    let (a, b) = (z as u64 + 480, nz as u64 + 480);
    if a.abs_diff(b) * 16 <= a.max(b) {
        (z.max(nz), w.saturating_add(c))
    } else if c > w {
        (nz, c - w)
    } else {
        (z, w - c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mask_light_follows_the_winning_effect() {
        let (z,w) = overlay_vote(0,0,64885,250,true);
        assert!(masked_light(w));
        assert_eq!(overlay_vote(z,w,80000,0,false),(z,w));
        let (z,w) = overlay_vote(z,w,90000,10,false);
        assert_eq!((z,w & !MASK_LIGHT),(64885,240));
        assert!(masked_light(w));
        let (z,w) = overlay_vote(z,w,90000,300,false);
        assert_eq!((z,w),(90000,60));
        let (z,w) = overlay_vote(z,w,64885,10,true);
        assert_eq!((z,w),(90000,50));
        let (z,w) = overlay_vote(z,w,91000,5,true);
        assert_eq!(z,91000);
        assert!(masked_light(w));
    }

    /// A near faint glow does not decide the depth of a pixel a far fire mostly colours: the fire stays behind its wall.
    #[test]
    fn dominant_effect_keeps_the_pixel() {
        let (near, far) = (2_000_000u32, 400_000u32);
        let (mut z, mut w) = (0, 0);
        (z, w) = vote(z, w, far, 300);
        (z, w) = vote(z, w, near, 20);
        assert_eq!(z, far);
        (z, w) = vote(z, w, far, 100);
        assert_eq!((z, w), (far, 380));
    }

    /// The order of draws does not matter for a clear winner.
    #[test]
    fn order_free_for_a_clear_winner() {
        let (near, far) = (2_000_000u32, 400_000u32);
        let (z, w) = [(near, 20), (far, 300), (near, 20)].iter().fold((0, 0), |(z, w), &(nz, c)| vote(z, w, nz, c));
        assert_eq!(z, far);
        assert!(w > 0);
    }

    /// Draws at about one depth add up, and the nearest of them is kept.
    #[test]
    fn same_depth_accumulates() {
        let (z, w) = vote(1_000_000, 50, 1_020_000, 70);
        assert_eq!((z, w), (1_020_000, 120));
        // A draw that changed nothing leaves the vote alone.
        assert_eq!(vote(z, w, 5, 0), (z, w));
    }

    /// [b75 GD2] A replacing draw takes the pixel whatever weight the far draw before it had; its class bit goes with it.
    #[test]
    fn a_replacing_draw_restarts_the_vote() {
        let (z, w) = vote(0, 0, 9136, 600);
        assert_eq!(vote(z, w, 531_790, 40).0, 9136, "the plain vote keeps the bright far draw");
        assert_eq!(restart(531_790, 40, None), (531_790, 40));
        assert_eq!(restart(531_790, 0, Some(false)), (531_790, 1));
        assert!(masked_light(restart(531_790, 40, Some(true)).1));
    }

    #[test]
    fn contribution_counts_every_byte() {
        assert_eq!(contribution(0xff00_0000, 0xff00_0000), 0);
        assert_eq!(contribution(0xff00_0000, 0xf010_0305), 15 + 16 + 3 + 5);
    }
}
