//! Sharp overlay transfer for the software GS path. Its capture starts each
//! field with a CUR clear and takes only the sharp RGBA8 plane at the end.
//! Only k_hd can change a sharp colour away from the cleared value. Upload
//! erases can clear pixels again, but cannot extend the drawn area.
use super::*;

#[derive(Default)]
pub(super) struct Coverage {
    pub(super) active: bool,
    pub(super) tiles: Vec<u32>,
    // Published packed tiles, only present on the synchronous path.
    pub(super) unpack: Option<(u32, u32)>,
}

impl Coverage {
    /// Restore the implicit transparent margin. The GS stores transmission
    /// in alpha, so the clear converts to [0,0,0,255], including a blank HUD.
    pub(super) fn expand(&mut self, w: u32, h: u32, src: &[[u8; 4]]) -> (u32, u32, Vec<[u8; 4]>) {
        let Some((width, height)) = self.unpack.take() else { return (w, h, crate::gscap::hd_buf(src)) };
        let mut px = crate::gscap::hd_buf(&[]);
        px.resize((width * height) as usize, [0, 0, 0, 255]);
        for (&base, tile) in self.tiles.iter().zip(src.chunks_exact(256)) {
            let nx = 16.min(width - base % width) as usize;
            let ny = 16.min(height - base / width) as usize;
            for (i, row) in tile.chunks_exact(16).take(ny).enumerate() {
                let start = base as usize + i * width as usize;
                px[start..start + nx].copy_from_slice(&row[..nx]);
            }
        }
        (width, height, px)
    }
}

impl Gpu {
    /// This route never displays from HELD. It starts the next overlay
    /// with another clear, so do not clear twice or publish a 512 copy.
    pub(super) fn sharp_only(&mut self, width: u32, height: u32) -> bool {
        static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if self.lazy || keep_plane() || self.hd_rb.is_none() ||
            !*ON.get_or_init(|| !crate::devtune::turned_off("widehud")) {
            return false;
        }
        // Flush the last batch before asking which pixels it can cover.
        self.close();
        let tiles = &mut self.coverage.tiles;
        // CUR was cleared and no HD tile was touched. Publish None, which explicitly
        // clears the host HUD. The field-end submit still commits VRAM/CLUT updates.
        if self.coverage.active && tiles.is_empty() {
            self.coverage.unpack = None;
            self.stage_hd = None;
            return true;
        }
        if tiles.is_empty() { tiles.push(0); }
        tiles.sort_unstable();
        tiles.dedup();
        let pixels = tiles.len() as u32 * 256;
        let base = self.tw.len() as u32;
        // The dense fallback also bounds the packed plane by the existing allocation.
        let (w, h, stride) = if pixels < width * height / 2 {
            self.coverage.unpack = Some((width, height));
            self.tw.extend_from_slice(tiles);
            (256, pixels / 256, width)
        } else {
            self.coverage.unpack = None;
            (width, height, 0)
        };
        let args = [OV_NORM, CUR, STAGE, w * h, stride, base, width * height];
        let step = self.step(K_HOV, &args, groups((w * h).div_ceil(256)));
        self.place(step, &[], &[], false);
        self.stage_hd = Some((w, h));
        *self.st.entry("sharp bytes").or_default() += w as u64 * h as u64 * 4;
        *self.st.entry("sharp full bytes").or_default() += width as u64 * height as u64 * 4;
        true
    }

    /// The sharp HUD planes' twin of an `ov` step (`hd_ok`: which planes hold a valid sharp picture; a plane the sharp pass did not
    /// follow from a clear stays invalid, and a publish of it carries no sharp picture).
    pub(super) fn hd_ov(&mut self, op: u32, src: u32, dst: u32) {
        if op == OV_FILL && dst == CUR {
            self.coverage.tiles.clear();
            // A new frame: the scale changes only here.
            let t = hd_target();
            if t != self.hd {
                self.hd = t;
                self.hd_ok = [false; 3];
                self.twin_ok = false;
                if t.0 != 0 {
                    self.hd_alloc();
                }
            }
        }
        if self.hd.0 == 0 || self.hd_rb.is_none() {
            return;
        }
        let (s, d) = (src as usize, dst as usize);
        match op {
            OV_FILL if d < 3 => self.hd_ok[d] = true,
            OV_COPY if d < 3 && s < 3 => {
                self.hd_ok[d] = self.hd_ok[s];
                if !self.hd_ok[d] {
                    return;
                }
            }
            OV_NORM if s < 3 && self.hd_ok[s] => {}
            _ => return,
        }
        let (wp, hp) = hd_dims(self.hd.0, self.hd.1, self.hd.2);
        let st = self.step(K_HOV, &[op, src, dst, wp * hp], groups((wp * hp).div_ceil(256)));
        self.place(st, &[], &[], false);
    }

}
