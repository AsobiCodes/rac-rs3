//! The overlay's front layer. In overlay mode (`overlay.rs`) the software GS draws the effects of a field into ONE see-through
//! picture with ONE depth per pixel (`ovl_vote.rs`); the window tests that depth against the native picture. An explosion is many
//! additive fire sprites which the PS2 z-tests one by one against the mobies drawn before them: a piece of debris in the middle
//! of the fire hides the sprites behind it and is covered by the ones in front. With one depth the whole sum of the fire landed
//! either in front of the piece (it vanished) or behind it (it showed plain, a dark fragment) [C: R&C3 Veldin, runs x5n / x5c /
//! x5g: the pieces are complete in the native picture, wrong only under the overlay].
//!
//! With the layer on (`set_on`, a pack's choice; off for every other game):
//! - the moby program's runs are not skipped but run as Z-ONLY draws (segment id `ZONLY`; `overlay::VifOverlay::exec`): their
//!   prims write the game's own moby depth into the plane `mz` and nothing else (`Ctx::ozonly`);
//! - an effect pixel in front of that depth (`gs_raster::front_of`) lands in this layer's own colour buffer and planes, every
//!   other pixel in the overlay's as before;
//! - the window draws the front layer with its own depth first, then the overlay (`viewer/gpu/ov_front.rs`): fire behind a moby
//!   is hidden by the native moby, fire in front of it covers it.
//!
//! The colour buffer has GS memory's size and addressing (the same `a32` / `rd_px` / `wr_px` with another base pointer). All planes
//! are allocated once, at the first field that needs them, and never move: the raster workers reach them through raw pointers.
use super::gs_mem::{luts, rd_px, unpack_col, VRAM_SIZE};
use super::ovl_vote::PLANE;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

/// The VU1 program id of a Z-only moby segment (`vif::Out::segs`): free in the id space (0..=12 the programs, 14 the extra effect
/// id, 15 unknown), never an effect id (`overlay::progs`).
pub const ZONLY: u8 = 13;

static ON: AtomicBool = AtomicBool::new(false);

/// The pack wants the front layer (R&C3). Find-out switch `RAC_OVLFRONT=0`: off.
pub fn set_on(on: bool) {
    ON.store(on && std::env::var("RAC_OVLFRONT").map_or(true, |v| v.trim() != "0"), Relaxed);
}

pub fn on() -> bool {
    ON.load(Relaxed)
}

/// [b17 D] Find-out probe `RAC_FRONTPIX=x:y0-y1;x:y0-y1` (GS pixels): `Gs::overlay_depth` and `Front::picture` print what they read
/// and decide there (vote, moby plane, moby around, see-through byte, depth). Off (no env var): one OnceLock read per present.
pub fn frontpix() -> &'static [(u32, u32, u32)] {
    static P: std::sync::OnceLock<Vec<(u32, u32, u32)>> = std::sync::OnceLock::new();
    P.get_or_init(|| {
        let v = std::env::var("RAC_FRONTPIX").unwrap_or_default();
        v.split(';')
            .filter_map(|c| {
                let (x, r) = c.split_once(':')?;
                let (a, b) = r.split_once('-')?;
                Some((x.trim().parse().ok()?, a.trim().parse().ok()?, b.trim().parse().ok()?))
            })
            .collect()
    })
}

/// [b17 D] Is GS pixel (x, y) one `frontpix` names?
pub fn frontpix_at(p: &[(u32, u32, u32)], x: u32, y: u32) -> bool {
    p.iter().any(|&(px, a, b)| px == x && (a..=b).contains(&y))
}

/// [b17 D] Presents read so far (stamped on the FRONTPIX lines).
pub static FRONTPIX_N: AtomicU64 = AtomicU64::new(0);

/// The head start the window gives an overlay pixel over the native picture: it is tested at depth / 1.012 - 0.15 m
/// (`viewer/gpu/ov_depth.rs`, the fragment shader's `fd / 1.012 - 0.15`; keep the two in step).
const LEAD: (f32, f32) = (1.012, 0.15);
/// How far behind the moby's own depth (metres, after the head start) a pixel the PS2 hides behind that moby is tested.
const BEHIND_M: f32 = 0.10;

/// The largest GS Z an effect pixel votes with when the PS2's z test hides it behind a moby of GS Z `mz` (`gs_raster::front_of`):
/// the depth whose window test lands `BEHIND_M` behind the moby, so the native moby covers the pixel as the PS2's did.
pub fn behind(mz: u32) -> u32 {
    behind_with(mz, super::layer_tris::z_offset())
}

fn behind_with(mz: u32, c: f32) -> u32 {
    let d = (super::layer_tris::depth_with(mz, c) + LEAD.1 + BEHIND_M) * LEAD.0;
    (524288.0 / d - c).floor().max(1.0) as u32
}

/// [b14 F] How far in front of the moby's own depth (after the head start) a front-layer pixel over that moby is tested: metres plus
/// a share of the distance (the native mesh is always the near LOD, the PS2's farther ones are coarser and posed a field apart), and
/// never nearer than `FRONT_KEEP` of the moby's depth.
const FRONT_M: f32 = 0.5;
const FRONT_SHARE: f32 = 0.02;
const FRONT_KEEP: f32 = 0.5;

/// The depth (metres, as the front picture holds it) a front-layer pixel over a moby at `moby_m` metres is drawn with at most: the
/// window tests it (after the head start) `FRONT_M` + `FRONT_SHARE` of the distance in front of the moby. The PS2 put that pixel in
/// front of the moby (its z test passed against the moby's depth, `gs_raster::front_of`), so it must cover the NATIVE moby there too,
/// whose surface may lie nearer than the PS2's [C: R&C3 Veldin, runs r2_sb_n n000233..238: the robot's gun arm showed as dark
/// stair-edged pieces through holes in the Shock Blaster flash; flash GS Z 18113..19782, ZTST GEQUAL, no z write (b13 E4 GSPIX)].
fn in_front_m(moby_m: f32) -> f32 {
    let t = (moby_m * (1.0 - FRONT_SHARE) - FRONT_M).max(moby_m * FRONT_KEEP);
    (t + LEAD.1) * LEAD.0
}

/// The window depth (metres) of a front-layer pixel whose voted GS Z is `zv` over the field's moby depth `mz` (0 = no moby; both GS Z,
/// larger = nearer), with `depth` turning a GS Z into metres: the pixel's own depth, pulled to `in_front_m` of the moby when the pixel
/// lies in front of that moby. A pixel behind `mz` (a moby drawn after it covered it on the PS2: it stays hidden behind the native
/// moby), the cosmos and an empty pixel keep their depth.
pub(super) fn front_depth(zv: u32, mz: u32, depth: &impl Fn(u32) -> f32) -> f32 {
    let own = depth(zv);
    if mz == 0 || zv < mz || zv >= super::ovl_vote::SPACE {
        return own;
    }
    own.min(in_front_m(depth(mz)))
}

/// [b15 D3] Where an effect pixel of GS Z `z` (masked) stands against the field's moby depth `mz` (both GS Z, larger = nearer) under
/// its draw's z test (`zte`, `ztst`: 0 NEVER, 1 ALWAYS, 2 GEQUAL, 3 GREATER).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moby {
    /// The PS2's z test passes against the moby: the pixel covers it.
    Over,
    /// The PS2's z test fails against the moby drawn before it: nothing is written (no colour, no depth, no vote) [C: R&C3 Veldin,
    /// runs d15_pix3 / d15_pix3g, gs pixel 305,160 field 233: the Shock Blaster flash sprites (TEST 0x53001, ZTST GEQUAL, Z 18080..
    /// 19681) behind the robot (Z 20690..20710) are not drawn on the PS2, the native overlay summed ~27 of them].
    Rejected,
    /// Behind the moby without a z test (or no moby, `mz` 0): the pixel keeps the draw's own destination.
    Behind,
}

pub fn against(z: u32, mz: u32, zte: bool, ztst: u32) -> Moby {
    if mz == 0 {
        return Moby::Behind;
    }
    let tested = zte && ztst >= 2;
    if z > mz || (z == mz && !(tested && ztst == 3)) {
        Moby::Over
    } else if tested {
        Moby::Rejected
    } else {
        Moby::Behind
    }
}

/// [b15 D3] The smallest GS Z (larger = nearer) whose window depth is `in_front_m` of the moby of GS Z `mz`, never under `mz`; 0 for
/// no moby. [b17 D, review 16 A n1] No longer used by the raster (the floor is applied at read time, `front_depth`): the tests' measure
/// of the margin only.
#[cfg(test)]
fn in_front_z_with(mz: u32, c: f32) -> u32 {
    if mz == 0 {
        return 0;
    }
    (524288.0 / in_front_m(super::layer_tris::depth_with(mz, c)) - c).ceil().max(mz as f32) as u32
}

/// A Z-only moby pixel of GS Z `mz` over the overlay pixel whose voted depth is `*p`: a pixel drawn BEFORE the moby and behind it
/// (0 = none; the cosmos and the HUD are above every moby Z) is one the PS2's moby then painted over. Its vote sinks to the depth the
/// window hides behind the native moby, as for the pixels drawn after the moby (`gs_raster::front_of`). The game draws its mobies in
/// list order: an effect-like moby that stays in the overlay (a glow ball with depth writes) can come before the moby standing in
/// front of it [C: R&C3 level 35, runs l35px6g / l35px6n: the purple ball, Z 26333, is drawn before the robot inside it, Z 26923;
/// the ball covered all of the robot but its nearest part].
///
/// [b18 R1, review 17 A M3] b17 D also sank a pixel IN FRONT of the moby where the moby passed its z test against the GS z buffer
/// (review 16 m3, no scene seen). Removed: in an overlay field the GS never draws the world, so that buffer holds zeros or a stale
/// world [C: ovl_vote.rs "no GS Z buffer of the world", gs.rs `menu_z_reset`] and the rule cut moby-shaped holes in effects that lie
/// in front of a native wall with the moby behind it. Back to b16. The Shock Blaster flash fix does not use it: the flash lies
/// BEHIND the robot [C: run d17_pix1, vote 26..27.7 m, robot ~24.2 m] and is handled by `read_depth`.
///
/// # Safety
/// `p` points into the overlay's depth plane, inside the rect the calling raster job owns.
#[inline(always)]
pub unsafe fn sink(p: *mut u32, mz: u32) {
    let zo = *p;
    if zo != 0 && zo < mz {
        *p = zo.min(behind(mz));
    }
}

/// [b17 D2] How many GS pixels around an overlay pixel `moby_around` looks for the PS2's moby. The native moby (near LOD, own
/// rounding) reaches up to ~1.2 GS pixels past the PS2's edge, and the window's bilinear effect depth (`ov_depth.rs fx_depth`) blends
/// the texel under a window pixel with its right / lower neighbour: a window pixel covered by that native edge can read a texel two
/// GS pixels from the PS2 moby. With 1 (3 x 3, b17 D) that texel kept its far depth, and its blend with the lifted texel next to it
/// (~25 m) still lay behind the native robot: a thin grey stroke through the Shock Blaster flash [C: runs d17_fix1 / d2_pix1,
/// RAC_FRONTPIX GS column 303: mz 0, no moby in its 3 x 3, the robot from column 305; window x 759 = GS 303.6].
pub const AROUND: usize = 2;

/// [b16 D5] The nearest moby GS Z (largest; 0 = none) of the field's moby plane `mz` in the (2 AROUND + 1)^2 pixels around (x, y).
///
/// # Safety
/// `mz` is a 1024 x 1024 plane no raster job writes (`Gs::finish`).
pub unsafe fn moby_around(mz: *const u32, x: usize, y: usize) -> u32 {
    let mut m = 0;
    for yy in y.saturating_sub(AROUND)..(y + AROUND + 1).min(1024) {
        for xx in x.saturating_sub(AROUND)..(x + AROUND + 1).min(1024) {
            m = m.max(*mz.add(yy * 1024 + xx));
        }
    }
    m
}

/// [b17 D2] `moby_around` for a whole w x h picture in two cheap passes: `row_max_into` = per pixel the nearest moby Z within AROUND
/// pixels on its row (rows where `want` is false stay 0), then `around_from` = the max of that over AROUND rows above / below. Same
/// answer as `moby_around` (test `the_split_search_matches_the_square_search`), 2 (2 AROUND + 1) reads per pixel instead of
/// (2 AROUND + 1)^2.
/// [b18 R1, review 17 A n1] Built for `reach(h)` rows (AROUND past the picture, as `moby_around` reads) from `moby_rows`, so a moby
/// pixel just right of / below the picture counts as in the square search; `into` is reused (`GsOvl`, review n2).
///
/// # Safety
/// `mz` is a 1024 x 1024 plane no raster job writes (`Gs::finish`); w, h <= 1024.
pub unsafe fn row_max_into(mz: *const u32, w: usize, h: usize, want: impl Fn(usize) -> bool, into: &mut Vec<u32>) {
    into.clear();
    into.resize(w * h, 0);
    for y in (0..h).filter(|&y| want(y)) {
        // SAFETY: the caller's contract (a 1024 x 1024 plane, y < h <= 1024).
        let row = unsafe { std::slice::from_raw_parts(mz.add(y * 1024), 1024) };
        let dst = &mut into[y*w..(y+1)*w];
        for (x, v) in dst.iter_mut().enumerate() {
            *v = row[x];
        }
        // Fixed-width slices let the compiler vectorize the interior. Each
        // direction stops at the plane edge, including the off-picture halo.
        for r in 1..=AROUND {
            for (v, &z) in dst.iter_mut().skip(r).zip(row) { *v = (*v).max(z); }
            for (v, &z) in dst.iter_mut().zip(&row[r..]) { *v = (*v).max(z); }
        }
    }
}

/// [b18 R1, review 17 A n1] Rows / columns the moby search of a w (or h) pixel picture reads: AROUND past it, inside the plane.
pub fn reach(n: usize) -> usize {
    (n + AROUND).min(1024)
}

/// [b18 R1, review 17 A n1] Per row of `reach(h)`: does it hold a moby pixel in its first `reach(w)` columns (`into`, reused).
///
/// # Safety
/// As `row_max_into`.
pub unsafe fn moby_rows(mz: *const u32, w: usize, h: usize, into: &mut Vec<bool>) {
    let rw = reach(w);
    into.clear();
    // SAFETY: the caller's contract; y < reach(h) <= 1024, rw <= 1024.
    into.extend((0..reach(h)).map(|y| unsafe { std::slice::from_raw_parts(mz.add(y * 1024), rw) }.iter().any(|&z| z != 0)));
}

/// [b17 D2] The nearest moby Z around (x, y) from `row_max_into`'s plane (w x h): the max over the rows within AROUND.
pub fn around_from(rm: &[u32], w: usize, h: usize, x: usize, y: usize) -> u32 {
    (y.saturating_sub(AROUND)..(y + AROUND + 1).min(h)).map(|yy| rm[yy * w + x]).max().unwrap_or(0)
}

/// [b17 D] How far behind the nearest moby around (`moby_around`) an overlay pixel beside the PS2's moby may lie and still be lifted
/// in front of it (`read_depth`): a share of the moby's depth plus metres. The Shock Blaster flash lies ~3.5 m behind the robot at
/// ~24 m [C: run d17_pix1]; an effect far behind (a sky glow at 200 m beside a moby at 20 m, a wall between them) keeps its depth.
const LIFT_SHARE: f32 = 0.25;
const LIFT_M: f32 = 1.0;

/// [b17 D] The window depth (metres) of an overlay pixel with voted GS Z `zv`, the field's moby Z `mz` under it and `m` = the nearest
/// moby Z around it (`moby_around`; only read when `mz` is 0, pass 0 otherwise).
/// - `mz` != 0 (inside the PS2 moby's footprint): `front_depth` (b16 D4) as before.
/// - `mz` == 0, `m` != 0 (the pixel lies beside the PS2's moby, which did not cover it: the PS2 shows every effect drawn there): the
///   pixel is tested in front of that moby (`front_depth` of `max(zv, m)` over `m`) when it lies at most `LIFT_SHARE` + `LIFT_M`
///   behind it. The native moby is the near LOD posed a field apart and can reach one pixel past the PS2's; drawn with its own depth
///   the effect pixel hid behind that native edge: the moby's dark edge showed as a thin line through the flash [C: R&C3 Veldin, run
///   d17_pix1 (RAC_FRONTPIX, b17 D) GS column 304 rows 153..161, fields of shots 236..241: mz 0, m 20690..20885 (the robot in
///   column 305), vote 18341..19690 = the flash sprites (~26..27.7 m, the robot ~24.2 m); the green layer sprites in front of the
///   robot do not reach that column in those fields, so b16 D5's near-plane rule (a strong draw in front of `m`) never fired there].
/// - otherwise (no moby around, or far behind it, the cosmos): the pixel's own depth.
pub(super) fn read_depth(zv: u32, mz: u32, m: u32, depth: &impl Fn(u32) -> f32) -> f32 {
    if mz == 0 && m != 0 && zv < super::ovl_vote::SPACE {
        let dm = depth(m);
        if depth(zv) <= dm * (1.0 + LIFT_SHARE) + LIFT_M {
            return front_depth(zv.max(m), m, depth);
        }
    }
    front_depth(zv, mz, depth)
}

/// What the raster workers reach: the moby depth plane, the colour buffer and the planes (see-through, boost, depth + weights).
#[derive(Clone, Copy)]
pub struct Ptrs {
    pub mz: *mut u32,
    pub col: *mut u8,
    pub lay: [usize; 3],
}

pub struct Front {
    _mem: (Box<[u32]>, Box<[u8]>, Box<[u8]>, Box<[u8]>, Box<[u32]>),
    pub p: Ptrs,
    /// A pixel landed in the layer since its last clear (set by the workers).
    pub used: AtomicBool,
    /// [b13 P2] What `clear_layer` must clear: words 0..16 = plane rows 0..1024 (bit = row), words 16..24 = the colour buffer's
    /// 8 KB pages 0..512 (bit = page). Set by the workers before they write there (`mark`).
    dirty: [AtomicU64; 24],
}

/// [b13 P2] RAC_FRONT_FULLCLEAR=1: `clear_layer` clears the whole layer (14 MB) as before the dirty rows / pages (the A/B proof).
fn full_clear() -> bool {
    static V: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *V.get_or_init(|| std::env::var("RAC_FRONT_FULLCLEAR").is_ok_and(|v| v != "0"))
}

#[inline(always)]
fn set_bit(w: &AtomicU64, bit: usize) {
    let m = 1u64 << (bit & 63);
    if w.load(Relaxed) & m == 0 {
        w.fetch_or(m, Relaxed);
    }
}

unsafe impl Send for Front {}
unsafe impl Sync for Front {}

/// The layer's picture of one field (`Gs::overlay_front`), as the overlay's own: premultiplied rgb with alpha = the covered share,
/// view depth in metres per pixel (0 = none), the boost plane (empty = none).
pub struct FrontPic {
    pub rgba: Vec<u8>,
    pub depth: Vec<f32>,
    pub boost: Vec<u8>,
}

impl Front {
    pub fn new() -> Box<Front> {
        let mut mem = (vec![0u32; PLANE].into_boxed_slice(), vec![0u8; VRAM_SIZE].into_boxed_slice(), vec![255u8; PLANE].into_boxed_slice(), vec![0u8; PLANE].into_boxed_slice(), vec![0u32; 2 * PLANE].into_boxed_slice());
        let p = Ptrs { mz: mem.0.as_mut_ptr(), col: mem.1.as_mut_ptr(), lay: [mem.2.as_mut_ptr() as usize, mem.3.as_mut_ptr() as usize, mem.4.as_mut_ptr() as usize] };
        Box::new(Front { _mem: mem, p, used: AtomicBool::new(false), dirty: [const { AtomicU64::new(0) }; 24] })
    }

    /// No moby depth (a new field). [b17 D] The b16 D5 near plane is gone (`read_depth`).
    ///
    /// # Safety
    /// No raster job is in flight (`Gs::finish`).
    pub unsafe fn clear_mz(&self) {
        std::ptr::write_bytes(self.p.mz, 0, PLANE);
    }

    /// An effect pixel of the overlay (frame word `old`, see-through share `te` in 255ths, its vote and weight) moves into the layer
    /// at frame address `fa` / plane position `pos`, UNDER what the layer holds there (those pixels are in front of a moby: nearer):
    /// P = Pf + Pe Tf, T = Te Tf. The layer's own depth stays; an empty layer pixel takes the effect's (`gs_raster::hud_over_fx`).
    ///
    /// # Safety
    /// `fa` / `pos` lie inside the rect the calling raster job owns.
    pub unsafe fn take(&self, fa: usize, pos: usize, old: u32, te: u32, vote: (u32, u32)) {
        self.mark(fa, pos >> 10);
        let fp = self.p.col.add(fa) as *mut u32;
        let (ft, fb) = ((self.p.lay[0] as *mut u8).add(pos), (self.p.lay[1] as *mut u8).add(pos));
        let (fo, tf) = (fp.read_unaligned(), *ft as u32 + 2 * *fb as u32);
        let mut w = fo & 0xff00_0000;
        for s in [0, 8, 16] {
            w |= ((fo >> s & 0xff) + (old >> s & 0xff) * tf / 255).min(255) << s;
        }
        fp.write_unaligned(w);
        let t = te * tf / 255;
        (*ft, *fb) = (t.min(255) as u8, (t.min(765).saturating_sub(255) / 2) as u8);
        let fz = (self.p.lay[2] as *mut u32).add(pos);
        if *fz == 0 {
            (*fz, *fz.add(PLANE)) = vote;
        }
        if !self.used.load(Relaxed) {
            self.used.store(true, Relaxed);
        }
    }

    /// The layer empty again: black, all see-through, no depth.
    ///
    /// # Safety
    /// No raster job is in flight (`Gs::finish`).
    pub unsafe fn clear_layer(&self) {
        if full_clear() {
            std::ptr::write_bytes(self.p.col, 0, VRAM_SIZE);
            std::ptr::write_bytes(self.p.lay[0] as *mut u8, 255, PLANE);
            std::ptr::write_bytes(self.p.lay[1] as *mut u8, 0, PLANE);
            std::ptr::write_bytes(self.p.lay[2] as *mut u32, 0, 2 * PLANE);
            self.dirty.iter().for_each(|w| w.store(0, Relaxed));
        } else {
            // [b13 P2] Only the rows / pages a worker marked: the same layer as the whole clear (every write is marked first).
            for (wi, w) in self.dirty.iter().enumerate() {
                let mut m = w.swap(0, Relaxed);
                while m != 0 {
                    let i = (wi % 16) * 64 + m.trailing_zeros() as usize;
                    m &= m - 1;
                    if wi < 16 {
                        let r = i * 1024;
                        std::ptr::write_bytes((self.p.lay[0] as *mut u8).add(r), 255, 1024);
                        std::ptr::write_bytes((self.p.lay[1] as *mut u8).add(r), 0, 1024);
                        std::ptr::write_bytes((self.p.lay[2] as *mut u32).add(r), 0, 1024);
                        std::ptr::write_bytes((self.p.lay[2] as *mut u32).add(PLANE + r), 0, 1024);
                    } else {
                        std::ptr::write_bytes(self.p.col.add(i * 8192), 0, 8192);
                    }
                }
            }
        }
        self.used.store(false, Relaxed);
    }

    /// [b13 P2] A worker is about to write the colour word at byte `fa` (and its next 3 bytes) and plane row `row` (>= 1024: none).
    #[inline(always)]
    pub fn mark(&self, fa: usize, row: usize) {
        if row < 1024 {
            set_bit(&self.dirty[row >> 6], row);
        }
        for a in [fa, fa + 3] {
            let pg = (a >> 13) & 511;
            set_bit(&self.dirty[16 + (pg >> 6)], pg);
        }
    }

    /// The layer's w x h picture read from (0, 0) of the overlay buffer (FBP blocks, FBW); `depth` turns a voted GS Z into metres.
    /// [b14 F] A pixel in front of the field's moby depth is drawn in front of that moby (`front_depth`): the moby plane is read
    /// here, before `clear_mz` of the next field (`Gs::front_reset` runs after this field's present).
    ///
    /// # Safety
    /// No raster job is in flight (`Gs::finish`).
    pub unsafe fn picture(&self, fbp: u32, fbw: u32, w: u32, h: u32, depth: impl Fn(u32) -> f32) -> FrontPic {
        let l = luts();
        let n = (w * h) as usize;
        let mut out = FrontPic { rgba: vec![0; n * 4], depth: vec![0.0; n], boost: Vec::new() };
        let (t, tb, z) = (self.p.lay[0] as *const u8, self.p.lay[1] as *const u8, self.p.lay[2] as *const u32);
        let probe = frontpix();
        for y in 0..h.min(1024) {
            // [b159 G1-4] A row no pixel was marked in (`mark`) is as `clear_layer` left it: black, see-through, no depth = the zeros here.
            if self.dirty[y as usize >> 6].load(Relaxed) >> (y & 63) & 1 == 0 {
                continue;
            }
            for x in 0..w.min(1024) {
                let (i, o) = ((y * 1024 + x) as usize, (y * w + x) as usize);
                let c = unpack_col(0, rd_px(self.p.col, l, 0, fbp, fbw, x, y), 0x80);
                out.rgba[o * 4..o * 4 + 3].copy_from_slice(&c[..3]);
                out.rgba[o * 4 + 3] = 255 - *t.add(i);
                let zv = *z.add(i);
                if zv != 0 && zv != u32::MAX {
                    out.depth[o] = front_depth(zv, *self.p.mz.add(i), &depth);
                }
                if !probe.is_empty() && frontpix_at(probe, x, y) {
                    eprintln!("FRONTPIX front n{} {x},{y} rgb {:?} t {} zv {zv} mz {} -> {}", FRONTPIX_N.load(Relaxed), &c[..3], *t.add(i), *self.p.mz.add(i), out.depth[o]);
                }
                let b = *tb.add(i);
                if b != 0 {
                    if out.boost.is_empty() {
                        out.boost = vec![0; n];
                    }
                    out.boost[o] = b;
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A pixel hidden behind a moby is tested behind that moby's depth by the window, on every level's Z offset and at any distance.
    #[test]
    fn a_hidden_pixel_is_tested_behind_its_moby() {
        for c in [480.0f32, 142.76, 96.0] {
            for mz in [300u32, 5000, 26923, 200_000, 4_000_000] {
                let (b, moby) = (behind_with(mz, c), super::super::layer_tris::depth_with(mz, c));
                let tested = super::super::layer_tris::depth_with(b, c) / LEAD.0 - LEAD.1;
                assert!(b <= mz && tested >= moby + BEHIND_M * 0.99, "c {c} mz {mz}: {b}, {tested} against {moby}");
            }
        }
        // The level 35 case: the glow at Z 26333 behind the robot at 26923 no longer passes the head start.
        assert!(behind_with(26923, 480.0) < 26333);
    }

    /// [b15 D3] The PS2's z test against the moby: GEQUAL passes at equal depth, GREATER does not; a pixel behind the moby is dropped
    /// only by a z-tested draw (GEQUAL / GREATER); ALWAYS / NEVER / no test keep it; no moby keeps every pixel as it is.
    #[test]
    fn a_pixel_is_tested_against_its_moby_as_the_ps2_does() {
        use Moby::*;
        let mz = 20710u32;
        for (z, zte, ztst, want) in [
            (21050u32, true, 2u32, Over),
            (21050, true, 3, Over),
            (21050, false, 0, Over),
            (mz, true, 2, Over),
            (mz, true, 3, Rejected),
            (mz, true, 1, Over),
            (mz, false, 3, Over),
            (18080, true, 2, Rejected),
            (18080, true, 3, Rejected),
            (18080, true, 1, Behind),
            (18080, false, 2, Behind),
            (0, true, 2, Rejected),
            (super::super::ovl_vote::SPACE, true, 2, Over),
        ] {
            assert_eq!(against(z, mz, zte, ztst), want, "z {z} zte {zte} ztst {ztst}");
        }
        for (z, ztst) in [(0u32, 3u32), (0, 2), (18080, 3), (u32::MAX, 2)] {
            assert_eq!(against(z, 0, true, ztst), Behind, "no moby: z {z} ztst {ztst}");
        }
    }

    /// [b15 D3] A world-layer pixel over a moby votes with a GS Z that the window tests at least `FRONT_M` + `FRONT_SHARE` in front of
    /// the moby (as the front layer's pixels), never behind the moby's own Z; none without a moby; the cosmos keeps its depth.
    #[test]
    fn a_layer_pixel_over_a_moby_votes_in_front_of_it() {
        use super::super::layer_tris::depth_with;
        for c in [480.0f32, 142.76, 96.0] {
            for mz in [300u32, 5000, 18000, 20710, 26923, 200_000] {
                let f = in_front_z_with(mz, c);
                let want = in_front_m(depth_with(mz, c));
                assert!(f >= mz, "c {c} mz {mz}: {f}");
                assert!(depth_with(f, c) <= want * (1.0 + 1e-5) + 1e-4, "c {c} mz {mz}: {} vs {want}", depth_with(f, c));
                // The smallest such Z: one less lies behind the margin (unless the moby's own Z already is in front of it).
                if f > mz {
                    assert!(depth_with(f - 1, c) > want * (1.0 - 1e-5) - 1e-4, "c {c} mz {mz}: {f} not the smallest");
                }
            }
            assert_eq!(in_front_z_with(0, c), 0);
        }
        // The Veldin case: the green layer sprite at Z 21050 over the robot at 20710 votes at least FRONT_M in front of it.
        let (c, mz) = (480.0f32, 20710u32);
        let vote = 21050u32.max(in_front_z_with(mz, c));
        assert!(depth_with(vote, c) / LEAD.0 - LEAD.1 <= depth_with(mz, c) - FRONT_M + 1e-4);
        // The cosmos (voted far by its own rule) and a pixel already far in front keep their Z.
        let space = super::super::ovl_vote::SPACE;
        assert_eq!(space.max(in_front_z_with(mz, c)), space);
        assert_eq!((mz * 4).max(in_front_z_with(mz, c)), mz * 4);
    }

    /// [b16 D4, review 15 A m2] A layer pixel over a moby keeps its own Z in the overlay's vote; the floor in front of the moby is
    /// applied when the depth is read (`front_depth` in `Gs::overlay_depth`). A moby drawn later between that Z and the floor still
    /// sinks it (the PS2 painted that moby over it), and the read then keeps it behind the native moby; without the later moby the read
    /// puts it in front as before.
    #[test]
    fn a_layer_pixel_over_a_moby_still_sinks_under_a_nearer_moby_drawn_later() {
        use super::super::layer_tris::{depth_with, z_offset};
        let c = z_offset();
        let depth = |z: u32| depth_with(z, c);
        let (mz1, zl) = (20710u32, 20750u32);
        let floor = in_front_z_with(mz1, c);
        let mz2 = (zl + floor) / 2;
        assert!(zl < mz2 && mz2 < floor, "the case: the second moby lies between the pixel and the floor ({zl} {mz2} {floor})");
        // Read without a later moby: in front of the first one, as the old stored floor.
        assert!(front_depth(zl, mz1, &depth) <= depth(floor) * (1.0 + 1e-5) + 1e-4);
        // The stored floor could not sink (the old way) ...
        let mut old = zl.max(floor);
        unsafe { sink(&mut old, mz2) };
        assert_eq!(old, zl.max(floor));
        // ... the pixel's own Z does, and the read keeps it behind the second moby.
        let mut own = zl;
        unsafe { sink(&mut own, mz2) };
        assert!(own < mz2);
        assert!(front_depth(own, mz2, &depth) > depth(mz2));
    }

    /// [b14 F] A front-layer pixel over a moby is tested by the window at least `FRONT_M` + `FRONT_SHARE` in front of that moby, on
    /// every level's Z offset and at any distance; one already nearer keeps its depth, and the window depth never falls under
    /// `FRONT_KEEP` of the moby's (the near plane) nor under 0 (= none).
    #[test]
    fn a_front_pixel_over_a_moby_is_tested_in_front_of_it() {
        use super::super::layer_tris::depth_with;
        for c in [480.0f32, 142.76, 96.0] {
            let depth = |z: u32| depth_with(z, c);
            for mz in [300u32, 5000, 18000, 26923, 200_000, 4_000_000] {
                let moby = depth(mz);
                // The Veldin case: the flash just in front of the robot (z a little above mz).
                for zv in [mz, mz + mz / 200 + 1] {
                    let d = front_depth(zv, mz, &depth);
                    let tested = d / LEAD.0 - LEAD.1;
                    // Within ~0.2 m of the camera the head start alone already lands nearer: the pixel keeps its own depth there.
                    let want = (moby * (1.0 - FRONT_SHARE) - FRONT_M).max(moby * FRONT_KEEP).min(depth(zv) / LEAD.0 - LEAD.1);
                    assert!(d > 0.0 && d <= depth(zv), "c {c} mz {mz} zv {zv}: {d}");
                    assert!((tested - want).abs() <= want.abs() * 1e-5 + 1e-5, "c {c} mz {mz}: tested {tested} want {want}");
                    assert!(tested <= moby - 0.4f32.min(moby * 0.5) + 1e-4, "c {c} mz {mz}: tested {tested} vs moby {moby}");
                }
                // A pixel already far in front keeps its own depth.
                let near = mz.saturating_mul(4);
                assert_eq!(front_depth(near, mz, &depth), depth(near));
            }
        }
        // A flash 1.5 cm in front of the robot at GS Z 18500 (27.62 m, level C 480): the head start alone tested it 0.49 m in front,
        // now 1.05 m.
        let depth = |z: u32| depth_with(z, 480.0);
        assert!(depth(18500) - depth(18510) < 0.05);
        assert!(front_depth(18510, 18500, &depth) / LEAD.0 - LEAD.1 < depth(18500) - 1.0);
    }

    /// [b14 F] No moby there, a pixel behind the field's moby depth (a moby drawn after it covered it), the cosmos: own depth.
    #[test]
    fn a_front_pixel_without_a_moby_in_front_keeps_its_depth() {
        let depth = |z: u32| super::super::layer_tris::depth_with(z, 480.0);
        assert_eq!(front_depth(20000, 0, &depth), depth(20000));
        assert_eq!(front_depth(20000, 20001, &depth), depth(20000));
        let space = super::super::ovl_vote::SPACE;
        assert_eq!(front_depth(space, 20000, &depth), depth(space));
    }

    /// [b14 F] The picture pulls a layer pixel over the moby plane in front of the moby, and leaves the others.
    #[test]
    fn the_picture_draws_a_pixel_over_a_moby_in_front_of_it() {
        let f = Front::new();
        let depth = |z: u32| super::super::layer_tris::depth_with(z, 480.0);
        unsafe {
            let z = f.p.lay[2] as *mut u32;
            (*z.add(0), *z.add(1), *z.add(2)) = (18510, 18510, 18000);
            (*f.p.mz.add(0), *f.p.mz.add(2)) = (18500, 18500);
            f.mark(0, 0); // [b159 G1-4] as the raster does before it writes: `picture` reads marked rows only
            let pic = f.picture(0, 8, 4, 1, depth);
            assert_eq!(pic.depth[0], in_front_m(depth(18500)), "over the moby");
            assert_eq!(pic.depth[1], depth(18510), "no moby");
            assert_eq!(pic.depth[2], depth(18000), "behind the moby");
        }
    }

    /// A moby drawn after an effect pixel sinks only a pixel behind it: one in front, the cosmos, the HUD and an empty pixel stay
    /// [b18 R1, review 17 A M3: also one in front that wrote no z; the GS z buffer of an overlay field holds no world].
    #[test]
    fn a_later_moby_sinks_only_what_is_behind_it() {
        let mz = 26923u32;
        for (before, want) in [(26333u32, true), (300, false), (27000, false), (0, false), (super::super::ovl_vote::SPACE, false), (u32::MAX, false)] {
            let mut z = before;
            unsafe { sink(&mut z, mz) };
            assert_eq!(z != before, want, "{before} -> {z}");
            assert!(z <= before && (!want || z == before.min(behind(mz))));
        }
    }

    /// [R3] An effect pixel moved in from the overlay: whole into an empty layer pixel (with its depth), dimmed by the share of
    /// what the layer already holds there (whose depth stays).
    #[test]
    fn the_layer_takes_an_effect_pixel_under_its_own() {
        let f = Front::new();
        let l = luts();
        let (pos, a) = (2 * 1024 + 3, super::super::gs_mem::a32(l, 0, 8, 3, 2));
        let word = || unsafe { (f.p.col.add(a) as *const u32).read_unaligned() };
        let lay = |i: usize| unsafe { *(f.p.lay[i] as *const u8).add(pos) };
        let fz = |o: usize| unsafe { *(f.p.lay[2] as *const u32).add(pos + o) };
        unsafe { f.take(a, pos, 0x7700_4020, 200, (5000, 9)) };
        assert_eq!((word(), lay(0), lay(1), fz(0), fz(PLANE)), (0x0000_4020, 200, 0, 5000, 9));
        assert!(f.used.load(Relaxed));
        unsafe { f.take(a, pos, 0x7700_00ff, 128, (300, 2)) };
        assert_eq!((word(), lay(0), fz(0), fz(PLANE)), (0x0000_40e8, (128 * 200 / 255) as u8, 5000, 9), "0xff x 200 / 255 = 200 added: 0x20 + 200 = 0xe8");
    }

    #[test]
    fn a_new_layer_is_empty_and_clears_back() {
        let f = Front::new();
        let pic = unsafe { f.picture(0, 8, 4, 2, |z| z as f32) };
        assert!(pic.rgba.chunks_exact(4).all(|p| p == [0, 0, 0, 0]), "black and see-through");
        assert!(pic.depth.iter().all(|&d| d == 0.0) && pic.boost.is_empty());
        unsafe {
            *f.p.mz.add(5) = 7;
            *(f.p.lay[0] as *mut u8).add(1) = 55;
            *(f.p.lay[1] as *mut u8).add(1) = 9;
            *(f.p.lay[2] as *mut u32).add(1) = 1234;
            f.mark(0, 0);
            f.used.store(true, Relaxed);
            let pic = f.picture(0, 8, 4, 2, |z| z as f32);
            assert_eq!((pic.rgba[7], pic.depth[1], pic.boost[1]), (200, 1234.0, 9));
            f.clear_mz();
            f.clear_layer();
            assert_eq!(*f.p.mz.add(5), 0);
            assert!(!f.used.load(Relaxed));
            let pic = f.picture(0, 8, 4, 2, |z| z as f32);
            assert!(pic.rgba.chunks_exact(4).all(|p| p == [0, 0, 0, 0]) && pic.boost.is_empty());
        }
    }

    /// [b17 D] The Shock Blaster line (R&C3 Veldin, item 16 of build 17), the probe's numbers (run d17_pix1, RAC_FRONTPIX, GS pixel
    /// 304,158 of the field shown in shot 237): the flash wins the vote at Z 19690, the PS2's robot does not cover the pixel (mz 0) but
    /// the one to its right (m 20799). Read with its own depth the pixel lay behind the native robot (the dark line); beside the PS2's
    /// moby it is now tested in front of it. A pixel far behind the moby, with no moby around, inside the moby's footprint or the
    /// cosmos keeps the old read.
    #[test]
    fn a_pixel_beside_the_ps2_moby_is_tested_in_front_of_it() {
        use super::super::layer_tris::depth_with;
        let (zv, m) = (19690u32, 20799u32);
        for c in [480.0f32, 142.76, 96.0] {
            let depth = |z: u32| depth_with(z, c);
            assert!(front_depth(zv, 0, &depth) > depth(m), "c {c}: the old read, behind the robot (the line)");
            let d = read_depth(zv, 0, m, &depth);
            assert!(d <= in_front_m(depth(m)) + 1e-4, "c {c}: in front of the robot as the front layer's pixels: {d}");
            // Already in front of the moby: the margin, never farther than its own depth.
            assert!(read_depth(21050, 0, m, &depth) <= depth(21050).min(in_front_m(depth(m))) + 1e-4);
            // No moby around: its own depth.
            assert_eq!(read_depth(zv, 0, 0, &depth), depth(zv));
            // Far behind the moby (a sky glow beside a near moby): its own depth.
            let far = (1..u32::MAX / 2).map(|k| m / (k + 1)).find(|&z| depth(z) > depth(m) * (1.0 + LIFT_SHARE) + LIFT_M).unwrap();
            assert_eq!(read_depth(far, 0, m, &depth), depth(far), "c {c}: {far}");
            // Inside the PS2 moby's footprint: D4's read, whatever is around.
            assert_eq!(read_depth(zv, 20710, m, &depth), front_depth(zv, 20710, &depth));
            assert_eq!(read_depth(21000, 20710, 0, &depth), front_depth(21000, 20710, &depth));
            // The cosmos keeps its marker depth.
            let space = super::super::ovl_vote::SPACE;
            assert_eq!(read_depth(space, 0, m, &depth), front_depth(space, 0, &depth));
        }
    }

    /// [b17 D2] The grey residue of run d17_fix1: the PS2 robot from GS column 305, the native robot's edge ~1.2 px further left, the
    /// Shock Blaster flash voted behind it everywhere. Every window pixel the native edge reaches (GS x >= 303.8) blends texels 303 /
    /// 304 or 304 / 305 (`ov_depth.rs fx_depth`: 1/z bilinear, the texel centres at +0.5): all of them must read in front of the robot.
    /// Column 302 (three pixels away) keeps its own depth.
    #[test]
    fn every_window_pixel_on_the_native_edge_reads_the_flash_in_front_of_the_robot() {
        use super::super::layer_tris::depth_with;
        let (zv, m) = (19690u32, 20799u32);
        let f = Front::new();
        unsafe {
            for y in 140..170 {
                for x in 305..330 {
                    *f.p.mz.add(y * 1024 + x) = m;
                }
            }
        }
        for c in [480.0f32, 142.76, 96.0] {
            let depth = |z: u32| depth_with(z, c);
            let at = |x: usize, y: usize| unsafe {
                let mzp = *f.p.mz.add(y * 1024 + x);
                read_depth(zv, mzp, if mzp == 0 { moby_around(f.p.mz, x, y) } else { 0 }, &depth)
            };
            for y in [140usize, 155, 169] {
                for k in 0..=20 {
                    let gx = 303.8 + k as f32 * 0.05; // 303.8 .. 304.8 GS pixels
                    let p = gx - 0.5;
                    let (t, fx) = (p.floor() as usize, p - p.floor());
                    // Inside the PS2 robot's footprint the flash was rejected by the z test (`against`): no effect texel there.
                    let fx_at = |x: usize| unsafe { (*f.p.mz.add(y * 1024 + x) == 0).then(|| at(x, y)) };
                    let d = match (fx_at(t), fx_at(t + 1)) {
                        (Some(a), Some(b)) => 1.0 / ((1.0 - fx) / a + fx / b),
                        (Some(a), None) => a,
                        (None, Some(b)) => b,
                        (None, None) => unreachable!(),
                    };
                    assert!(d < depth(m), "c {c}: window x {gx} row {y}: {d} m behind the robot at {} m", depth(m));
                }
            }
            assert_eq!(at(302, 155), depth(zv), "c {c}: three pixels away keeps its depth");
            // Two rows above / below the moby's footprint the pixel is still beside it.
            assert!(at(306, 138) < depth(m) && at(306, 137) == depth(zv), "c {c}");
        }
    }

    /// [b17 D2] The two-pass search over a picture gives `moby_around`'s answer at every pixel (borders, gaps, several mobies).
    #[test]
    fn the_split_search_matches_the_square_search() {
        let f = Front::new();
        let mut s = 12345u32;
        unsafe {
            for _ in 0..4000 {
                s = s.wrapping_mul(1664525).wrapping_add(1013904223);
                let (x, y) = ((s >> 8) as usize % 1024, (s >> 18) as usize % 1024);
                *f.p.mz.add(y * 1024 + x) = 1 + (s & 0xffff);
            }
            *f.p.mz.add(0) = 3;
            *f.p.mz.add(1023 * 1024 + 1023) = 4;
            // [b18 R1, review 17 A n1] Also R&C3's 512 x 448 picture: mobies just right of / below it (alone on their rows) count.
            for k in 0..AROUND {
                *f.p.mz.add((100 + 7 * k) * 1024 + 512 + k) = 50 + k as u32;
                *f.p.mz.add((448 + k) * 1024 + 30 + 9 * k) = 60 + k as u32;
            }
            for (w, h) in [(1024usize, 1024usize), (512, 448)] {
                // Built as `Gs::overlay_depth` builds it.
                let (mut rows, mut rm) = (Vec::new(), Vec::new());
                moby_rows(f.p.mz, w, h, &mut rows);
                let hh = reach(h);
                row_max_into(f.p.mz, w, hh, |y| rows[y], &mut rm);
                for y in 0..h {
                    for x in 0..w {
                        assert_eq!(around_from(&rm, w, hh, x, y), moby_around(f.p.mz, x, y), "{w}x{h}: {x},{y}");
                    }
                }
            }
        }
    }

    /// [b16 D5] The moby search stays inside the plane at its borders.
    #[test]
    fn the_moby_search_stays_inside_the_plane() {
        let f = Front::new();
        unsafe {
            *f.p.mz.add(1) = 7;
            *f.p.mz.add(1023 * 1024 + 1022) = 9;
            assert_eq!(moby_around(f.p.mz, 0, 0), 7);
            assert_eq!(moby_around(f.p.mz, 1023, 1023), 9);
            assert_eq!(moby_around(f.p.mz, 5, 5), 0);
        }
    }
}
