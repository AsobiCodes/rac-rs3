//! GS -> EE downloads (TRXDIR 1) and the uploads that give the picture back (the frozen pause / menu backdrop).
//!
//! A real PS2 game that freezes the picture behind a menu reads the finished picture out of the GS into main memory (BITBLTBUF source,
//! TRXDIR 1, then a VIF1 DMA with DIR = 0) and later, every field, uploads that memory image back (TRXDIR 0) [C: R&C3 PAL pause menu,
//! trace `RAC_GS_TRXLOG` run r3g_t1: 56 downloads of 64 x 64 PSMCT24 with SBW 1 at blocks 0x1e00 .. 0x2bc0 = the 512 x 448 picture].
//! The oracle never makes the DMA download (its GS runs on another thread one field later, so EE memory cannot be filled in time):
//! the memory image is junk and the upload shows it as noise. The GS keeps instead what each download would have read (`Snap`) and an
//! upload whose destination is exactly a download's source rectangle (same base, width, format, position, size) writes that picture
//! back instead of the uploaded data. [I] Exact as long as the EE does not change the image between the two transfers (the games
//! dim / blur it with GS sprites afterwards); an EE-side read of the pixels (a brightness probe) still sees junk.

use super::*;

/// A download's source rectangle: (BP, BW, PSM, x, y, w, h).
type Key = (u32, u32, u32, u32, u32, u32, u32);

/// What one download read: its rectangle and pixels (row-major, `rd_px` values).
pub(super) struct Snap {
    key: Key,
    px: Vec<u32>,
}

/// At most this many kept downloads (the oldest go first); R&C3's pause grab is 56.
const MAX_SNAPS: usize = 256;

impl Gs {
    /// TRXDIR 1: keep what the download reads (after every deferred upload and queued draw).
    pub(super) fn download(&mut self) {
        let (bb, pos, rr) = (self.r[0x50], self.r[0x51], self.r[0x52]);
        let key: Key = (
            (bb & 0x3fff) as u32,
            ((bb >> 16) & 0x3f) as u32,
            ((bb >> 24) & 0x3f) as u32,
            (pos & 0x7ff) as u32,
            ((pos >> 16) & 0x7ff) as u32,
            (rr & 0xfff) as u32,
            ((rr >> 32) & 0xfff) as u32,
        );
        let (bp, bw, psm, x0, y0, w, h) = key;
        if w == 0 || h == 0 || w * h > 1024 * 1024 {
            return;
        }
        self.flush_all();
        self.fine_kept([bp, bw, psm, x0, y0, w, h], false);
        self.finish();
        let l = luts();
        let m = self.vram.as_ptr();
        let mut px = Vec::with_capacity((w * h) as usize);
        for y in 0..h {
            for x in 0..w {
                px.push(unsafe { rd_px(m, l, psm, bp, bw, x0 + x, y0 + y) });
            }
        }
        self.snaps.retain(|s| s.key != key);
        if self.snaps.len() >= MAX_SNAPS {
            self.snaps.remove(0);
        }
        self.snaps.push(Snap { key, px });
    }

    /// TRXDIR 0 start: an upload into exactly a download's rectangle writes the downloaded picture now and drops its own data
    /// (`image` while `dl_restore`). True when it did.
    pub(super) fn restore_upload(&mut self) -> bool {
        if self.snaps.is_empty() {
            return false;
        }
        let (bb, pos, rr) = (self.r[0x50], self.r[0x51], self.r[0x52]);
        let key: Key = (
            ((bb >> 32) & 0x3fff) as u32,
            ((bb >> 48) & 0x3f) as u32,
            ((bb >> 56) & 0x3f) as u32,
            ((pos >> 32) & 0x7ff) as u32,
            ((pos >> 48) & 0x7ff) as u32,
            (rr & 0xfff) as u32,
            ((rr >> 32) & 0xfff) as u32,
        );
        let Some(i) = self.snaps.iter().position(|s| s.key == key) else { return false };
        let (bp, bw, psm, x0, y0, w, h) = key;
        let (lo, hi) = span(psm, bp, bw, x0, y0, w, h);
        self.layers_note_upload(lo, hi);
        self.flush(lo, hi);
        self.fine_kept([bp, bw, psm, x0, y0, w, h], true);
        self.finish();
        let l = luts();
        let m = self.vram.as_mut_ptr();
        let px = &self.snaps[i].px;
        for y in 0..h {
            for x in 0..w {
                unsafe { wr_px(m, l, psm, bp, bw, x0 + x, y0 + y, px[(y * w + x) as usize]) };
            }
        }
        self.dl_restore = true;
        self.stats.dl_restores += 1;
        true
    }

    /// [PC] The kept downloads, for the finer picture that takes over (crate::gsfine).
    pub(crate) fn snap_list(&self) -> impl Iterator<Item = ([u32; 7], &[u32])> {
        self.snaps.iter().map(|s| ([s.key.0, s.key.1, s.key.2, s.key.3, s.key.4, s.key.5, s.key.6], &s.px[..]))
    }

    /// [PC] Part `r` of a kept download as the finer picture had it.
    pub(crate) fn snap_part(&mut self, r: &[u32; 7], px: &[u32]) {
        let [bp, bw, psm, x, y, w, h] = *r;
        for s in &mut self.snaps {
            let k = s.key;
            if (k.0, k.1, k.2) != (bp, bw, psm) || x < k.3 || y < k.4 || x + w > k.3 + k.5 || y + h > k.4 + k.6 {
                continue;
            }
            for (i, v) in px.iter().enumerate() {
                let i = i as u32;
                s.px[((y - k.4 + i / w) * k.5 + x - k.3 + i % w) as usize] = *v;
            }
        }
    }

    /// [PC] The 4 MB, to write into (after `finish`).
    pub(crate) fn fine_mem(&mut self) -> *mut u8 {
        self.vram.as_mut_ptr()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ad(g: &mut Gs, addr: u64, v: u64) {
        g.gif(1u128 | 1 << 15 | 1 << 60 | 0xe << 64);
        g.gif(v as u128 | (addr as u128) << 64);
    }

    /// BITBLTBUF for a transfer in format `psm` with buffer width 1 at block `bp` (both the source and the destination field).
    fn buf(bp: u64, psm: u64) -> u64 {
        bp | 1 << 16 | psm << 24 | bp << 32 | 1 << 48 | psm << 56
    }

    fn upload(g: &mut Gs, bp: u64, psm: u64, val: u128) {
        ad(g, 0x50, buf(bp, psm));
        ad(g, 0x51, 0);
        ad(g, 0x52, 4 | 4 << 32);
        ad(g, 0x53, 0);
        g.gif(4u128 | 1 << 15 | 2 << 58);
        for _ in 0..4 {
            g.gif(val);
        }
    }

    fn download(g: &mut Gs, bp: u64, psm: u64) {
        ad(g, 0x50, buf(bp, psm));
        ad(g, 0x51, 0);
        ad(g, 0x52, 4 | 4 << 32);
        ad(g, 0x53, 1);
    }

    #[test]
    fn upload_into_a_downloaded_rectangle_gives_the_picture_back() {
        let mut g = Gs::new(vec![0u8; VRAM_SIZE], 0);
        g.lazy = false;
        let pic = 0x0055_6677_0055_6677_0055_6677_0055_6677u128;
        upload(&mut g, 0x1e00, 0, pic);
        download(&mut g, 0x1e00, 0);
        // the area is cleared, then the junk memory image is uploaded back: the GS shows the downloaded picture
        upload(&mut g, 0x1e00, 0, 0);
        upload(&mut g, 0x1e00, 0, 0xdead_beef_dead_beef_dead_beef_dead_beef);
        assert_eq!(g.rd_px(0, 0x1e00, 1, 3, 3), 0x0055_6677);
        // another rectangle (block) is a normal upload
        upload(&mut g, 0x1e40, 0, 0x1111_2222_1111_2222_1111_2222_1111_2222);
        assert_eq!(g.rd_px(0, 0x1e40, 1, 0, 0), 0x1111_2222);
        // a later download of the same rectangle (after the GS drew something else there) replaces the kept picture
        for (x, y) in (0..4).flat_map(|y| (0..4).map(move |x| (x, y))) {
            g.wr_px(0, 0x1e00, 1, x, y, 0x42);
        }
        download(&mut g, 0x1e00, 0);
        upload(&mut g, 0x1e00, 0, pic);
        assert_eq!(g.rd_px(0, 0x1e00, 1, 2, 1), 0x42);
        assert_eq!(g.stats.dl_restores, 3);
    }
}
