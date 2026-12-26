//! The chart shares PAL's 256x128 banner streams. Warm them on the existing
//! disc worker before boarding. Never derive a destination list from this bank.
use super::{Arc, Img, Key, READER, Reader, get, rd};
use std::sync::OnceLock;

fn directory(ram: &[u8], draw: u32) -> Option<(u32, u32)> {
    // Third loader passed to the photo widget. Verify LUI/ADDIU, index,
    // sector-base load and directory address, then follow their operands.
    let r = |a| rd(ram, a).unwrap_or_default();
    if r(draw + 0x1228) >> 16 != 0x3c10 || r(draw + 0x1230) >> 16 != 0x2610
        || r(draw + 0x126c) != 0x24040002 || r(draw + 0x1270) != 0x8e074954
        || r(draw + 0x1274) != 0x26087080 { return None; }
    let base = crate::nm3_hand::hi_lo(&r, draw + 0x1228, draw + 0x1230);
    if !(0x100000..0x1ff0000).contains(&base) { return None; }
    let sector = rd(ram, base + 0x4954)?;
    (sector != 0).then_some((base + 0x7080, sector))
}

fn key(ram: &[u8], (dir, sector): (u32, u32), slot: u32) -> Option<Key> {
    if slot >= 29 { return None; }
    let offset = rd(ram, dir + slot * 8)?;
    let sectors = rd(ram, dir + slot * 8 + 4)?;
    if offset == 0 || !(1..=48).contains(&sectors) { return None; }
    Some(Key { sector: u64::from(sector) + u64::from(offset), sectors: u64::from(sectors), height: 128 })
}

pub(crate) fn warm(ram: &[u8], root: u32) {
    static SENT: OnceLock<()> = OnceLock::new();
    if SENT.get().is_some() { return; }
    let Some(dir) = directory(ram, root + 0xab80) else { return };
    let Some(iso) = crate::states::disc_path() else { return };
    let Some(reader) = READER.get_or_init(|| Reader::start(iso.into())) else { return };
    let keys: Vec<_> = (1..29).filter_map(|i| key(ram, dir, i)).collect();
    if keys.len() == 28 && reader.jobs.try_send(keys).is_ok() { let _ = SENT.set(()); }
}

pub(crate) fn photo(ram: &[u8], draw: u32, widget: u32, slot: u32) -> Option<Arc<Img>> {
    let dir = directory(ram, draw)?;
    let k = key(ram, dir, slot)?;
    if widget != 0 && Key::read(ram, widget, slot + 1, 128).is_some_and(|live| live != k) {
        return None;
    }
    get(k)
}
