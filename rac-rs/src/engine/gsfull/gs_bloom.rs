//! [b14 S3] R&C3's retail bloom chain is not rasterized in an overlay field while the native picture draws its own glow
//! (`viewer\retail_glow.rs`). The chain [C: `RAC_GS_PRIMLOG`, our notes "GLOW"; `RAC_GSTIME` level 19, soak k13s]: sprites shrink
//! the draw buffer (FBP 0x1e00, 512 wide) into 256 / 128 / 64 wide side buffers (0x37a0, 0x3ba0, ...; ALPHA 0x88 with an alpha test,
//! an untextured ALPHA 0x64 pass, ALPHA 0x68 blur sprites), then add the last one back over the draw buffer (TEX0 0x6200137a0,
//! ALPHA 0x68 = Cs FIX + Cd, TEST 0x31001). On level 19 that was ~0.6 M pixels a field of the overlay's CPU raster, and the add-back
//! put the PS2 bloom of the overlay's own pixels over a native picture that already glows.
//!
//! Rule (draws of an overlay field; `Gs::overlay_draw`), by the chain's exact signature [b15 B m1]: a SPRITE into a buffer narrower
//! than the shown picture is the shrink (ALPHA low byte 0x88, textured from a buffer at least as wide as the picture), a blur (0x88 /
//! 0x68 / 0xa8, textured from a chain buffer) or the untextured pass (0x64, into a chain buffer): it marks its buffer as a chain buffer.
//! [b18 R1] ABE is not part of the signature: the shrink and most blurs draw with ABE 0 (only the four-tap passes and the add-back
//! blend) [C: rac3 our notes "The retail glow (bloom) chain" steps 2..11, runs gl40pa..pd]; b15 required ABE, so the shrink never
//! marked 0x37a0 and nothing was ever skipped [C: b18 R1 runs r1_gst17 / r1_gst18, RAC_GSTIME level 22: the shrink, the blurs and the
//! add-back rasterized every field, RAC_BLOOMLOG silent]. With ABE on, only those ALPHA low bytes count. A
//! textured additive sprite (0x68, A = Cs, B = 0, D = Cd) sampling a chain buffer is the add-back. Any other draw into a chain buffer
//! takes it off the list (a comm monitor's moby run, a 16-bit draw); an untextured sprite into a known chain buffer IS the chain (the
//! chain clears its own buffers, also after the shrink: our notes step 7) [b19 B, review 18 A m1 / n1].
//! [b19 B, review 18 A m1] The shrink is named by its alpha test alone when it does not blend (ABE 0: ALPHA is stale), by ALPHA 0x88
//! when it blends, and only into a PSMCT32 buffer (all chain buffers are; the Nitro Launcher copies the scene with the shrink's TEX0
//! into the PSMCT16 side buffer 0x3260). A draw that is not of the chain and samples a chain buffer (also a world
//! layer: `Bloom::read`) would read what was not drawn: that buffer is never skipped again (`deny`, until the next level; one stderr line).
//! A chain draw is skipped only from the field AFTER its buffer was first seen
//! and only in a field whose native glow is really drawn [b15 B M1]: `publish_glow` (the viewer, each frame) -> `Bloom::begin_field`
//! (the GS thread, once per overlay field: the decision is fixed for the whole field, no race). Without a fresh `true` the PS2 add-back
//! runs as in build 13 (the lists are still kept up to date).
//!
//! [b17 G, RV15 A m1] A field whose draw buffer holds a pixel with frame alpha above 0x80 when the chain starts draws its chain
//! (`Bloom::skip_with`: one look at the buffer at the shrink, after the queue is rasterized): those pixels are the overlay's own
//! effects (Shock Blaster flash core, explosions), which the native glow never sees; the overlay clears its draw buffer to 0x80
//! (gs_overlay.rs `overlay_clear`), so a field without such an effect still skips.
//! [b18 R1, review 17 A M1 / M2] Each field the chain starts with the untextured 0x64 clear of 0x37a0 and THEN the shrink [C: run
//! gl40pa, PRIMLOG level 22; rac3 our notes "The retail glow chain" steps 1-2]: the clear is drawn (cheap) and decides nothing, the
//! look is taken at the shrink. Only the area the overlay cleared this field is read (`hot_area`, `GsOvl::clip`: 512 x 448, not the
//! 512-line shown size whose last 64 rows hold CLUTs). `RAC_BLOOMLOG=1`: one stderr line per field with chain draws (find-out).
//!
//! [b19 B] Only pixels outside the tiles a world layer drew into count (`Bloom::layer_box`): Clank's antenna lamp and eye are world
//! layers with alpha above 0x80 in every Veldin field, so no field was ever calm and the skip never ran. `RAC_BLOOMHOT=all` = the old
//! rule.
//!
//! Only with the pack's switch (`set_on`, R&C3), the native glow allowed (`RAC_GLOW` not 0) and `RAC_BLOOMSKIP` not 0.
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

static ON: AtomicBool = AtomicBool::new(false);
/// [b15 B M1] The viewer's last frame drew the native glow (`publish_glow`), and when (ms since the first call).
static GLOW: AtomicBool = AtomicBool::new(false);
static GLOW_AT: AtomicU32 = AtomicU32::new(0);
/// [b15 B m2] Counts level changes (`level_reset`); a `Bloom` that saw another number forgets its lists.
static EPOCH: AtomicU32 = AtomicU32::new(0);
/// How long a published `true` stays good without a new frame (a minimised window, a movie): the PS2 chain runs again after it.
const GLOW_FRESH_MS: u32 = 400;

fn now_ms() -> u32 {
    static T0: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    T0.get_or_init(std::time::Instant::now).elapsed().as_millis() as u32
}

/// A pack whose native picture draws its own glow switches the skip on (R&C3).
pub fn set_on(on: bool) {
    ON.store(on, Relaxed);
}

/// [b15 B M1] The viewer says, once per frame, whether it draws the native glow this frame (fed glow runs, no warp, a world frame, no
/// post chain: `viewer/gpu/draw/passes.rs`). Not published = the retail chain is rasterized.
pub fn publish_glow(drawn: bool) {
    GLOW.store(drawn, Relaxed);
    GLOW_AT.store(now_ms(), Relaxed);
}

fn glow_drawn() -> bool {
    GLOW.load(Relaxed) && now_ms().wrapping_sub(GLOW_AT.load(Relaxed)) < GLOW_FRESH_MS
}

/// [b15 B m2] A new level: the chain buffers and the denials of the last one are forgotten (`texreq::level_reset`).
pub fn level_reset() {
    EPOCH.fetch_add(1, Relaxed);
}

pub(super) fn on() -> bool {
    static ENV: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let off = |k: &str| std::env::var(k).is_ok_and(|v| v.trim() == "0");
    ON.load(Relaxed) && *ENV.get_or_init(|| !off("RAC_BLOOMSKIP") && !off("RAC_GLOW"))
}

/// [b75 GL] The overlay's own glow sources go to the native glow (pack switch, R&C3; `RAC_OVLGLOW=0` = off: b17 G's rule, the PS2
/// chain drawn in a hot field). Why [C: L19 q0225 field 60, runs b75GL_o19_p1 / b75GL_d19_p1, RAC_GSPIX 128,175]: the cockpit call's
/// static is an ADDITIVE layer (ALPHA 0x48, vertex alpha 0xb3) over the world: on the PS2 the pixel is world (82, 47, 14) + static 132
/// with frame alpha 0xb3, so the chain's source is the warm sum (add-back texel 144, 114, 88); the overlay holds the static over black,
/// so its chain blurred grey 73 (no warm halo round the static). At the shrink each overlay pixel whose frame alpha passes 0x80 is
/// handed over with its colour and see-through share (`glow_sources`): the native glow marks it in its scene copy with the colour the
/// window shows there (native picture x see-through + overlay colour) and the field's PS2 chain is skipped (no glow twice).
static OVL_GLOW: AtomicBool = AtomicBool::new(false);

pub fn set_ovl_glow(on: bool) {
    OVL_GLOW.store(on, Relaxed);
}

pub(super) fn ovl_glow() -> bool {
    static ENV: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    OVL_GLOW.load(Relaxed) && *ENV.get_or_init(|| std::env::var("RAC_OVLGLOW").map_or(true, |v| v.trim() != "0"))
}

/// [b75 GL] One field's overlay glow sources (`glow_sources`): the host's field number, w, h, RGBA8.
type GlowPic = (u64, u32, u32, Vec<u8>);
/// [b75 GL] The last few handed-over pictures (the host takes the newest frame; a few fields may pass between).
static GLOW_RING: std::sync::Mutex<Vec<GlowPic>> = std::sync::Mutex::new(Vec::new());

/// [b75 GL] The GS thread hands this present's glow sources over under the host's field number (ovl_pipe.rs).
pub fn hand_glow(field: u64, w: u32, h: u32, px: Vec<u8>) {
    let mut r = GLOW_RING.lock().unwrap_or_else(|e| e.into_inner());
    if r.len() >= 4 {
        r.remove(0);
    }
    r.push((field, w, h, px));
}

/// [b75 GL] The glow sources of the host's field `field` (None: none that field). Older pictures are dropped.
pub fn take_glow(field: u64) -> Option<(u32, u32, Vec<u8>)> {
    let mut r = GLOW_RING.lock().unwrap_or_else(|e| e.into_inner());
    let i = r.iter().position(|p| p.0 == field)?;
    let (_, w, h, px) = r.swap_remove(i);
    r.retain(|p| p.0 > field);
    Some((w, h, px))
}

/// [b75 GL] The glow sources of the top-left `w` x `h` of the PSMCT32 overlay buffer at block `tbp` (`tbw` pages wide), read at the
/// shrink: RGBA8 per pixel, alpha 0 = no source, else 1 + see-through share x 254 / 255 (`t` = the overlay's 1024-wide see-through
/// plane, 255 = all native picture) with the overlay's own (premultiplied) colour. Empty when no pixel passes 0x80 (the usual field).
pub fn glow_sources(vram: &[u8], (tbp, tbw): (u32, u32), (w, h): (u32, u32), t: &[u8]) -> Vec<u8> {
    let (w, h) = (w.min(tbw * 64).min(1024), h.min(1024));
    if hot_count(vram, (tbp, tbw, 0), (w, h), &[], 1).is_none_or(|n| n == 0) {
        return Vec::new();
    }
    let l = super::gs_mem::luts();
    let mut out = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let a = super::gs_mem::a32(l, tbp, tbw, x, y);
            if vram[a + 3] <= 0x80 {
                continue;
            }
            let tr = t.get((y * 1024 + x) as usize).copied().unwrap_or(255) as u32;
            let o = ((y * w + x) * 4) as usize;
            out[o..o + 3].copy_from_slice(&vram[a..a + 3]);
            out[o + 3] = (1 + tr * 254 / 255) as u8;
        }
    }
    out
}

/// The registers of one draw that the rule reads.
#[derive(Clone, Copy)]
pub(super) struct Draw {
    /// PRIM / PRMODE attributes (`Gs::attrs`): type in bits 0..2, TME 0x10, ABE 0x40.
    pub at: u64,
    pub frame: u64,
    pub tex0: u64,
    pub alpha: u64,
    /// [b18 R1] TEST: the shrink's alpha test (ATE, GREATER, AREF 0x40 = low 12 bits 0x40d) names it when ABE 0 leaves ALPHA stale.
    pub test: u64,
}

/// The chain buffers seen so far (FBP in blocks, and the field each was first seen in), kept across fields: the chain starts the same
/// way each field. Cleared at a level change.
#[derive(Default)]
pub(super) struct Bloom {
    bufs: Vec<(u32, u64)>,
    deny: Vec<u32>,
    field: u64,
    epoch: u32,
    /// The native glow is drawn in this field (decided by `begin_field`).
    active: bool,
    /// [b17 G, RV15 A m1] This field's draw buffer holds a pixel with frame alpha above 0x80 when the chain starts (an effect of the
    /// overlay: the native glow does not see it): the chain is drawn this field. None = not looked at yet.
    hot: Option<bool>,
    /// [b20 F2, review 19 A m2] The last looked-at field was hot (`layer_limit`).
    was_hot: bool,
    /// [b18 R1] This field's chain draws skipped / drawn (the `RAC_BLOOMLOG` line).
    n_skip: u32,
    n_drawn: u32,
    /// [b18 R1] This field's draws matched as chain draws (skippable or not).
    n_chain: u32,
    /// [b19 B] This field's tiles a world layer drew into (`layer_box`, `TILE`): their pixels do not make the field hot.
    tiles: Vec<u64>,
    /// [b19 B] This field's world-layer prims marked (the `RAC_BLOOMLOG` line).
    n_layer: u32,
    /// [b19 B] This field's layer prims left unmarked by `RAC_BLOOMLAYERMAX` and the largest layer box area (the log line).
    n_big: u32,
    max_area: i64,
}

/// [b17 G] Whether a PSMCT32 buffer's bytes (`bytes`, whole pages) hold a pixel whose alpha is above 0x80: the pixels the PS2 chain's
/// alpha-tested shrink takes (rac3 our notes "The retail glow (bloom) chain"; the overlay clears its draw buffer to 0x80).
#[cfg(test)]
pub fn hot_alpha(bytes: &[u8]) -> bool {
    bytes.chunks_exact(4).any(|p| p[3] > 0x80)
}

/// [b17 G] The VRAM bytes of the PSMCT32 buffer at block `tbp` (page aligned), `tbw` pages wide and `h` pixel rows high (whole pages:
/// 64 x 32 pixels, 8 KiB each, stored one after the other); None if it is not one plain run inside `vram_len` bytes.
pub fn scene_bytes(tbp: u32, tbw: u32, h: u32, psm: u32, vram_len: usize) -> Option<std::ops::Range<usize>> {
    if psm != 0 || tbp % 32 != 0 || tbw == 0 || h == 0 {
        return None;
    }
    let start = tbp as usize * 256;
    let end = start + tbw as usize * h.div_ceil(32) as usize * 8192;
    (end <= vram_len).then_some(start..end)
}

/// [b18 R1, review 17 A M2] Whether the PSMCT32 buffer at block `tbp` (`tbw` pages wide) holds a pixel with alpha above 0x80 inside
/// its top-left `w` x `h` pixels (the area the overlay cleared this field). None: not PSMCT32, not page aligned or past the end of
/// `vram` (the caller draws the chain then).
pub fn hot_area(vram: &[u8], tbp: u32, tbw: u32, psm: u32, w: u32, h: u32) -> Option<bool> {
    hot_count(vram, (tbp, tbw, psm), (w, h), &[], 1).map(|n| n > 0)
}

/// [b19 B] The 8 x 8 pixel tiles of the overlay picture (64 across 512 pixels, one u64 per tile row) that a world layer drew into
/// this field (`Bloom::layer_box`). Rows past the slice are unmarked.
pub const TILE: u32 = 8;

/// [b19 B] Hot pixels inside world-layer tiles that a field may hold and still skip: Clank's lamp + eye layers wrote 37..81 such
/// pixels in every calm Veldin field (runs b19_who3, b19_flash_all: 245 fields); the Shock Blaster flash over them 99..370.
pub const LAYER_PX: u32 = 90;

/// [b20 F2, review 19 A m2] The hysteresis of `LAYER_PX`: after a hot field the next one stays hot while its layer tiles hold more
/// than this many hot pixels, so a count that wanders round 90 (Clank closer to the camera) does not switch the PS2 halo on and off
/// from field to field. Calm Veldin fields hold 37..81 (one 137) [C: runs b19_who3, b19_flash_all]: they leave a hot run after
/// the flash, which itself holds 99..370.
pub const LAYER_PX_LOW: u32 = 60;

/// [b20 F2, review 19 A m1] A layer prim whose box covers more than this many pixels marks no tiles (its own hot pixels count like
/// an effect's: the build 18 rule): Clank's lamp and eye boxes are tens of pixels; a full-screen layer (a close level-20 monitor,
/// level 22's tie gloss over the floor) would otherwise hide a small flash's halo. `RAC_BLOOMLAYERMAX=N` replaces it, `=off` = no cap.
pub const LAYER_BOX_MAX: i64 = 4096;

fn tile_marked(tiles: &[u64], x: u32, y: u32) -> bool {
    let (tx, ty) = (x / TILE, y / TILE);
    tx < 64 && tiles.get(ty as usize).is_some_and(|r| r >> tx & 1 != 0)
}

/// [b19 B] The pixels with alpha above 0x80 inside the top-left `w` x `h` of the PSMCT32 buffer at block `tbp` (`tbw` pages wide)
/// and outside the marked `tiles` (`TILE`), counted up to `limit` (the scan stops there): a page wholly inside the area with no marked
/// tile is read as one 8 KiB slice, any other pixel by pixel. None as `hot_area`.
pub fn hot_count(vram: &[u8], (tbp, tbw, psm): (u32, u32, u32), (w, h): (u32, u32), tiles: &[u64], limit: u32) -> Option<u32> {
    let w = w.min(tbw * 64);
    scene_bytes(tbp, tbw, h, psm, vram.len())?;
    let l = super::gs_mem::luts();
    let mut n = 0u32;
    for py in 0..h.div_ceil(32) {
        for px in 0..w.div_ceil(64) {
            let (x0, y0) = (px * 64, py * 32);
            let (x1, y1) = ((x0 + 64).min(w), (y0 + 32).min(h));
            let clean = (y0..y1).step_by(TILE as usize).all(|y| (x0..x1).step_by(TILE as usize).all(|x| !tile_marked(tiles, x, y)));
            n += if x1 - x0 == 64 && y1 - y0 == 32 && clean {
                let s = tbp as usize * 256 + (py * tbw + px) as usize * 8192;
                vram[s..s + 8192].chunks_exact(4).filter(|p| p[3] > 0x80).count() as u32
            } else {
                let hot = |x: u32, y: u32| !tile_marked(tiles, x, y) && vram[super::gs_mem::a32(l, tbp, tbw, x, y) + 3] > 0x80;
                (y0..y1).map(|y| (x0..x1).filter(|&x| hot(x, y)).count() as u32).sum::<u32>()
            };
            if n >= limit {
                return Some(n);
            }
        }
    }
    Some(n)
}

fn log_level() -> u8 {
    static L: std::sync::OnceLock<u8> = std::sync::OnceLock::new();
    *L.get_or_init(|| std::env::var("RAC_BLOOMLOG").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(0))
}

/// [b19 B] `RAC_BLOOMHOT=all`: world-layer pixels make a field hot too (the build 18 rule; find-out / fallback).
/// [b19 B; b20 F2] `RAC_BLOOMLAYERMAX=N`: a layer prim whose box covers more than N pixels marks no tiles (default `LAYER_BOX_MAX`,
/// `off` = every one marks).
fn layer_max() -> Option<i64> {
    static M: std::sync::OnceLock<Option<i64>> = std::sync::OnceLock::new();
    *M.get_or_init(|| match std::env::var("RAC_BLOOMLAYERMAX") {
        Ok(v) if v.trim() == "off" => None,
        Ok(v) => Some(v.trim().parse().unwrap_or(LAYER_BOX_MAX)),
        Err(_) => Some(LAYER_BOX_MAX),
    })
}

fn all_hot() -> bool {
    static A: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *A.get_or_init(|| std::env::var("RAC_BLOOMHOT").is_ok_and(|v| v.trim() == "all"))
}

pub(super) fn log_on() -> bool {
    log_level() >= 1
}

/// [b19 B] `RAC_BLOOMLOG=2`: the find-out that names the draw which made the overlay target hot (`Gs::bloom_who`).
pub(super) fn who_on() -> bool {
    on() && log_level() >= 2
}

/// [b19 B] The overlay fields `Gs::bloom_who` looks at: `RAC_BLOOMWHO=a-b` (bloom field numbers, inclusive), else 2..6 and every 50th.
pub(super) fn who_field(f: u64) -> bool {
    static R: std::sync::OnceLock<Option<(u64, u64)>> = std::sync::OnceLock::new();
    let r = R.get_or_init(|| {
        let v = std::env::var("RAC_BLOOMWHO").ok()?;
        let (a, b) = v.trim().split_once('-')?;
        Some((a.parse().ok()?, b.parse().ok()?))
    });
    match r {
        Some((a, b)) => (*a..=*b).contains(&f),
        None => f <= 6 || f % 50 == 0,
    }
}

/// [b19 B] Find-out (`RAC_BLOOMLOG=2`): the pixels with alpha above 0x80 in the top-left `w` x `h` of the PSMCT32 buffer at block
/// `tbp` (`tbw` pages wide): count, box (x0, y0, x1, y1), the highest alpha and the first such pixel's RGBA (as a little-endian word).
pub fn hot_stats(vram: &[u8], tbp: u32, tbw: u32, w: u32, h: u32) -> (u32, (u32, u32, u32, u32), u8, u32) {
    let l = super::gs_mem::luts();
    let (mut n, mut bx, mut amax, mut first) = (0u32, (u32::MAX, u32::MAX, 0, 0), 0u8, 0u32);
    for y in 0..h.min(1024) {
        for x in 0..w.min(tbw * 64) {
            let a = super::gs_mem::a32(l, tbp, tbw, x, y);
            if a + 4 > vram.len() || vram[a + 3] <= 0x80 {
                continue;
            }
            if n == 0 {
                first = u32::from_le_bytes([vram[a], vram[a + 1], vram[a + 2], vram[a + 3]]);
            }
            n += 1;
            amax = amax.max(vram[a + 3]);
            bx = (bx.0.min(x), bx.1.min(y), bx.2.max(x), bx.3.max(y));
        }
    }
    (n, bx, amax, first)
}

const MAX_BUFS: usize = 16;

/// [b19 B, review 18 A m1] The FRAME register's PSM is PSMCT32 (bits 24..29 = 0): the chain's buffers all are.
fn frame_ct32(frame: u64) -> bool {
    (frame >> 24) & 0x3f == 0
}

/// [b19 B, review 18 A m1] The shrink's own signature, the source aside: a textured draw into a PSMCT32 buffer that blends with the
/// chain's ALPHA 0x88 (ABE 1), or that does not blend and has the shrink's alpha test (TEST low 12 bits 0x40d = ATE, GREATER, AREF
/// 0x40). With ABE 0 the ALPHA register is stale and names nothing [b18 R1: a stale 0x88 is no shrink].
fn shrink_sig(d: &Draw) -> bool {
    let abe = d.at & 0x40 != 0;
    d.at & 0x10 != 0 && frame_ct32(d.frame) && if abe { d.alpha & 0xff == 0x88 } else { d.test & 0xfff == 0x40d }
}

impl Bloom {
    /// A new overlay field: fixes whether this field's chain is skipped (the glow is drawn this frame) and forgets the lists of a
    /// previous level.
    pub(super) fn begin_field(&mut self) {
        self.begin(glow_drawn(), EPOCH.load(Relaxed));
    }

    fn begin(&mut self, glow: bool, epoch: u32) {
        if epoch != self.epoch {
            self.epoch = epoch;
            self.bufs.clear();
            self.deny.clear();
        }
        if log_on() && self.n_chain > 0 {
            eprintln!("bloomskip: field {} glow {} bufs {} hot {:?} chain draws {} skipped {} drawn {} layer prims {} tiles {} big {} max area {}", self.field, self.active, self.bufs.len(), self.hot, self.n_chain, self.n_skip, self.n_drawn, self.n_layer, self.tiles.iter().map(|r| r.count_ones()).sum::<u32>(), self.n_big, self.max_area);
        }
        self.field += 1;
        self.active = glow;
        if let Some(h) = self.hot {
            self.was_hot = h; // [b20 F2] a field that never looked keeps the last answer
        }
        self.hot = None;
        (self.n_skip, self.n_drawn, self.n_chain, self.n_layer, self.n_big, self.max_area) = (0, 0, 0, 0, 0, 0);
        self.tiles.iter_mut().for_each(|r| *r = 0);
    }

    /// [b19 B] A world layer's prim drew into the overlay inside the pixel box `(x0, y0, x1, y1)` (inclusive, picture pixels; may lie
    /// partly outside): its tiles are marked, so its own pixels above alpha 0x80 never make the field hot. Why [C: runs b19_who2 /
    /// b19_who3, RAC_BLOOMLOG=2, Veldin state l1_2640_w]: every Veldin field held 45..66 such pixels before the shrink, ALL written
    /// by world layers drawn over Clank (TEST 0x5380b = alpha test GEQUAL 0x80 with an RGB-only fail, ALPHA 0x48): program 11 TEX0
    /// 0x80063f8599307200 (the red antenna lamp, 8..10 px twice) and program 2 TEX0 0x8006478599307240 (the eye, ~45 px), so the skip
    /// never ran. Only marked while the answer can still change (`wants_layers`).
    pub(super) fn layer_box(&mut self, (x0, y0, x1, y1): (i32, i32, i32, i32)) {
        let cl = |v: i32, hi: i32| v.clamp(0, hi);
        if x1 < 0 || y1 < 0 || x0 > 511 || y0 > 1023 || x1 < x0 || y1 < y0 {
            return;
        }
        let area = (x1 - x0 + 1) as i64 * (y1 - y0 + 1) as i64; // [b20 F2, review 19 A n1] the box is inclusive
        self.max_area = self.max_area.max(area);
        if layer_max().is_some_and(|m| area > m) {
            self.n_big += 1;
            return;
        }
        let (tx0, tx1) = (cl(x0, 511) as u32 / TILE, cl(x1, 511) as u32 / TILE);
        let (ty0, ty1) = (cl(y0, 1023) as u32 / TILE, cl(y1, 1023) as u32 / TILE);
        if self.tiles.len() <= ty1 as usize {
            self.tiles.resize(ty1 as usize + 1, 0);
        }
        let row = if tx1 - tx0 == 63 { u64::MAX } else { ((1u64 << (tx1 - tx0 + 1)) - 1) << tx0 };
        self.tiles[ty0 as usize..=ty1 as usize].iter_mut().for_each(|r| *r |= row);
        self.n_layer += 1;
    }

    /// [b19 B] A world layer's box is worth marking: the native glow is drawn this field, the look has not been taken, and the old
    /// rule (`RAC_BLOOMHOT=all`: every pixel counts, build 18) is not chosen.
    pub(super) fn wants_layers(&self) -> bool {
        self.active && self.hot.is_none() && !all_hot()
    }

    /// [b20 F2, review 19 A m2] The hot-pixel count inside the layer tiles above which this field is hot: `LAYER_PX`, or
    /// `LAYER_PX_LOW` right after a hot field.
    pub(super) fn layer_limit(&self) -> u32 {
        if self.was_hot { LAYER_PX_LOW } else { LAYER_PX }
    }

    pub(super) fn take_tiles(&mut self) -> Vec<u64> {
        std::mem::take(&mut self.tiles)
    }
    pub(super) fn put_tiles(&mut self, tiles: Vec<u64>) {
        self.tiles = tiles;
    }

    /// [b19 B] The overlay field number and this field's hot answer (None = not looked at yet): the find-out `Gs::bloom_who`.
    pub(super) fn field(&self) -> u64 {
        self.field
    }
    pub(super) fn hot(&self) -> Option<bool> {
        self.hot
    }

    fn pos(&self, fbp: u32) -> Option<usize> {
        self.bufs.iter().position(|b| b.0 == fbp)
    }

    fn deny_read(&mut self, d: &Draw, tbp: u32) {
        eprintln!("bloomskip: buffer {tbp:#x} is read by a drawn prim (frame {:#x} alpha {:#x} at {:#x}): no longer skipped", d.frame, d.alpha, d.at);
        self.bufs.retain(|b| b.0 != tbp);
        if !self.deny.contains(&tbp) {
            self.deny.push(tbp);
        }
    }

    /// A draw that never reaches `skip` (a world layer) but samples a chain buffer: that buffer is real from now on.
    pub(super) fn read(&mut self, d: Draw) {
        let tbp = (d.tex0 & 0x3fff) as u32;
        if d.at & 0x10 != 0 && self.pos(tbp).is_some() {
            self.deny_read(&d, tbp);
        }
    }

    /// true = the draw is part of the bloom chain and is not rasterized. `shown_w` = the shown picture's width in pixels. Tests only
    /// (a never-hot look); the GS calls `skip_with`.
    #[cfg(test)]
    pub(super) fn skip(&mut self, d: Draw, shown_w: u32) -> bool {
        self.skip_with(d, shown_w, |_, _, _| false)
    }

    /// [b17 G, RV15 A m1] true = the draw is part of the bloom chain and is not rasterized (`shown_w` = the shown picture's width in
    /// pixels). At the field's shrink (`shrink_sig`, from a buffer as wide as the picture) `hot(tbp, tbw, psm)` is asked once whether
    /// that buffer (TEX0 of the shrink: block, width in pages, PSM) holds a pixel with alpha above 0x80 (an overlay effect: Shock
    /// Blaster flash, explosions). Then the rest of this field's chain is drawn, so those pixels keep the PS2 halo; the native glow
    /// has no source of them, so nothing glows twice. The caller must have rasterized everything queued.
    /// [b18 R1, review 17 A M1] A chain draw before the shrink (the 0x64 clear of the shrink's buffer, every field) is drawn and
    /// decides nothing; one after it follows the shrink's answer. A field whose shrink is not skippable never asks: all drawn.
    pub(super) fn skip_with(&mut self, d: Draw, shown_w: u32, hot: impl FnOnce(u32, u32, u32) -> bool) -> bool {
        let chain = self.chain_skip(d, shown_w);
        if !chain {
            return false;
        }
        if self.hot.is_none() {
            let tbw = ((d.tex0 >> 14) & 0x3f) as u32;
            let shrink = shrink_sig(&d) && tbw * 64 >= shown_w;
            if !shrink {
                self.n_drawn += 1;
                return false;
            }
            self.hot = Some(hot((d.tex0 & 0x3fff) as u32, tbw, ((d.tex0 >> 20) & 0x3f) as u32));
        }
        let skip = self.hot == Some(false);
        if skip {
            self.n_skip += 1;
        } else {
            self.n_drawn += 1;
        }
        skip
    }

    fn chain_skip(&mut self, d: Draw, shown_w: u32) -> bool {
        let fbp = (d.frame & 0x1ff) as u32 * 32;
        let fbw = ((d.frame >> 16) & 0x3f) as u32;
        let tbp = (d.tex0 & 0x3fff) as u32;
        let tbw = ((d.tex0 >> 14) & 0x3f) as u32;
        let (sprite, tme, abe) = (d.at & 7 == 6, d.at & 0x10 != 0, d.at & 0x40 != 0);
        let lo = d.alpha & 0xff;
        let src_bloom = tme && self.pos(tbp).is_some();
        // The buffer a chain draw belongs to (the one it writes; for the add-back the one it reads).
        let chain: Option<u32> = if shown_w > 0 && fbw * 64 < shown_w {
            let src_scene = tme && tbw * 64 >= shown_w;
            // [b18 R1] ABE 0 draws (the shrink, the plain blurs, the clears) carry a stale ALPHA [C: run r2_gstv, Veldin: with the ALPHA
            // test the chain was re-learned every field, nothing skippable]: a blur / clear is named by its source / buffer, the shrink
            // by its alpha test; ABE 1 needs the chain's ALPHA.
            // [b19 B, review 18 A m1] Every chain buffer is PSMCT32: a draw into a 16-bit buffer is never the chain (the Nitro Launcher's
            // scene copy into the PSMCT16 side buffer 0x3260 shares the shrink's TEX0 [C: rac3 our notes "SHOCK RIPPLE"]).
            let blend_ok = |want: &[u64]| !abe || want.contains(&lo);
            let c = sprite
                && frame_ct32(d.frame)
                && !self.deny.contains(&fbp)
                && ((src_scene && shrink_sig(&d)) || (src_bloom && blend_ok(&[0x88, 0x68, 0xa8])) || (!tme && blend_ok(&[0x64]) && self.pos(fbp).is_some()));
            if c && self.pos(fbp).is_none() && self.bufs.len() < MAX_BUFS {
                self.bufs.push((fbp, self.field));
            }
            if !c {
                self.bufs.retain(|b| b.0 != fbp);
            }
            c.then_some(fbp)
        } else {
            let (a, b, dd) = (d.alpha & 3, (d.alpha >> 2) & 3, (d.alpha >> 6) & 3);
            (sprite && src_bloom && abe && lo == 0x68 && (a, b, dd) == (0, 2, 1)).then_some(tbp)
        };
        if chain.is_none() && src_bloom && self.pos(tbp).is_some() {
            // Read by a draw that is not of the chain: its content must be real from now on.
            self.deny_read(&d, tbp);
        }
        self.n_chain += chain.is_some() as u32;
        // Skipped only with the native glow drawn this field, and not in the field the buffer was first seen in.
        chain.is_some_and(|k| self.active && self.pos(k).is_some_and(|i| self.bufs[i].1 < self.field))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// FRAME word: FBP in 32-block units, FBW in 64 pixels.
    fn frame(fbp: u32, fbw: u32) -> u64 {
        (fbp / 32) as u64 | (fbw as u64) << 16
    }
    fn tex0(tbp: u32, tbw: u32) -> u64 {
        tbp as u64 | (tbw as u64) << 14 | 0x6_0000_0000 // PSM / size bits: not read
    }
    const SPRITE: u64 = 6;
    const TME: u64 = 0x10;
    const ABE: u64 = 0x40;
    const W: u32 = 512;

    fn d(at: u64, frame: u64, tex0: u64, alpha: u64) -> Draw {
        Draw { at, frame, tex0, alpha, test: 0 }
    }
    /// The field's shrink as the game draws it: 0x1e00 -> 0x37a0, ABE 0, TEST 0x3040d, ALPHA whatever is left (`alpha`).
    fn shrink0(alpha: u64) -> Draw {
        Draw { at: SPRITE | TME, frame: frame(0x37a0, 4), tex0: 0x6_6402_1e00, alpha, test: 0x3040d }
    }

    /// A `Bloom` in its first field with the native glow drawn.
    fn bloom() -> Bloom {
        let mut b = Bloom::default();
        b.begin(true, 0);
        b
    }
    fn next(b: &mut Bloom, glow: bool) {
        let e = b.epoch;
        b.begin(glow, e);
    }

    /// One field of the chain in the game's order [b18 R1, review 17 A m2; C: run gl40pa, `RAC_GS_PRIMLOG` level 22, twice per field;
    /// draws as `RAC_GSTIME` listed them on level 19]: a draw of the draw buffer, the untextured 0x64 clear of 0x37a0, the shrink, the
    /// blurs between 0x37a0 and 0x3ba0 and the add-back; the copy into the shown buffer (ALPHA 0xa8, sampling 0x1e00) is not the chain.
    fn chain_field(b: &mut Bloom) -> Vec<bool> {
        chain_field_with(b, false)
    }
    /// `chain_field` with the shrink's look answering `hot` (asked at most once per field, only at the shrink).
    fn chain_field_with(b: &mut Bloom, hot: bool) -> Vec<bool> {
        let scene = frame(0x1e00, 8);
        let mut asked = 0;
        let mut look = |tbp: u32, tbw: u32, psm: u32| {
            assert_eq!((tbp, tbw, psm), (0x1e00, 8, 0), "the look reads the shrink's source");
            asked += 1;
            hot
        };
        let mut s = |b: &mut Bloom, dr: Draw| b.skip_with(dr, W, &mut look);
        let v = vec![
            // A HUD sprite into the draw buffer: drawn.
            s(b, d(SPRITE | TME | ABE, scene, tex0(0x2400, 4), 0x44)),
            // The untextured clear of 0x37a0 (ALPHA 0x64, TEST 0x3040c, ABE 0): always drawn, decides nothing.
            s(b, d(SPRITE, frame(0x37a0, 4), 0, 0x80_0000_0064)),
            // Shrink 0x1e00 -> 0x37a0 (ALPHA 0x88, TEST 0x3040d, TEX0 0x664021e00, ABE 0).
            s(b, shrink0(0x80_0000_0088)),
            // Blurs 0x37a0 -> 0x3ba0 -> 0x37a0 (ABE 0, a stale ALPHA 0x3200000068).
            s(b, d(SPRITE | TME, frame(0x3ba0, 2), tex0(0x37a0, 4), 0x32_0000_0068)),
            s(b, d(SPRITE | TME, frame(0x37a0, 2), tex0(0x3ba0, 2), 0x32_0000_0068)),
            // The first of the four taps (ABE 1, ALPHA 0x32000000a8: Cs x 50/128).
            s(b, d(SPRITE | TME | ABE, frame(0x37a0, 1), tex0(0x3ba0, 1), 0x32_0000_00a8)),
            // The add-back (TEX0 0x6200137a0, ALPHA 0x8000000068).
            s(b, d(SPRITE | TME | ABE, scene, 0x6_2001_37a0, 0x80_0000_0068)),
            // The copy into the shown buffer samples the draw buffer, not a chain buffer: drawn.
            s(b, d(SPRITE | TME | ABE, frame(0, 8), tex0(0x1e00, 8), 0x80_0000_00a8)),
        ];
        assert!(asked <= 1, "one look per field");
        v
    }

    /// The skipped pattern of a learned field without a hot pixel: the clear drawn, the shrink, blurs and add-back skipped.
    const SKIPPED: [bool; 8] = [false, false, true, true, true, true, true, false];

    /// [b17 G, RV15 A m1; b18 R1, review 17 A M1] In the game's order (clear, then shrink): a calm field skips the chain from the
    /// shrink on (the clear before it is drawn and does not decide); a field whose draw buffer holds an effect pixel above 0x80 draws
    /// the whole chain (the PS2 halo of the effect); the next calm field skips again. The look is taken once, at the shrink.
    #[test]
    fn the_shrink_decides_hot_and_the_clear_before_it_does_not() {
        let mut b = bloom();
        assert_eq!(chain_field_with(&mut b, true), vec![false; 8], "first field: learned, drawn, no look");
        next(&mut b, true);
        assert_eq!(chain_field_with(&mut b, false), SKIPPED.to_vec(), "calm field");
        next(&mut b, true);
        assert_eq!(chain_field_with(&mut b, true), vec![false; 8], "hot field: all drawn");
        next(&mut b, true);
        assert_eq!(chain_field_with(&mut b, false), SKIPPED.to_vec(), "calm again");
    }

    /// A chain draw before the shrink never looks and is drawn; a field whose first skippable chain draw is a blur draws it too.
    #[test]
    fn a_chain_draw_before_the_shrink_is_drawn_without_a_look() {
        let mut b = bloom();
        chain_field(&mut b);
        next(&mut b, true);
        assert!(!b.skip_with(d(SPRITE | ABE, frame(0x37a0, 4), 0, 0x80_0000_0064), W, |_, _, _| unreachable!()));
        assert!(!b.skip_with(d(SPRITE | TME | ABE, frame(0x3ba0, 4), tex0(0x37a0, 4), 0x32_0000_0068), W, |_, _, _| unreachable!()));
        assert_eq!(b.hot, None, "nothing decided before the shrink");
    }

    /// [b18 R1] With ABE 0 the ALPHA register is stale: the clear and the shrink of a field that left another ALPHA (Veldin) are still
    /// the chain (the shrink by its alpha test 0x3040d); the chain is skipped from the second field and the shrink takes the look.
    #[test]
    fn abe_0_chain_draws_with_a_stale_alpha_are_the_chain() {
        let mut b = bloom();
        let stale = 0x32_0000_0068u64;
        let shrink = Draw { at: SPRITE | TME, frame: frame(0x37a0, 4), tex0: 0x6_6402_1e00, alpha: stale, test: 0x3040d };
        let field = |b: &mut Bloom, looked: &mut u32| {
            vec![
                b.skip_with(d(SPRITE, frame(0x37a0, 4), 0, stale), W, |_, _, _| unreachable!()),
                b.skip_with(shrink, W, |_, _, _| {
                    *looked += 1;
                    false
                }),
                b.skip(d(SPRITE | TME, frame(0x3ba0, 2), tex0(0x37a0, 4), stale), W),
                b.skip(d(SPRITE | TME | ABE, frame(0x1e00, 8), 0x6_2001_37a0, 0x80_0000_0068), W),
            ]
        };
        let mut looked = 0;
        assert_eq!(field(&mut b, &mut looked), vec![false; 4]);
        next(&mut b, true);
        assert_eq!(field(&mut b, &mut looked), vec![false, true, true, true]);
        assert_eq!(looked, 1);
        // Without the alpha test (and ALPHA not 0x88) a scene-sampling sprite into a side buffer is not the shrink.
        let mut b = bloom();
        let other = Draw { test: 0x30000, ..shrink };
        assert!(!b.skip(other, W));
        next(&mut b, true);
        assert!(!b.skip(other, W));
    }

    /// [b19 B, review 18 A m1] With ABE 0 a stale ALPHA 0x88 names no shrink (only the alpha test does), and a draw into a 16-bit
    /// buffer is never the chain: the Nitro Launcher's scene copy into the PSMCT16 side buffer 0x3260 (same TEX0 as the shrink, ALPHA
    /// 0x88 / TEST 0x3040d left over) is drawn and asks no look, so the field's real shrink still decides.
    #[test]
    fn a_stale_0x88_or_a_16_bit_scene_copy_is_not_the_shrink() {
        let mut b = bloom();
        chain_field(&mut b);
        next(&mut b, true);
        let stale = Draw { frame: frame(0x3260, 4), test: 0x30000, ..shrink0(0x80_0000_0088) };
        assert!(!b.skip_with(stale, W, |_, _, _| unreachable!()), "ABE 0, ALPHA 0x88, no alpha test: not the shrink");
        let ct16 = frame(0x3260, 4) | 2 << 24;
        let ripple = Draw { frame: ct16, ..shrink0(0x80_0000_0088) };
        assert!(!b.skip_with(ripple, W, |_, _, _| unreachable!()), "PSMCT16 copy: drawn, no look");
        assert!(!b.skip_with(Draw { at: SPRITE | TME | ABE, ..ripple }, W, |_, _, _| unreachable!()), "ABE 1 0x88 into CT16: drawn");
        assert_eq!(b.hot, None, "the ripple copy decided nothing");
        assert!(b.skip_with(shrink0(0x80_0000_0088), W, |_, _, _| false), "the real shrink takes the look: calm, skipped");
        assert!(b.pos(0x3260).is_none(), "the side buffer is never learned");
        // A 16-bit draw into a learned buffer takes it off the list.
        b.skip(Draw { at: SPRITE, frame: frame(0x3ba0, 2) | 2 << 24, tex0: 0, alpha: 0, test: 0 }, W);
        assert!(b.pos(0x3ba0).is_none());
    }

    /// [b19 B, review 18 A m1] Decided and pinned: an untextured ABE-0 sprite into a learned 32-bit buffer is the chain also after the
    /// shrink (the chain clears 0x37a0@64 and 0x3fa0@64 itself at step 7, our notes; its ALPHA is stale, so it cannot be told from
    /// another clear). It follows the field's answer: skipped in a calm field, drawn in a hot one.
    #[test]
    fn an_untextured_clear_of_a_chain_buffer_after_the_shrink_follows_the_answer() {
        let mut b = bloom();
        chain_field(&mut b);
        next(&mut b, true);
        let clear = d(SPRITE, frame(0x37a0, 1), 0, 0x32_0000_0068);
        assert!(b.skip_with(shrink0(0x68), W, |_, _, _| false));
        assert!(b.skip(clear, W), "calm field: skipped with the chain");
        next(&mut b, true);
        assert!(!b.skip_with(shrink0(0x68), W, |_, _, _| true));
        assert!(!b.skip(clear, W), "hot field: drawn");
    }

    /// [b18 R1] A blending sprite (ABE 1) from a chain buffer with an ALPHA the chain never uses is not the chain: drawn, and its
    /// source is denied; the same sprite with ABE 0 (ALPHA ignored by the GS) is a blur.
    #[test]
    fn a_blending_sprite_needs_the_chain_alpha() {
        let mut b = bloom();
        chain_field(&mut b);
        next(&mut b, true);
        assert!(b.skip_with(shrink0(0x88), W, |_, _, _| false), "shrink: calm");
        assert!(b.skip(d(SPRITE | TME, frame(0x3ba0, 2), tex0(0x37a0, 4), 0x44), W), "ABE 0: a blur whatever ALPHA holds");
        assert!(!b.skip(d(SPRITE | TME | ABE, frame(0x3ba0, 2), tex0(0x37a0, 4), 0x44), W), "ABE 1, ALPHA 0x44: drawn");
        next(&mut b, true);
        assert!(!b.skip(shrink0(0x88), W), "0x37a0 was read by a drawn prim: never skipped again");
    }

    /// [b18 R1, review 17 A M2] The look reads only the cleared area: a hot byte below row 448 (the 64 CLUT rows of the 512-line
    /// shown size) or right of the area does not count; one inside does, in a whole page and in a cut page.
    #[test]
    fn the_look_reads_only_the_cleared_area() {
        let l = super::super::gs_mem::luts();
        let at = |x: u32, y: u32| super::super::gs_mem::a32(l, 0x1e00, 8, x, y) + 3;
        let mut vram = vec![0x80u8; 4 << 20];
        assert_eq!(hot_area(&vram, 0x1e00, 8, 0, 512, 448), Some(false));
        vram[at(100, 449)] = 0xff;
        vram[at(511, 511)] = 0xff;
        assert_eq!(hot_area(&vram, 0x1e00, 8, 0, 512, 448), Some(false), "rows 448..511 are not the overlay's");
        assert_eq!(hot_area(&vram, 0x1e00, 8, 0, 512, 512), Some(true), "the whole shown size would see them");
        vram[at(505, 10)] = 0xff;
        assert_eq!(hot_area(&vram, 0x1e00, 8, 0, 500, 448), Some(false), "right of a cut page");
        vram[at(499, 447)] = 0xff;
        assert_eq!(hot_area(&vram, 0x1e00, 8, 0, 500, 448), Some(true), "inside a cut page");
        let mut vram = vec![0x80u8; 4 << 20];
        vram[at(70, 40)] = 0x81;
        assert_eq!(hot_area(&vram, 0x1e00, 8, 0, 512, 448), Some(true), "inside a whole page");
        assert_eq!(hot_area(&vram, 0x1e00, 8, 2, 512, 448), None, "PSMCT16: not read");
        assert_eq!(hot_area(&vram, 0x1e00, 8, 0, 600, 448), Some(true), "the width is capped at the buffer's");
    }

    /// The scan reads exactly the buffer's whole pages and only alpha bytes above 0x80 count.
    #[test]
    fn the_scan_reads_the_buffer_pages() {
        assert_eq!(scene_bytes(0x1e00, 8, 448, 0, 4 << 20), Some(0x1e00 * 256..0x1e00 * 256 + 8 * 14 * 8192));
        assert_eq!(scene_bytes(0x1e00, 8, 450, 0, 4 << 20).map(|r| r.len()), Some(8 * 15 * 8192));
        assert_eq!(scene_bytes(0x1e00, 8, 448, 2, 4 << 20), None, "PSMCT16");
        assert_eq!(scene_bytes(0x1e01, 8, 448, 0, 4 << 20), None, "not page aligned");
        assert_eq!(scene_bytes(0x3fe0, 8, 448, 0, 4 << 20), None, "past the end");
        assert!(!hot_alpha(&[0xff, 0xff, 0xff, 0x80, 0, 0, 0, 0x7f]));
        assert!(hot_alpha(&[0xff, 0xff, 0xff, 0x80, 0, 0, 0, 0x81]));
    }

    /// The first field a buffer is seen in nothing is skipped (a monitor would lose it); from the next field on the chain and nothing else.
    #[test]
    fn the_level_19_chain_is_skipped_from_its_second_field() {
        let mut b = bloom();
        assert_eq!(chain_field(&mut b), vec![false; 8], "first field: learned, drawn");
        next(&mut b, true);
        assert_eq!(chain_field(&mut b), SKIPPED.to_vec());
        next(&mut b, true);
        assert_eq!(chain_field(&mut b), SKIPPED.to_vec());
    }

    /// M1: a field whose native glow is not drawn (no glow runs, warp, no-world, post) rasterizes the whole chain, as in build 13; the
    /// next field with the glow skips again.
    #[test]
    fn a_field_without_the_native_glow_draws_the_chain() {
        let mut b = bloom();
        chain_field(&mut b);
        next(&mut b, false);
        assert_eq!(chain_field(&mut b), vec![false; 8]);
        next(&mut b, true);
        assert_eq!(chain_field(&mut b), SKIPPED.to_vec());
    }

    /// The viewer's flag: published true is fresh, published false is not.
    #[test]
    fn the_published_glow_flag_follows_the_viewer() {
        publish_glow(true);
        assert!(glow_drawn());
        publish_glow(false);
        assert!(!glow_drawn());
    }

    /// m1: a comm monitor's moby run into a side buffer (triangles sampling moby textures) is drawn and takes the buffer off the list;
    /// the buffer's first field is drawn too, its clear (untextured, not the chain's ALPHA 0x64) and a sprite of another look stay drawn.
    #[test]
    fn a_moby_run_into_a_side_buffer_is_drawn() {
        let mut b = bloom();
        assert!(!b.skip(d(SPRITE | TME | ABE, frame(0x37a0, 4), tex0(0x1e00, 8), 0x88), W), "first sight: drawn");
        assert!(!b.skip(d(4 | TME, frame(0x37a0, 4), tex0(0x2a00, 2), 0x44), W));
        next(&mut b, true);
        // No longer a chain buffer: its untextured clear is drawn (also with ABE and another ALPHA).
        assert!(!b.skip(d(SPRITE, frame(0x37a0, 4), 0, 0), W));
        assert!(!b.skip(d(SPRITE | ABE, frame(0x37a0, 4), 0, 0x44), W));
        // A sprite sampling a moby texture into a side buffer is not a chain draw.
        assert!(!b.skip(d(SPRITE | TME | ABE, frame(0x3ba0, 4), tex0(0x2a00, 2), 0x88), W));
        next(&mut b, true);
        assert!(!b.skip(d(SPRITE | TME | ABE, frame(0x3ba0, 4), tex0(0x2a00, 2), 0x88), W));
    }

    /// m1: the chain is matched by its ALPHA: a monitor's sprite into a known buffer with another ALPHA is drawn and takes the buffer
    /// off the list; the same shape additive sprite with another ALPHA is not the add-back.
    #[test]
    fn only_the_chain_alphas_are_the_chain() {
        let mut b = bloom();
        chain_field(&mut b);
        next(&mut b, true);
        let scene = frame(0x1e00, 8);
        // Additive full-width sprite sampling 0x37a0 with ALPHA 0x48 (not 0x68): drawn, and 0x37a0 is read for real from now on.
        assert!(!b.skip(d(SPRITE | TME | ABE, scene, 0x6_2001_37a0, 0x80_0000_0048), W));
        assert!(!b.skip(d(SPRITE | TME | ABE, frame(0x37a0, 4), tex0(0x1e00, 8), 0x80_0000_0088), W));
    }

    /// A drawn prim that samples a chain buffer (not the additive add-back) makes the buffer real for good.
    #[test]
    fn a_chain_buffer_read_by_a_drawn_prim_is_never_skipped_again() {
        let mut b = bloom();
        let scene = frame(0x1e00, 8);
        chain_field(&mut b);
        next(&mut b, true);
        // A blended (not additive) full-width sprite reading 0x37a0, e.g. a menu backdrop: drawn, and 0x37a0 is denied.
        assert!(!b.skip(d(SPRITE | TME | ABE, scene, tex0(0x37a0, 4), 0x44), W));
        assert!(!b.skip(d(SPRITE | TME | ABE, frame(0x37a0, 4), tex0(0x1e00, 8), 0x88), W));
        next(&mut b, true);
        assert!(!b.skip(d(SPRITE | TME | ABE, frame(0x37a0, 4), tex0(0x1e00, 8), 0x88), W));
        assert!(!b.skip(d(SPRITE | TME | ABE, scene, tex0(0x37a0, 4), 0x80_0000_0068), W));
    }

    /// m1: a draw that never reaches `skip` (a world layer) and samples a chain buffer denies it through `read`.
    #[test]
    fn a_world_layer_reading_a_chain_buffer_denies_it() {
        let mut b = bloom();
        chain_field(&mut b);
        next(&mut b, true);
        b.read(d(4 | TME, frame(0x1e00, 8), tex0(0x37a0, 4), 0x44));
        assert!(!b.skip(d(SPRITE | TME | ABE, frame(0x37a0, 4), tex0(0x1e00, 8), 0x88), W));
    }

    /// m2: a new level forgets the buffers and the denials; the denials have no cap.
    #[test]
    fn a_level_change_clears_the_lists_and_denials_have_no_cap() {
        let mut b = bloom();
        for k in 0..40u32 {
            let tbp = 0x2000 + k * 0x40; // TBP0 is 14 bits: 0x2000..0x29c0
            b.bufs.push((tbp, 0));
            b.read(d(4 | TME, frame(0x1e00, 8), tex0(tbp, 4), 0x44));
        }
        assert_eq!(b.deny.len(), 40);
        chain_field(&mut b);
        next(&mut b, true);
        assert!(!b.deny.is_empty());
        b.begin(true, 7);
        assert!(b.deny.is_empty() && b.bufs.is_empty());
        // The chain is learned again on the new level, and 0x37a0 (never denied here) is skipped from its second field.
        assert_eq!(chain_field(&mut b), vec![false; 8]);
        next(&mut b, true);
        assert!(b.skip(d(SPRITE | TME | ABE, frame(0x37a0, 4), tex0(0x1e00, 8), 0x88), W));
    }

    /// Without a known shown width nothing is skipped; an additive full-width sprite of an unknown buffer is drawn.
    #[test]
    fn nothing_is_skipped_without_a_chain() {
        let mut b = bloom();
        assert!(!b.skip(d(SPRITE | TME | ABE, frame(0x37a0, 4), tex0(0x1e00, 8), 0x88), 0));
        next(&mut b, true);
        assert!(!b.skip(d(SPRITE | TME | ABE, frame(0x1e00, 8), tex0(0x37a0, 4), 0x80_0000_0068), W));
    }

    /// [b19 B] A world layer's box marks its 8 x 8 tiles (clipped to the 512-pixel width, partly outside boxes too); a new field
    /// clears them; once the look is taken (or without the native glow) no box is wanted.
    #[test]
    fn layer_boxes_mark_tiles_until_the_look() {
        let mut b = bloom();
        assert!(b.wants_layers());
        b.layer_box((257, 293, 260, 299)); // Clank's lamp
        assert_eq!(b.tiles[36], 1 << 32);
        assert_eq!(b.tiles[37], 1 << 32);
        b.layer_box((-20, -5, 3, 2)); // off the top-left corner
        assert_eq!(b.tiles[0] & 1, 1);
        b.layer_box((500, 10, 900, 10)); // past the right edge: up to tile 63
        assert_eq!(b.tiles[1] >> 62, 0b11);
        b.layer_box((600, 0, 700, 8)); // wholly outside: nothing
        b.layer_box((0, 0, 511, 0)); // the whole width
        assert_eq!(b.tiles[0], u64::MAX);
        assert_eq!(b.n_layer, 4);
        next(&mut b, true);
        assert!(b.tiles.iter().all(|&r| r == 0) && b.n_layer == 0, "a new field: no tiles");
        chain_field(&mut b);
        next(&mut b, true);
        b.skip_with(shrink0(0x88), W, |_, _, _| false);
        assert!(!b.wants_layers(), "the look is taken");
        next(&mut b, false);
        assert!(!b.wants_layers(), "no native glow this field");
    }

    /// [b20 F2, review 19 A m1 / m2] A layer box over `LAYER_BOX_MAX` pixels marks nothing; after a hot field the limit inside the
    /// tiles is `LAYER_PX_LOW` until a calm field; a field that never looks keeps the last answer.
    #[test]
    fn a_big_layer_marks_nothing_and_a_hot_field_holds() {
        let mut b = bloom();
        if layer_max() == Some(LAYER_BOX_MAX) {
            b.layer_box((0, 0, 99, 99)); // 10000 px: a full-screen layer
            assert!(b.tiles.iter().all(|&r| r == 0) && b.n_big == 1);
            b.layer_box((0, 0, 63, 63)); // 4096 px: still marks
            assert_eq!(b.tiles[0], 0xff);
        }
        assert_eq!(b.layer_limit(), LAYER_PX);
        chain_field(&mut b); // the first field only learns the chain and never looks (`the_shrink_decides_hot...`)
        next(&mut b, true);
        chain_field_with(&mut b, true);
        next(&mut b, true);
        assert_eq!(b.layer_limit(), LAYER_PX_LOW, "right after a hot field");
        next(&mut b, true); // a field without a shrink: keeps the answer
        assert_eq!(b.layer_limit(), LAYER_PX_LOW);
        chain_field_with(&mut b, false);
        next(&mut b, true);
        assert_eq!(b.layer_limit(), LAYER_PX, "after a calm field");
        assert!(LAYER_PX_LOW < LAYER_PX);
    }

    /// [b19 B] `hot_count` leaves out the pixels of marked tiles, in a whole page (the slice path) and in a cut page.
    #[test]
    fn the_count_skips_marked_tiles() {
        let mut vram = vec![0u8; 4 << 20];
        let l = super::super::gs_mem::luts();
        let mut put = |x: u32, y: u32| vram[super::super::gs_mem::a32(l, 0x1e00, 8, x, y) + 3] = 0xc0;
        put(10, 10); // whole page (0, 0)
        put(499, 440); // cut page (the clip is 500 wide: x 0..499)
        put(70, 12); // whole page (1, 0)
        let src = (0x1e00, 8, 0);
        assert_eq!(hot_count(&vram, src, (500, 448), &[], 99), Some(3));
        let mut tiles = vec![0u64; 56];
        tiles[1] |= 1 << 1; // tile (1, 1): pixel (10, 10)
        tiles[55] |= 1 << 62; // tile (62, 55): pixel (499, 440)
        assert_eq!(hot_count(&vram, src, (500, 448), &tiles, 99), Some(1));
        assert_eq!(hot_count(&vram, src, (500, 448), &tiles, 1), Some(1), "stops at the limit");
        assert_eq!(hot_count(&vram, (0x1e00, 8, 2), (500, 448), &tiles, 1), None, "PSMCT16");
    }
}
