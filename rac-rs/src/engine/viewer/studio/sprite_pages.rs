//! Extra particle pages live only on the surface renderer. Keep the immutable
//! geometry lookup and the room renderer's material atlas byte-for-byte intact.
//! Both sources are mip-major. Interleave them in reverse so a level never
//! overwrites the next unread one or needs a second full atlas allocation.
use super::volume_header;

pub(super) fn append(bytes: &mut Vec<u8>, dir: &std::path::Path) {
    const LEVELS: u32 = 11;
    const N: usize = 62;
    const ADD: usize = 3;
    const SIDE: usize = 1024;
    if !matches!(volume_header(bytes, false), Some(([1024, 1024, 62, LEVELS], _))) {
        return;
    }
    let path = dir.join("sprite_pages.bin");
    let page: usize = (0..LEVELS).map(|k| 4 * (SIDE >> k).pow(2)).sum();
    let extra = ADD * page;
    if !crate::slim::size(&path).is_ok_and(|n| n == (16 + extra) as u64) {
        return;
    }
    let Ok(data) = crate::slim::read(path) else { return };
    let Some(([1024, 1024, 3, LEVELS], art)) = volume_header(&data, false) else { return };
    if bytes.try_reserve_exact(extra).is_err() { return; }
    bytes.resize(bytes.len() + extra, 0);
    let mut at = page;
    for level in (0..LEVELS).rev() {
        let size = 4 * (SIDE >> level).pow(2);
        at -= size;
        let old = 16 + N * at;
        let start = old + ADD * at;
        if old != start {
            bytes.copy_within(old..old + N * size, start);
        }
        let pos = start + N * size;
        bytes[pos..pos + ADD * size].copy_from_slice(&art[ADD * at..ADD * (at + size)]);
    }
    bytes[8..12].copy_from_slice(&((N + ADD) as u32).to_le_bytes());
}
