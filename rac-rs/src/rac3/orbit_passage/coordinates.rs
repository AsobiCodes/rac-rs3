//! C433. Phoenix only. The shared C08 direct-tip transaction checks all
//! four functions, caller PCs, current state, bank row and layout hand.
//! Reuse its glyph-aware Orbit help surface for the original bank text.
use super::{Site, Span};
use crate::pause_root::rd;

pub(super) const PHOENIX: Site = Site {
    level: 3,
    state: 0x2e52f0,
    draw: 0x40908c,
    panel: Span(0x3f4cb0, 0x13c, 0x42bbf977e6b834ea),
    trim: Span(0x423a28, 0x3c, 0x8f7eeb694e136d1d),
    layout: Span(0x3fe888, 0x970, 0x2f9baec80ccd2c3f),
    caller: Span(0x408ab8, 0x734, 0x2e5aa11583db47f0),
};

pub(super) fn active(ram: &[u8], site: &Site, id: u32) -> bool {
    // At 32209c the ID is queued at +24, not drawn. 4082e0 writes
    // the actual row index to +20 and 408338 clears the pending ID.
    site.level == 3
        && site.state == PHOENIX.state
        && id == 0xcb8
        && rd(ram, site.state + 0x24) == Some(u32::MAX)
        && rd(ram, site.state + 0x28) == Some(0x6a)
}
