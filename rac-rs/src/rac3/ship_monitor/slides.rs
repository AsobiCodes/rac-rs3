//! SCES-52456, Phoenix introduction. The briefing is a projected PAL
//! draw list, separate from the live speaker portrait. Use the same GS
//! presentation as F1 only on its slide ranges. Never change the F1 latch.

use crate::addrs::u32_at;

const FIRST: u32 = 0x1d6b90;
const STEP: u32 = 0x18;
const TEXTURES: u32 = 0x1e7700;

// PAL 4112ac..4113ec picks the first row with a later end, or row 6.
// 410814..410860 checks both inclusive bounds before queuing 410d90.
// These are the game's animation times, independent of the save or FPS.
fn selected(ram: &[u8], clock: u32) -> Option<u32> {
    let pal = |tick: u32| tick.checked_mul(5)?.checked_add(2).map(|t| t / 6);
    for i in 0..7 {
        let row = FIRST + i * STEP;
        let end = pal(u32_at(ram, row + 4)?)?;
        if clock >= end && i != 6 { continue; }
        let start = pal(u32_at(ram, row)?)?;
        if clock < start || clock > end { return None; }
        let id = u32_at(ram, row + 8)?;
        // 410dac -> 3f73c0 -> 3f1f60 uses this level's 16-byte texture
        // directory. The seven originals are PSMT8 at 128 by 128.
        if id != 0x68 + i || u32_at(ram, row + 12)? != 0x8080_8080
            || u32_at(ram, TEXTURES + 16 * id + 12)? != 0x0013_0707 {
            return None;
        }
        return Some(id);
    }
    None
}

pub(crate) fn active(ram: &[u8]) -> bool {
    if u32_at(ram, crate::addrs::CUR_LEVEL) != Some(3)
        || u32_at(ram, 0x1a30b0) != Some(358)
        || rac_engine::devtune::f32("phoenix_slides", 0.) <= 0.5 {
        return false;
    }
    // A requested map can have a different resident overlay. Require the
    // PAL cut-zero selector, slide submission, projection and texture table.
    u32_at(ram, 0x1d4b48) == Some(5) && !crate::omni_bind::exit(ram)
        && u32_at(ram, 0x1e6830) == Some(0)
        && ram.get(0x1e6860) == Some(&0) // 4a7d00 skips the selector when the cut ends.
        && u32_at(ram, 0x4112b0) == Some(0x8c84_6b94)
        && u32_at(ram, 0x410cfc) == Some(0xac25_f790)
        && u32_at(ram, 0x410e6c) == Some(0x0c0f_d614)
        && u32_at(ram, 0x3f1f68) == Some(0x2442_7700)
        && u32_at(ram, 0x1e6834).and_then(|clock| selected(ram, clock)).is_some()
}
