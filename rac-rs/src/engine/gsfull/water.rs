//! R&C2 water surfaces for the native picture (rc2/native): the batches the game sends VU1 program 10 (the water surface [C: level 1 field 2700
//! RAC2_ONLYPROG=10 draws the swamp plane]), taken from VU1 data memory when the program starts, with the GS drawing state
//! (TEX0, ALPHA, ...) the GIF packets before it set.
//!
//! Program 10 input at TOP [C: decomp/vu1/prog10.s L_0080 / L_0498]: a GIF tag (NLOOP in the low 15 bits, PRE / PRIM), then
//! per vertex three qwords: ST (f32 s, t, q; the program multiplies them by its Q), RGBAQ (passed through untouched) and XYZ
//! (f32, transformed by the matrix at VU 932..935 (L_0080) or 937..940 (L_0498, clipped) and overwritten in place with the
//! screen XYZF). [I] world space: the matrix is the camera's (checked with RAC2_WATERLOG).

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

/// One vertex: ST (s, t, q), RGBA bytes, position.
#[derive(Clone, Copy, Debug, Default)]
pub struct WVert {
    pub st: [f32; 3],
    pub rgba: [u8; 4],
    pub xyz: [f32; 3],
}

/// One program-10 run: the GS state of the drawing context it uses and its vertices.
#[derive(Clone, Debug, Default)]
pub struct WaterBatch {
    pub prim: u64,
    pub tex0: u64,
    pub tex1: u64,
    pub clamp: u64,
    pub alpha: u64,
    pub test: u64,
    pub verts: Vec<WVert>,
    /// Which picture under this TEX0 word the batch draws with (water_takes.rs): 0 = the word's own (gsfull::texreq), n = the n-th
    /// picture the game uploaded for the word in this field (`water_takes::taken`). 0 unless a pack asks for takes.
    pub take: u8,
    /// The identity of what the game uploaded into the texture's and its palette's blocks in this field before the batch
    /// (`GifRegs::up_of`), 0 = nothing.
    pub up: u64,
    /// [b73 F] The batch's own transform as the program read it (VU1 data qwords 932..935: clip = x q0 + y q1 + z q2 + q3, W =
    /// component 3): the camera the game built the batch for (water_fit.rs `Cam::of_batch`). All 0 = unknown.
    pub cam: [[f32; 4]; 4],
}

/// The batches of the last overlay fields the pipe processed, oldest first, by EE field number (`publish`; the newest replaces
/// the water drawn, so water the game stops sending goes away). Normally `KEPT` fields, for the pack's frame smoothing (the swamp
/// water's grid and its camera-fixed layer follow the camera of their own field: rac2/water.rs blends two fields).
pub static WATER: Mutex<VecDeque<(u64, Arc<Vec<WaterBatch>>)>> = Mutex::new(VecDeque::new());

/// Fields of water batches kept.
pub const KEPT: usize = 4;

/// The overlay field `field` sent these batches (an older or equal field number starts the history again: a savestate load).
pub fn publish(field: u64, batches: Vec<WaterBatch>) {
    // A one-field-late display needs N-1 even if the worker has
    // published N+3 before its next queue wait. Preserve complete pairs.
    let keep = if crate::devtune::f32("shield_phase", 0.) > 0.5 { 8 } else { KEPT };
    if let Ok(mut w) = WATER.lock() {
        if w.back().is_some_and(|b| b.0 >= field) {
            w.clear();
        }
        w.push_back((field, Arc::new(batches)));
        while w.len() > keep {
            w.pop_front();
        }
    }
}

/// The kept fields' batches, oldest first.
pub fn fields() -> Vec<(u64, Arc<Vec<WaterBatch>>)> {
    WATER.lock().map(|w| w.iter().cloned().collect()).unwrap_or_default()
}

/// The VU1 program id of the water surface.
pub const WATER_PROG: u8 = 10;

/// GS register values as the GIF packets left them (A+D writes and tag PRIM), tracked over every path in field order.
#[derive(Clone)]
pub struct GifRegs {
    /// Register units left in the current packet (PACKED: qwords; REGLIST: 64-bit halves; IMAGE: qwords).
    left: u32,
    nregs: u32,
    regs: u64,
    k: u32,
    flg: u32,
    pub r: [u64; 0x64],
    /// Index of the next qword fed (the caller sets it to the field's qword count at each job start: overlay.rs `process_rc2`) and
    /// (BITBLTBUF DBP, PSM, index of its GIF tag) of every IMAGE packet fed this field (grab.rs `hud_from`).
    pub n: u32,
    pub img: Vec<(u32, u32, u32)>,
    /// (BITBLTBUF DBP, a hash of its rectangle and its data) of every host-to-local transfer fed this field (`up_of`); `up_open`: the
    /// last TRXDIR started one (IMAGE data belongs to it).
    pub ups: Vec<(u32, u64)>,
    up_open: bool,
}

/// One 64-bit word into a transfer's hash.
fn mix(h: u64, w: u64) -> u64 {
    (h ^ w).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(29)
}

impl Default for GifRegs {
    fn default() -> Self {
        GifRegs { left: 0, nregs: 0, regs: 0, k: 0, flg: 0, r: [0; 0x64], n: 0, img: Vec::new(), ups: Vec::new(), up_open: false }
    }
}

impl GifRegs {
    pub fn feed(&mut self, q: u128) {
        let at = self.n;
        self.n = at.wrapping_add(1);
        if self.left == 0 {
            let nloop = (q & 0x7fff) as u32;
            if (q >> 46) & 1 != 0 {
                self.r[0] = ((q >> 47) & 0x7ff) as u64;
            }
            self.flg = ((q >> 58) & 3) as u32;
            if self.flg == 2 && nloop > 0 {
                self.img.push((((self.r[0x50] >> 32) & 0x3fff) as u32, ((self.r[0x50] >> 56) & 0x3f) as u32, at));
            }
            self.nregs = match ((q >> 60) & 0xf) as u32 {
                0 => 16,
                n => n,
            };
            self.regs = (q >> 64) as u64;
            self.k = 0;
            self.left = match self.flg {
                0 => nloop * self.nregs,
                1 => nloop * self.nregs,
                _ => nloop,
            };
            return;
        }
        match self.flg {
            0 => {
                let reg = (self.regs >> (4 * self.k)) & 0xf;
                match reg {
                    0xe => {
                        let addr = ((q >> 64) & 0xff) as usize;
                        if addr < self.r.len() {
                            self.r[addr] = q as u64;
                        }
                        if addr == 0x53 {
                            // TRXDIR: a host-to-local transfer starts with the rectangle the three registers before it hold.
                            self.up_open = q as u64 & 3 == 0;
                            if self.up_open {
                                let h = [self.r[0x50], self.r[0x51], self.r[0x52]].iter().fold(0x5241_4333, |h, &w| mix(h, w));
                                self.ups.push((((self.r[0x50] >> 32) & 0x3fff) as u32, h));
                            }
                        }
                    }
                    0 => self.r[0] = (q as u64) & 0x7ff,
                    _ => {}
                }
                self.k = (self.k + 1) % self.nregs;
                self.left -= 1;
            }
            1 => self.left = self.left.saturating_sub(2),
            _ => {
                if let Some(u) = self.ups.last_mut().filter(|_| self.up_open) {
                    u.1 = mix(mix(u.1, q as u64), (q >> 64) as u64);
                }
                self.left -= 1;
            }
        }
    }

    /// The identity of this field's uploads a draw with `tex0` samples: the last transfer into the texture's first block and the last
    /// one into its palette's (rectangle and data hashed), 0 = neither got one this field. Equal data gives an equal identity.
    pub fn up_of(&self, tex0: u64) -> u64 {
        let last = |bp: u32| self.ups.iter().rev().find(|u| u.0 == bp).map_or(0, |u| u.1);
        let (t, c) = (last((tex0 & 0x3fff) as u32), last(((tex0 >> 37) & 0x3fff) as u32));
        if t | c == 0 { 0 } else { (t ^ c.rotate_left(17)) | 1 }
    }

    /// The batch state for the context PRIM bit 9 picks.
    pub fn batch(&self, prim: u64) -> WaterBatch {
        let c = ((prim >> 9) & 1) as usize;
        let tex0 = self.r[0x06 + c];
        WaterBatch { prim, tex0, tex1: self.r[0x14 + c], clamp: self.r[0x08 + c], alpha: self.r[0x42 + c], test: self.r[0x47 + c], verts: Vec::new(), take: 0, up: self.up_of(tex0), cam: [[0.0; 4]; 4] }
    }
}

/// [b73 F] VU1 data qword of the program-10 transform (the four rows `capture` logs as `matrix`).
const CAM_AT: usize = 932;

/// Reads one program-10 input block at `top` (VU1 data memory in qwords).
pub fn capture(data: &[[u32; 4]], top: usize, regs: &GifRegs) -> Option<WaterBatch> {
    let tag = data.get(top)?;
    let n = (tag[0] & 0x7fff) as usize;
    if n == 0 || top + 1 + 3 * n > data.len() {
        return None;
    }
    let lo = tag[0] as u64 | (tag[1] as u64) << 32;
    let prim = if (lo >> 46) & 1 != 0 { (lo >> 47) & 0x7ff } else { regs.r[0] };
    let mut b = regs.batch(prim);
    let f = |w: u32| f32::from_bits(w);
    for k in 0..n {
        let (st, c, p) = (data[top + 1 + 3 * k], data[top + 2 + 3 * k], data[top + 3 + 3 * k]);
        let v = WVert { st: [f(st[0]), f(st[1]), f(st[2])], rgba: c.map(|x| x.min(255) as u8), xyz: [f(p[0]), f(p[1]), f(p[2])] };
        if !v.xyz.iter().all(|x| x.is_finite()) {
            return None;
        }
        b.verts.push(v);
    }
    if let Some(m) = data.get(CAM_AT..CAM_AT + 4) {
        b.cam = std::array::from_fn(|i| m[i].map(f));
    }
    if std::env::var_os("RAC2_WATERLOG").is_some() {
        let m: Vec<[f32; 4]> = (CAM_AT..CAM_AT + 4).map(|a| data[a].map(f)).collect();
        eprintln!("water: {} verts prim {:#x} tex0 {:#x} alpha {:#x} test {:#x} tex1 {:#x} clamp {:#x} up {:#x} first {:?} matrix {:?}", n, prim, b.tex0, b.alpha, b.test, b.tex1, b.clamp, b.up, b.verts[0], m);
    }
    Some(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One upload as the game sends it: BITBLTBUF / TRXPOS / TRXREG / TRXDIR by A+D, then an IMAGE packet.
    fn upload(g: &mut GifRegs, dbp: u64, data: &[u128]) {
        let ad = |addr: u128, v: u64| v as u128 | addr << 64;
        g.feed(4 | 1 << 60 | 0xe << 64);
        for q in [ad(0x50, dbp << 32), ad(0x51, 0), ad(0x52, 64 | 64 << 32), ad(0x53, 0)] {
            g.feed(q);
        }
        g.feed(data.len() as u128 | 2 << 58);
        data.iter().for_each(|&q| g.feed(q));
    }

    /// A draw's upload identity follows the data in its texture's and its palette's blocks, not how often it was sent.
    #[test]
    fn an_upload_identity_follows_the_data() {
        let tex0 = 0x3106u64 | 0x3102 << 37;
        let mut g = GifRegs::default();
        assert_eq!(g.up_of(tex0), 0);
        upload(&mut g, 0x3102, &[1, 2]);
        upload(&mut g, 0x3106, &[3, 4, 5]);
        let dots = g.up_of(tex0);
        assert!(dots != 0 && g.batch(0).up == 0 && g.up_of(0x2000) == 0);
        // Another texture's upload and a local copy (TRXDIR 2, its "data" is not an upload's) leave it alone.
        upload(&mut g, 0x311a, &[9; 4]);
        g.feed(1 | 1 << 60 | 0xe << 64);
        g.feed(2 | 0x53 << 64);
        g.feed(2 | 2 << 58);
        g.feed(7);
        g.feed(8);
        assert_eq!(g.up_of(tex0), dots);
        // Another picture into the same blocks: a new identity; the first picture again: the first identity.
        upload(&mut g, 0x3106, &[3, 4, 6]);
        let tint = g.up_of(tex0);
        assert!(tint != dots && tint != 0);
        upload(&mut g, 0x3106, &[3, 4, 5]);
        assert_eq!(g.up_of(tex0), dots);
    }
}
