//! The 34 tier paints also carry pickup and seller messages.
//! Veldin tries its existing C08 transaction before this predicate.
use super::{c09, signal, tiers};
use ee_oracle::cpu::Cpu;

pub(super) fn other(c: &Cpu, kind: &'static str) -> Option<u64> {
    tiers::claim(c, kind)
        .or_else(|| match (c.pc, c.g(31) as u32) {
            (0x4c3628, 0x4c3ce4) | (0x496818, 0x496ed4) => signal::owned(c, "orbit-trade"),
            _ => None,
        })
        .or_else(|| c09::owned(c, kind))
        .or_else(|| hud_message(c))
}

// The shared PAL paint is reached only via the hashed queue walker.
// The pack validates the translated, already formatted rows inside this
// exact live slot. Functional state changes and timers stay with PAL.
fn hud_message(c: &Cpu) -> Option<u64> {
    // The strict reader captures each final line at the two queue text calls.
    if crate::retail_ui::active() || !crate::native_hud::enabled() { return None; }
    let level = crate::pause_root::rd(&c.mem.ram, super::LEVEL)?;
    if !crate::native_hud::sites::MESSAGE.iter().any(|&(lv, pc, _)| lv == level && pc == c.pc) {
        return None;
    }
    let site = tiers::SITES.iter().find(|s| s.level == level)?;
    let base = crate::pause_root::rd(&c.mem.ram, site.heap)?.checked_add(0x1fca8 + 0x4610)?;
    let offset = (c.g(4) as u32).checked_sub(base)?;
    if offset > 4 * 0x230 || offset % 0x230 != 0 || !site.caller.valid(c)
        || c.g(31) as u32 != site.caller.0 + 0x7c { return None; }
    crate::native_hud::owned(c, "hud-notice")
}
