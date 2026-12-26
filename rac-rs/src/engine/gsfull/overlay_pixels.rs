// PSMCT32 HUD pixels. Unswizzle and install the coverage alpha in one pass.
// Keep the original read path for uncommon dimensions and absent coverage.
impl Gs {
    pub fn overlay_rgba(&mut self, fbp: u32, fbw: u32, w: u32, h: u32) -> Vec<u8> {
        if w == 0 || w > 1024 || h > 1024 || self.ovl.t.len() < PLANE {
            let mut rgba = self.read_rect(fbp, fbw, 0, 0, 0, w, h);
            self.overlay_cover(&mut rgba, w);
            return rgba;
        }
        super::super::primlog::frame_mark();
        let (lo, hi) = span(0, fbp, fbw, 0, 0, w, h);
        self.flush(lo, hi);
        self.finish();
        let l = luts();
        let mut out = vec![0; (w * h * 4) as usize];
        // [b159 G1-4] in bands of rows on the raster workers (idle: `finish`)
        let (vram, plane) = (&self.vram[..], &self.ovl.t[..]);
        self.queue.rows(&mut out, 4 * w as usize, |y, row| {
            let cover = &plane[y * 1024..][..w as usize];
            let line = &l.l32[(y & 31) * 64..][..64];
            let base = fbp.wrapping_mul(256).wrapping_add((y as u32 / 32).wrapping_mul(fbw).wrapping_mul(8192));
            for (page, (dst, t)) in row.chunks_mut(256).zip(cover.chunks(64)).enumerate() {
                let at = base.wrapping_add(page as u32 * 8192);
                for ((px, &trans), &offset) in dst.chunks_exact_mut(4).zip(t).zip(line) {
                    let a = (at.wrapping_add(offset) & 0x3f_ffff) as usize;
                    let v = u32::from_le_bytes(vram[a..a + 4].try_into().unwrap());
                    px.copy_from_slice(&((v & 0x00ff_ffff) | ((!trans as u32) << 24)).to_le_bytes());
                }
            }
        });
        out
    }

    /// Whole pages are contiguous across each 64x32 block. A wrapped or
    /// partial clear uses per-pixel addresses, with the same alpha rule.
    fn overlay_clear_plane(&mut self, rect: (u32, u32, u32, u32, u32, u32), floor: bool) {
        let (fbp, fbw, x0, y0, w, h) = rect;
        let l = luts();
        let a = a32(l, fbp, fbw, x0, y0);
        let len = w as usize * h as usize * 4;
        if x0 == 0 && w == fbw * 64 && y0 % 32 == 0 && h % 32 == 0 && a + len <= self.vram.len() {
            for px in self.vram[a..a + len].chunks_exact_mut(4) {
                let alpha = if floor { 0x80 } else { px[3] };
                px.copy_from_slice(&[0, 0, 0, alpha]);
            }
        } else {
            for y in y0..y0+h {
                for x in x0..x0+w {
                    let a = a32(l, fbp, fbw, x, y);
                    self.vram[a..a + 3].fill(0);
                    if floor { self.vram[a + 3] = 0x80; }
                }
            }
        }
        let x1 = (x0 + w).min(1024);
        if x0 >= x1 { return; }
        let clean = self.lean_clean((x0, y0, w, h)); // [PC] only the frame alpha can differ from a clear
        for y in y0..(y0 + h).min(1024) {
            let i = (y * 1024 + x0) as usize;
            let end = (y * 1024 + x1) as usize;
            if !self.ovl.m.is_empty() { self.ovl.m[i..end].fill(0); }
            if clean { continue; }
            self.ovl.t[i..end].fill(255);
            self.ovl.tb[i..end].fill(0);
            if !self.ovl.sub.is_empty() { self.ovl.sub[i..end].fill(0); }
            if !self.ovl.z.is_empty() {
                self.ovl.z[i..end].fill(0);
                self.ovl.z[PLANE+i..PLANE+end].fill(0);
            }
        }
    }
}
