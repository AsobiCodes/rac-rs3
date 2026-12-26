//! Read a bounded indexed texture from the completed submission's local memory.
//! Direct frame buffers, snapshots and arbitrary screen regions are not image sources.
use crate::gsfull::gs_mem;
pub fn indexed(vram: &[u8], tex: u64, extent: [u32; 2]) -> Option<(u32, u32, Vec<u8>)> {
    let bp = tex as u32 & 0x3fff;
    let bw = (tex >> 14) as u32 & 63;
    let psm = (tex >> 20) as u32 & 63;
    let cbp = (tex >> 37) as u32 & 0x3fff;
    let cpsm = (tex >> 51) as u32 & 15;
    let [w, h] = extent;
    let four = matches!(psm, 0x14 | 0x24 | 0x2c);
    if vram.len() != 4 << 20
        || !matches!(psm, 0x13 | 0x14 | 0x1b | 0x24 | 0x2c)
        || !matches!(cpsm, 0 | 2 | 10)
        || (tex >> 55) & 1 != 0
        || bw == 0
        || !(1..=256).contains(&w)
        || !(1..=256).contains(&h)
        || w > 1 << ((tex >> 26) & 15)
        || h > 1 << ((tex >> 30) & 15)
    {
        return None;
    }
    let mut clut = [[0; 4]; 512];
    // SAFETY: checked full 4 MiB GS store, CSM1, 16 or 256 entries starting
    // at zero. gs_mem masks the swizzled addresses within the backing store.
    unsafe { gs_mem::clut_read(vram.as_ptr(), &mut clut, cbp, cpsm, four, 0, 0x80_0000_0000) }
    let mut data = Vec::with_capacity((4 * w * h) as usize);
    let lut = gs_mem::luts();
    for y in 0..h {
        for x in 0..w {
            // SAFETY: same bounds and storage contract as the palette read.
            let i = unsafe { gs_mem::rd_px(vram.as_ptr(), lut, psm, bp, bw, x, y) } as usize;
            let col = clut.get(i)?.map(|v| v.saturating_mul(2));
            data.extend_from_slice(&col);
        }
    }
    Some((w, h, data))
}
