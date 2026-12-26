//! A flash over the whole screen (the Shock Blaster's white field at every shot) in overlay mode. The game draws it as one flat, additive
//! rectangle (a strip of two triangles) right in front of the camera. The overlay picture keeps ONE depth per pixel (`ovl_vote.rs`), so wherever another effect of
//! the field weighed more, the flash took that effect's depth and vanished behind the native world with it: a large disc or a square
//! with a hard edge round Ratchet for one field. With camera smoothing the flash was also shifted out of the picture (its depth lies
//! inside the near plane) and stayed only inside the other effects' outlines.
//! Such a draw has no place in the world: it is not drawn into the overlay at all, its colour is summed for the field and the window
//! adds it over the whole picture, under the overlay (`viewer/gpu/ov_depth.rs`). The other effects keep their own depths.
use super::gs::Vtx;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

static ON: AtomicBool = AtomicBool::new(false);

/// The pack's window draws the fill (`Frame::fill`). Find-out switch `RAC_SCREENFILL=0`: off.
pub fn set_on(on: bool) {
    ON.store(on && std::env::var("RAC_SCREENFILL").map_or(true, |v| v.trim() != "0"), Relaxed);
}

pub fn on() -> bool {
    ON.load(Relaxed)
}

/// The registers of the prim's context.
pub struct Regs {
    pub alpha: u64,
    pub test: u64,
    pub frame: u64,
    pub offset: u64,
}

/// Twice the rgb (0..=255) a prim adds to the `w` x `h` picture, or None: it is no part of a flat additive fill of the whole screen in
/// front of the world. The game sends the rectangle as a strip of two triangles (or as one sprite): each triangle is half of the
/// picture and counts once, a sprite twice. `depth`: view depth in metres of a GS Z.
pub fn of(ty: u32, at: u64, vs: &[Vtx; 3], r: &Regs, (w, h): (u32, u32), depth: impl Fn(u32) -> f32) -> Option<[u32; 3]> {
    // No texture, blended, one colour (no shading between corners).
    let n = match ty { 3..=5 => 3, 6 => 2, _ => return None };
    if at & 0x50 != 0x40 || w == 0 || h == 0 || (at & 8 != 0 && vs[1..n].iter().any(|v| v.rgba != vs[0].rgba)) {
        return None;
    }
    // Cs x C + Cd with C = As or FIX.
    let (a, b, c, d) = (r.alpha & 3, r.alpha >> 2 & 3, r.alpha >> 4 & 3, r.alpha >> 6 & 3);
    if (a, b, d) != (0, 2, 1) || c == 1 {
        return None;
    }
    // Every pixel's colour is written: no destination alpha test, no colour mask, the alpha test off, ALWAYS, or with a failing pixel that
    // still writes the colour (FB_ONLY / RGB_ONLY; the Shock Blaster's flash: GEQUAL 0x80 with alpha 32, RGB_ONLY).
    let (atst, afail) = (r.test >> 1 & 7, r.test >> 12 & 3);
    let shown = r.test & 1 == 0 || atst == 1 || afail & 1 == 1;
    if !shown || r.test >> 14 & 1 != 0 || r.frame >> 32 & 0xff_ffff != 0 {
        return None;
    }
    let (ox, oy) = ((r.offset & 0xffff) as i32, (r.offset >> 32 & 0xffff) as i32);
    let (xs, ys) = (vs.map(|v| v.x as i32 - ox), vs.map(|v| v.y as i32 - oy));
    let covers = |p: &[i32], n: u32| {
        let (lo, hi) = p.iter().fold((i32::MAX, i32::MIN), |(l, g), &v| (l.min(v), g.max(v)));
        (lo <= 8 && hi >= n as i32 * 16 - 16).then_some((lo, hi))
    };
    let (Some((x0, x1)), Some((y0, y1))) = (covers(&xs[..n], w), covers(&ys[..n], h)) else { return None };
    // A triangle: its three corners are corners of the rectangle, so it is exactly one half.
    if (0..n).any(|i| (xs[i] != x0 && xs[i] != x1) || (ys[i] != y0 && ys[i] != y1)) || vs[..n].iter().any(|v| depth(v.z) > crate::viewer::projection::RETAIL_NEAR * 1.01) {
        return None;
    }
    let last = &vs[n - 1];
    let k = if c == 0 { last.rgba[3] as u32 } else { (r.alpha >> 32 & 0xff) as u32 };
    Some(std::array::from_fn(|i| (last.rgba[i] as u32 * k >> 7) * if n == 2 { 2 } else { 1 }))
}
