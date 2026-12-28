//! The store compares the entire source before returning any entry.
//! Its bucket only has to put identical sources in the same list. Avoid
//! streaming the full texture for both a checksum and a comparison.
pub(super) fn bucket(src: &[[u8; 4]]) -> u32 {
    let bytes: &[u8] = bytemuck::cast_slice(src);
    if bytes.len() < 128 * 1024 || crate::devtune::f32("paint_index", 0.) <= 0.5 {
        return crc32fast::hash(bytes);
    }
    const WIDTH: usize = 32;
    const ROWS: usize = 64;
    let mut probe = [0u8; WIDTH * ROWS];
    let span = bytes.len() - WIDTH;
    for (i, dst) in probe.chunks_exact_mut(WIDTH).enumerate() {
        let start = span / (ROWS - 1) * i + span % (ROWS - 1) * i / (ROWS - 1);
        dst.copy_from_slice(&bytes[start..start + WIDTH]);
    }
    crc32fast::hash(&probe)
}
