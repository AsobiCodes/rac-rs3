//! Reduce the secondary shadow atlas cost without losing the far receivers.
//! Fit, bias, caster selection, viewport and PCF use the same Quality.
//! The regular allocation and the fire-light and roof layers never change.
use super::{Quality, RES, quality, with_far};

pub(in crate::viewer) fn for_level(level: u8, far: f32, studio: bool) -> Quality {
    let mut q = with_far(quality(level), far);
    if !studio || q.res != RES || crate::splitview::active() {
        return q;
    }
    let mode = crate::devtune::f32("sun_grid", 0.) as u32;
    if matches!(mode, 1 | 2) {
        q.res = if mode == 1 { 1792 } else { 1536 };
        // At the smaller size a 3x3 filter covers the original 4x4 footprint.
        if mode == 2 { q.pcf = 3; }
    }
    q
}
