//! Only certify the pixels sent to a concrete prop bind group. A pack's
//! authored and plain chains may differ even at the same texture key.
use super::{Fmt, ReplTex, Texture};

pub(in crate::viewer::gpu) fn enabled() -> bool {
    cfg!(feature = "scene-winner") && crate::devtune::f32("slot_alpha", 0.) > 0.5
}

pub(super) fn original(base: Option<&Texture>, chain: Option<&[Texture]>) -> Option<(u8, u8)> {
    // A generated mip averages alpha and rounds to the nearest byte,
    // preserving both extrema as bounds. Authored levels are independent.
    if let Some(levels) = chain {
        let first = levels.first()?;
        if levels.len() > first.w.max(first.h).checked_ilog2()? as usize + 1 { return None; }
        for (k, t) in levels.iter().enumerate() {
            if (t.w, t.h) != ((first.w >> k).max(1), (first.h >> k).max(1)) { return None; }
        }
    }
    crate::viewer::tie_alpha::bounds(base, chain)
}

// Called only after repl_texture validates every mip and issues its writes.
// Unknown and compressed chains retain both rounds. Stop as soon as the
// range cannot exclude either round, including filtered samples.
pub(super) fn uploaded(t: &ReplTex) -> Option<(u8, u8)> {
    if !matches!(t.fmt, Fmt::Rgba8) || t.mips.is_empty() { return None; }
    let (mut lo, mut hi) = (255u8, 0u8);
    for mip in &t.mips {
        for block in mip.data.chunks(4096) {
            for p in block.chunks_exact(4) {
                lo = lo.min(p[3]);
                hi = hi.max(p[3]);
            }
            if lo != 255 && hi > 186 { return None; }
        }
    }
    Some((lo, hi))
}
