//! Capture of the world layers for the native draw (`layer_tris.rs`). Child of `gs.rs` (Gs's private fields).
use super::super::fx_native::{self, FxRec, WVert};
use super::super::layer_edges;
use super::super::layer_tris::{self, LayerTri, LayerVert, MAX_TEX, MAX_TRIS};
use super::super::texreq;
use super::{Gs, Vtx};
use crate::level::Texture;
use std::sync::Arc;

/// One texture read for the layers: its TEX0 (without CLD), the VRAM blocks it and its CLUT occupy, the upload counter at the read
/// (any later upload into a span makes the entry stale), and the texels with their hash.
struct Entry {
    key: u64,
    spans: [(u32, u32); 2],
    read_gen: u64,
    /// `up_gen` at the last freshness check (nothing was uploaded since, so the entry is still fresh), and the field it was last used in.
    checked: u64,
    last: u64,
    tex: Arc<Texture>,
    id: u64,
    /// [P84 LAYER-CACHE] Its blocks lie inside a frame buffer: good until a prim is drawn into them (`note_draw`). Before, such a texture was
    /// never kept: every triangle finished the raster, read the texels, made the pack's name and copied the pack's image (the Plasma Coil's 300
    /// lightning triangles: 20 ms a field, the game at 40 of 50 steps).
    target: bool,
    /// The pack's image was still being decoded: good for the field it was read in (`last`), the next one asks again.
    waits: bool,
}

/// A texture asked for by triangles of this field and not read yet (`resolve`): its TEX0, its blocks, the upload counter when it was
/// asked for, and the triangles (indices into `Layers::tris`) waiting for its texels.
struct Pending {
    key: u64,
    /// TEXA / TEXCLUT as they were when the texture was asked for (the pack's name, `layer_repl.rs`).
    texa: u64,
    texclut: u64,
    spans: [(u32, u32); 2],
    req_gen: u64,
    tris: Vec<usize>,
}

/// What the layers hold: this field's triangles and the textures read for them. The texture cache lives across fields: an entry stays
/// valid until something is uploaded into the VRAM blocks of its texture or palette (an animated texture moves its TBP every field).
#[derive(Default)]
pub(in crate::gsfull) struct Layers {
    pub(super) tris: Vec<LayerTri>,
    cache: Vec<Entry>,
    /// Textures whose texels are read at the end of the field (or when something is uploaded over them), when the raster has finished:
    /// the triangles that use them hold a blank texture until then.
    pending: Vec<Pending>,
    blank: Option<Arc<Texture>>,
    /// Per 256-byte VRAM block: the upload counter value of the last upload into it.
    blk_gen: Vec<u64>,
    up_gen: u64,
    pub(super) field_no: u64,
    /// The field is a frozen-screen one (pause / title menu): its prims stay in the overlay.
    frozen: bool,
    stats: Stats,
    /// This field's effect program records (`fx_native.rs`), the search cursor into them, and what became of the program's prims.
    fxw: Vec<FxRec>,
    fx_cur: usize,
    /// Prims each record of `fxw` has yielded (`fx_native::find`).
    fx_used: Vec<u8>,
    fx: FxStats,
    /// `cache` index of a TEX0 key, as last found (checked against the entry before it is trusted: the cache is reordered).
    idx: std::collections::HashMap<u64, usize>,
    /// Entries of `cache` with `target` (0 = `note_draw` has nothing to do).
    targets: usize,
}

/// RAC2_FXLOG=1: the effect program's prims of a field: drawn natively, left in the overlay (no record / no blend we reproduce).
#[derive(Default)]
struct FxStats {
    hit: u32,
    no_rec: u32,
    no_mode: u32,
    /// Prims of a GS type the native draw does not handle (a sprite, a point): they stay in the overlay.
    no_type: u32,
    /// Prims drawn without the depth test (ZTE off or ZTST ALWAYS), with the depth test.
    no_depth: u32,
    tested: u32,
    /// World-layer prims (not effect-program ones) that stayed in the overlay: a blend / cut-out the native draw does not reproduce.
    layer_kept: u32,
}

/// RAC2_LAYERTIME=1: what one field's capture cost.
#[derive(Default)]
struct Stats {
    ns: u64,
    /// The share of `ns` spent in `fx_capture` (record search + capture), and the prims it handled.
    fx_ns: u64,
    reads: u32,
    hits: u32,
    fog_min: u8,
    fog_n: u32,
}

fn env_on(cell: &'static std::sync::OnceLock<bool>, name: &str) -> bool {
    *cell.get_or_init(|| std::env::var_os(name).is_some_and(|v| v != "0"))
}

/// RAC2_LAYERTIME=1 logs the capture's cost per field; RAC2_LAYER_LEGACY=1 reads every texture every field behind a raster sync (the
/// first version), to compare the two. Both read once.
fn timing() -> bool {
    static C: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    env_on(&C, "RAC2_LAYERTIME")
}

pub(super) fn fx_log() -> bool {
    static C: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    env_on(&C, "RAC2_FXLOG")
}

fn legacy() -> bool {
    static C: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    env_on(&C, "RAC2_LAYER_LEGACY")
}

const NBLK: u32 = 16384;

/// Where a layer's texels are: already read, or in `Layers::pending` (index).
enum Src {
    Ready(Arc<Texture>, u64),
    Pending(usize),
}

impl Layers {
    fn note_upload(&mut self, lo: u32, hi: u32) {
        if self.blk_gen.is_empty() {
            self.blk_gen = vec![0; NBLK as usize];
        }
        self.up_gen += 1;
        for b in lo..hi.min(NBLK) {
            self.blk_gen[b as usize] = self.up_gen;
        }
    }

    /// The upload counter of the last upload (or copy) into blocks [lo, hi); 0 when none was counted.
    fn last_upload(&self, lo: u32, hi: u32) -> u64 {
        if self.blk_gen.is_empty() {
            return 0;
        }
        self.blk_gen[lo.min(NBLK) as usize..hi.min(NBLK) as usize].iter().copied().max().unwrap_or(0)
    }

    /// Nothing was uploaded into the texture's or the palette's blocks since the entry was read.
    /// [P84 LAYER-CACHE] A prim was queued that draws into the blocks `fr` (`gs_queue::frame_rows`): textures in there are read again.
    pub(super) fn note_draw(&mut self, fr: (u32, u32)) {
        if self.targets != 0 {
            self.cache.retain(|e| !e.target || !e.spans.iter().any(|s| s.0 < fr.1 && fr.0 < s.1));
            self.recount();
        }
    }

    fn recount(&mut self) {
        self.targets = self.cache.iter().filter(|e| e.target).count();
    }

    fn fresh(&mut self, i: usize) -> bool {
        let e = &self.cache[i];
        if e.checked == self.up_gen || self.blk_gen.is_empty() {
            return true;
        }
        let ok = e.spans.iter().all(|&(lo, hi)| self.blk_gen[lo as usize..hi.min(NBLK) as usize].iter().all(|&g| g <= e.read_gen));
        if ok {
            self.cache[i].checked = self.up_gen;
        }
        ok
    }
}

/// The GS blends the native layer draw reproduces (ALPHA `(A - B) * C >> 7 + D`, C = As): every other one stays in the overlay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Blend {
    /// (Cs, Cd, As, Cd) 0x44: source over.
    Over,
    /// (Cs, 0, As, Cd) 0x48: additive.
    Add,
    /// (Cs, 0, As, 0) 0x88: Cs * As, the destination is not read (the level-14 lava sheet).
    Replace,
}

/// How a prim blends and shades, when the native draw can reproduce it: (blend, decal). None: the overlay keeps drawing it.
fn mode(at: u64, test: u64, alpha: u64, tex0: u64) -> Option<(Blend, bool)> {
    let (ate, atst, afail) = (test & 1 != 0, (test >> 1) & 7, (test >> 12) & 3);
    let (abe, tme) = (at & 0x40 != 0, at & 0x10 != 0);
    if !abe {
        return None;
    }
    // ALPHA (A - B) * C >> 7 + D with C = As: A = Cs; B = Cd (source over, D = Cd) or 0 (additive, D = Cd; replace, D = 0).
    // [b73 P] Over and additive also with C = FIX (0x64 / 0x68): the factor is a constant (`fix_factor`), carried by the vertex colour.
    let (a, b, c, d) = (alpha & 3, (alpha >> 2) & 3, (alpha >> 4) & 3, (alpha >> 6) & 3);
    let blend = match (a, b, c, d) {
        (0, 1, 0 | 2, 1) => Blend::Over,
        (0, 2, 0 | 2, 1) => Blend::Add,
        (0, 2, 0, 2) => Blend::Replace,
        _ => return None,
    };
    // Over / add need no alpha-test cut-out: ATE off, ATST ALWAYS, or AFAIL RGB_ONLY (the glows: the failing pixels still write their
    // colour, and these layers write no depth, so nothing is cut). A replace layer takes any alpha test (`AlphaTest`, its own draws).
    // [b73 Q2] AFAIL FB_ONLY (1) is RGB_ONLY for these draws: the failing pixels write their colour and no depth, and the native over /
    // add draw writes no depth and no frame alpha (R&C3 level 4: ATST NEVER + FB_ONLY 0x513f1, "colour only, never depth").
    if blend != Blend::Replace && ate && atst != 1 && afail != 3 && afail != 1 {
        return None;
    }
    // [b73 Q2] An untextured over / add layer: its colour is the vertex colour (rgb / 255, `projection.rs colour`), its alpha the
    // vertex alpha (128 = 1.0) on the blank texel, as the effect program's untextured prims (`fx_mode`). A replace one stays.
    if !tme {
        return (blend != Blend::Replace).then_some((blend, false));
    }
    let (psm, tfx) = ((tex0 >> 20) & 0x3f, (tex0 >> 35) & 3);
    if !matches!(psm, 0x00 | 0x13 | 0x14 | 0x1b | 0x24 | 0x2c) || tfx > 1 {
        return None;
    }
    // [b73 P] A FIX blend from a direct-colour texture is how a frame / chain buffer is laid back (the glow add-back 0x6200137a0,
    // ALPHA 0x68): left to the overlay. The world-space FIX effects seen use CLUT textures (level 4 arcs: PSMT8) [I].
    if c == 2 && psm == 0x00 {
        return None;
    }
    Some((blend, tfx == 1))
}

/// `mode` for a prim of the effect program: also an untextured one (rain / spark lines), blended. Effect prims are placed by their
/// records and drawn in the particle pass: over or additive only (a replace one stays in the overlay).
fn fx_mode(at: u64, test: u64, alpha: u64, tex0: u64) -> Option<(Blend, bool)> {
    if at & 0x10 != 0 {
        return mode(at, test, alpha, tex0).filter(|m| m.0 != Blend::Replace);
    }
    let (ate, atst, afail) = (test & 1 != 0, (test >> 1) & 7, (test >> 12) & 3);
    if at & 0x40 == 0 || (ate && atst != 1 && afail != 3) {
        return None;
    }
    let (a, b, c, d) = (alpha & 3, (alpha >> 2) & 3, (alpha >> 4) & 3, (alpha >> 6) & 3);
    match (a, b, c, d) {
        (0, 1, 0 | 2, 1) => Some((Blend::Over, false)),
        (0, 2, 0 | 2, 1) => Some((Blend::Add, false)),
        _ => None,
    }
}

/// [b73 P] The constant blend factor of an ALPHA with C = FIX (2): FIX (bits 32..39, 0x80 = 1.0); None when C is As (or Ad). With FIX
/// the GS weighs the source by that constant and never reads As, so the native draw reads the texture without its alpha (TEX0 TCC 0)
/// and the vertex colour carries the factor (`fix_colour`). R&C3's Shock Blaster arcs: world layers with ALPHA 0x<FIX>00000068
/// (FIX 0x80, 0x6f, 0x5b, 0x2a, 0x1e ... per fading segment), TEX0 0x8006822599307415 / 0x8006cf8555307680, TEST 0x53001; `mode`
/// took only C = As, so they stayed in the 512 x 448 overlay and showed as pixel stairs in the window [C: level 4, q294, runs
/// b73P_kind1 (RAC2_OVLKIND) and b73P_pix1 (RAC_GSPIX_COLS 247:150-162)].
fn fix_factor(alpha: u64) -> Option<u8> {
    ((alpha >> 4) & 3 == 2).then_some(((alpha >> 32) & 0xff) as u8)
}

/// [b73 P] The vertex colour that gives the native draw (colour x texel x vertex, the blend factor = the result's alpha; the texel's
/// alpha is 1.0 with TCC 0) the GS's FIX blend: additive Cs x FIX >> 7 + Cd = rgb x FIX / 128 at alpha 1.0; over Cs x FIX + Cd x
/// (1 - FIX) = alpha FIX. A decal (Cs = the texel) becomes a modulate by 128 (Ct x 128 >> 7 = Ct), so the factor can ride the colour.
fn fix_colour(rgba: [u8; 4], fix: u8, decal: bool, additive: bool) -> [u8; 4] {
    let [r, g, b] = if decal { [128; 3] } else { [rgba[0], rgba[1], rgba[2]] };
    if additive {
        let s = |x: u8| ((x as u32 * fix as u32) >> 7).min(255) as u8;
        [s(r), s(g), s(b), 128]
    } else {
        [r, g, b, fix]
    }
}

/// [b73 Q2] A GS line (vertices 0 and 1, positions in 1/16 pixel) as the two triangles of a quad one GS pixel wide: each end moved half
/// a pixel to either side, across the line. The second end (the GS's last vertex: a flat line's colour) is vertex 2 of both triangles.
/// Depth, colour, texture coordinate and fog stay each end's own (the GS interpolates them along the line). None: a zero-length line.
fn line_quad(vs: &[Vtx; 3]) -> Option<[[Vtx; 3]; 2]> {
    let (a, b) = (vs[0], vs[1]);
    let (dx, dy) = (b.x as f32 - a.x as f32, b.y as f32 - a.y as f32);
    let len = (dx * dx + dy * dy).sqrt();
    if len < 1.0 {
        return None;
    }
    // Half a pixel = 8 sixteenths.
    let (nx, ny) = (-dy / len * 8.0, dx / len * 8.0);
    let side = |v: Vtx, s: f32| {
        let mut o = v;
        o.x = (v.x as f32 + nx * s).round().clamp(0.0, 65535.0) as u16;
        o.y = (v.y as f32 + ny * s).round().clamp(0.0, 65535.0) as u16;
        o
    };
    let (a0, a1, b0, b1) = (side(a, 1.0), side(a, -1.0), side(b, 1.0), side(b, -1.0));
    Some([[a0, a1, b0], [a1, b1, b0]])
}

/// Does a prim with this TEST register depth-test? ZTE off or ZTST ALWAYS (1): no. (NEVER draws nothing on the GS; here it is tested.)
fn depth_tested(test: u64) -> bool {
    (test >> 16) & 1 != 0 && (test >> 17) & 3 != 1
}

impl Gs {
    /// The effect program's records of the field about to be fed (`fx_native::capture`, collected by the VIF1 front end).
    pub fn set_fx_world(&mut self, recs: Vec<FxRec>) {
        let l = &mut self.ovl.layers;
        l.fx_used.clear();
        l.fx_used.resize(recs.len(), 0);
        l.fxw = recs;
        l.fx_cur = 0;
    }

    /// A prim of the effect program (overlay field): matched to its record and captured with world corners (true = not drawn here), or
    /// false: the overlay draws it as before.
    pub(super) fn fx_capture(&mut self, ty: u32, vs: &[Vtx; 3], at: u64) -> bool {
        let n = match ty {
            1 | 2 => 2,
            3..=5 => 3,
            _ => {
                self.ovl.layers.fx.no_type += 1;
                return self.retain_draw(ty, "effect-type");
            }
        };
        let l = &self.ovl.layers;
        if l.frozen || !layer_tris::fx_on() {
            return self.retain_draw(ty, "effects-disabled");
        }
        if l.fxw.is_empty() {
            return self.retain_draw(ty, "no-records");
        }
        if l.tris.len() + 2 > MAX_TRIS {
            return self.retain_draw(ty, "triangle-limit");
        }
        let t0 = timing().then(std::time::Instant::now);
        let pts = [[vs[0].x as i32, vs[0].y as i32], [vs[1].x as i32, vs[1].y as i32], [vs[2].x as i32, vs[2].y as i32]];
        let l = &mut self.ovl.layers;
        let Some((idx, c)) = fx_native::find(&l.fxw, &mut l.fx_used, &mut l.fx_cur, &pts[..n]) else {
            l.fx.no_rec += 1;
            return self.retain_draw(ty, "no-match");
        };
        let w = l.fxw[idx].v;
        // Consume the partner even on fallback, or a later particle at
        // these coordinates could inherit the wrong world-space record.
        if let Some(reason) = self.dependency(ty, vs) {
            return self.retain_draw(ty, reason);
        }
        let ok = if n == 3 { self.capture(ty, vs, at, Some([w[c[0]], w[c[1]], w[c[2]]])) } else { self.fx_line(vs, at, [w[c[0]], w[c[1]]]) };
        let st = &mut self.ovl.layers;
        if ok {
            st.fx.hit += 1;
        } else {
            st.fx.no_mode += 1;
        }
        if let Some(t0) = t0 {
            st.stats.fx_ns += t0.elapsed().as_nanos() as u64;
        }
        ok || self.retain_draw(ty, "effect-material-or-geometry")
    }

    /// A line (one GS pixel wide) as a quad of two triangles: each end gets the pixel offset +- half a pixel across the line.
    fn fx_line(&mut self, vs: &[Vtx; 3], at: u64, w: [WVert; 2]) -> bool {
        let (dx, dy) = ((vs[1].x as f32 - vs[0].x as f32) / 16.0, (vs[1].y as f32 - vs[0].y as f32) / 16.0);
        let len = (dx * dx + dy * dy).sqrt();
        if len < 1e-3 {
            return false;
        }
        let n = [-dy / len * 0.5, dx / len * 0.5];
        let corner = |e: usize, s: f32| WVert { p: w[e].p, off: [n[0] * s, n[1] * s] };
        let (a0, a1, b0, b1) = (corner(0, 1.0), corner(0, -1.0), corner(1, 1.0), corner(1, -1.0));
        let (v0, v1) = (vs[0], vs[1]);
        self.capture(2, &[v0, v0, v1], at, Some([a0, a1, b0])) && self.capture(2, &[v0, v1, v1], at, Some([a1, b0, b1]))
    }

    /// An upload into blocks [lo, hi) started (`trx_start`): the cached layer textures there are stale.
    pub(super) fn layers_note_upload(&mut self, lo: u32, hi: u32) {
        let layers = layer_tris::on();
        if layers {
            // Triangles waiting for texels that this upload overwrites read them first.
            self.resolve(Some((lo, hi)));
        }
        if layers || texreq::tracking() {
            self.ovl.layers.note_upload(lo, hi);
        }
    }

    /// The upload counter (`texreq` stamps its reads with it; counted while layers or texture requests are on).
    pub fn texreq_gen(&self) -> u64 {
        self.ovl.layers.up_gen
    }

    /// The upload stamp of a `texreq` read of `tex0` now: one less while a transfer into its blocks is still receiving data (IMAGE data
    /// split around a draw), so the rest of that upload counts as "uploaded since" and is read again at the next draw.
    pub fn texreq_stamp(&self, tex0: u64) -> u64 {
        let g = self.ovl.layers.up_gen;
        match self.trx_open {
            Some((lo, hi, _)) if texreq::tex_spans(tex0).iter().any(|s| s.0 < hi && lo < s.1) => g.saturating_sub(1),
            _ => g,
        }
    }

    /// The upload counter of the last upload (or copy) into the texels of `tex0` (its palette not counted); 0 when none was counted.
    pub fn texreq_tex_upload(&self, tex0: u64) -> u64 {
        let (lo, hi) = texreq::tex_spans(tex0)[0];
        self.ovl.layers.last_upload(lo, hi)
    }

    /// Nothing was uploaded into the blocks of the texture `tex0` or its palette since the counter was `since`, and the texture is no
    /// render target: reading it again returns the same texels.
    pub fn texreq_untouched(&self, tex0: u64, since: u64) -> bool {
        let spans = texreq::tex_spans(tex0);
        if (0..2).any(|c| {
            let fb = self.fb_span(c);
            spans.iter().any(|s| s.0 < fb.1 && fb.0 < s.1)
        }) {
            return false;
        }
        !self.texreq_uploaded(tex0, since)
    }

    /// Something was uploaded (or copied) into the blocks of the texture `tex0` or its palette since the counter was `since` (render
    /// targets not counted): the game put other texels behind the TEX0 word (texreq re-reads it at its next draw).
    pub fn texreq_uploaded(&self, tex0: u64, since: u64) -> bool {
        let l = &self.ovl.layers;
        if l.blk_gen.is_empty() {
            return l.up_gen != since;
        }
        // [RV3b-B1] A palette span past block 0x3fff counts its wrapped blocks at 0.. too (`texreq::in_vram`).
        let up = |&(lo, hi): &(u32, u32)| l.blk_gen[lo as usize..hi as usize].iter().any(|&g| g > since);
        texreq::tex_spans(tex0).iter().any(|&(lo, hi)| texreq::in_vram(lo, hi).iter().any(up))
    }

    /// The field about to be fed is a frozen-screen one (pause / title menu over the picture the game froze): its layers are not
    /// captured, the overlay draws them as it always did (the pack keeps the last native layers under the menu).
    pub fn set_layers_frozen(&mut self, frozen: bool) {
        self.ovl.layers.frozen = frozen;
    }

    /// The texture `tex0` for a layer: its texels from the cache (`Ready`), or a read that waits for the end of the field (`Pending`:
    /// the raster is finished then, so the read needs no mid-field sync). None: too many textures this field.
    fn layer_texture(&mut self, tex0: u64) -> Option<Src> {
        let key = tex0 & !(7u64 << 61);
        let now = self.ovl.layers.field_no;
        let l = &mut self.ovl.layers;
        let hint = l.idx.get(&key).copied().filter(|&i| l.cache.get(i).is_some_and(|e| e.key == key));
        if let Some(i) = hint.or_else(|| (0..l.cache.len()).find(|&i| l.cache[i].key == key)) {
            l.idx.insert(key, i);
            if (!l.cache[i].waits || l.cache[i].last == now) && l.fresh(i) {
                l.cache[i].last = now;
                l.stats.hits += 1;
                return Some(Src::Ready(l.cache[i].tex.clone(), l.cache[i].id));
            }
            l.cache.swap_remove(i);
            l.recount();
        }
        if let Some(i) = l.pending.iter().position(|p| p.key == key) {
            return Some(Src::Pending(i));
        }
        let (w, h) = (1usize << ((tex0 >> 26) & 15).min(10), 1usize << ((tex0 >> 30) & 15).min(10));
        if l.cache.iter().filter(|e| e.last == now && !e.target && !e.waits).count() + l.pending.len() >= MAX_TEX || w * h > 512 * 512 {
            return None;
        }
        let tex_span = self.cur_tex.map_or((0, NBLK), |s| (s.0, s.1.min(NBLK)));
        let cbp = ((tex0 >> 37) & 0x3fff) as u32;
        let clut_span = (cbp.min(NBLK), (cbp + 4).min(NBLK));
        // The draw flushed the texture's uploads; the palette's too.
        if self.any_pending(clut_span.0, clut_span.1) {
            self.flush(clut_span.0, clut_span.1);
        }
        // A texture drawn into by the prims queued so far must be read after them (and is never cached).
        let target = (0..2).any(|c| {
            let f = self.fb_span(c);
            tex_span.0 < f.1 && f.0 < tex_span.1
        });
        if target || legacy() {
            let (texa, texclut) = (self.r[0x3b], self.r[0x1c]);
            let (t, packed) = self.pack_texture(key, texa, texclut);
            let t = Arc::new(t);
            let id = layer_tris::texture_id(&t);
            let l = &mut self.ovl.layers;
            l.stats.reads += 1;
            if !legacy() || (!target && !packed) {
                let g = l.up_gen;
                l.cache.push(Entry { key, spans: [tex_span, clut_span], read_gen: g, checked: g, last: now, tex: t.clone(), id, target, waits: packed });
                l.targets += target as usize;
            }
            return Some(Src::Ready(t, id));
        }
        let l = &mut self.ovl.layers;
        l.pending.push(Pending { key, texa: self.r[0x3b], texclut: self.r[0x1c], spans: [tex_span, clut_span], req_gen: l.up_gen, tris: Vec::new() });
        Some(Src::Pending(l.pending.len() - 1))
    }

    /// The texels of `key` as local memory holds them, or the texture pack's image for them. The flag: the pack's file is still
    /// decoding, so this read is not kept in the cache (the next field asks again).
    fn pack_texture(&mut self, key: u64, texa: u64, texclut: u64) -> (Texture, bool) {
        let r = self.pack_texture_of(key, texa, texclut);
        crate::texcensus::effect(&r.0);
        r
    }
    fn pack_texture_of(&mut self, key: u64, texa: u64, texclut: u64) -> (Texture, bool) {
        let ptr = self.vram().as_ptr();
        let r = super::super::layer_repl::replace(&self.vram, key, texa, texclut);
        match r {
            super::super::layer_repl::Repl::Done(mut t) => {
                // [b73 P] TCC 0: the GS does not use the texture's alpha (`texreq::read` reads it opaque); a pack image's neither.
                if (key >> 34) & 1 == 0 {
                    t.rgba.iter_mut().for_each(|p| p[3] = 255);
                }
                let own = unsafe { texreq::read(ptr, key) };
                layer_tris::note_original(layer_tris::texture_id(&t), layer_tris::picture(&own));
                (t, false)
            }
            super::super::layer_repl::Repl::Pending => (unsafe { texreq::read(ptr, key) }, true),
            super::super::layer_repl::Repl::None => (unsafe { texreq::read(ptr, key) }, false),
        }
    }

    /// Reads the pending textures (all, or those whose blocks overlap [lo, hi)) from local memory, after the queued draws and uploads,
    /// gives them to their triangles and the cache.
    fn resolve(&mut self, only: Option<(u32, u32)>) {
        let hit = |p: &Pending| only.is_none_or(|(lo, hi)| p.spans.iter().any(|s| s.0 < hi && lo < s.1));
        if !self.ovl.layers.pending.iter().any(hit) {
            return;
        }
        self.finish();
        let now = self.ovl.layers.field_no;
        let all = std::mem::take(&mut self.ovl.layers.pending);
        let (take, keep): (Vec<Pending>, Vec<Pending>) = all.into_iter().partition(hit);
        self.ovl.layers.pending = keep;
        for p in take {
            let (t, packed) = self.pack_texture(p.key, p.texa, p.texclut);
            let t = Arc::new(t);
            let id = layer_tris::texture_id(&t);
            let l = &mut self.ovl.layers;
            l.stats.reads += 1;
            for &i in &p.tris {
                l.tris[i].tex = t.clone();
                l.tris[i].id = id;
            }
            l.cache.push(Entry { key: p.key, spans: p.spans, read_gen: p.req_gen, checked: p.req_gen, last: now, tex: t, id, target: false, waits: packed });
        }
    }

    /// A world-layer triangle of an overlay field: captured for the native draw (true = do not draw it here), or false when it is
    /// something the native draw does not reproduce (the overlay draws it as before): so nothing is ever removed without being drawn.
    pub(super) fn layer_capture(&mut self, ty: u32, vs: &[Vtx; 3], at: u64) -> bool {
        // [b73 Q2] Lines (PRIM 1 / 2) too: one GS pixel wide quads (`line_quad`), so they are no longer pixel stairs in the window.
        let n = match ty {
            1 | 2 => 2,
            3..=5 => 3,
            _ => return self.retain_draw(ty, "layer-type"),
        };
        if self.ovl.layers.frozen || !layer_tris::on() {
            return self.retain_draw(ty, "layers-disabled");
        }
        if self.ovl.layers.tris.len() + (n == 2) as usize >= MAX_TRIS {
            return self.retain_draw(ty, "triangle-limit");
        }
        // The pack places a triangle by its depth words: one it could not place stays in the overlay.
        if vs[..n].iter().any(|v| v.z == 0 || v.z >= 0x00ff_0000) {
            return self.retain_draw(ty, "invalid-depth");
        }
        if let Some(reason) = self.dependency(ty, vs) {
            return self.retain_draw(ty, reason);
        }
        let t0 = timing().then(std::time::Instant::now);
        let r = if n == 2 {
            // Both halves share the mode, the texture and the vertices: the second is taken when the first is.
            line_quad(vs).is_some_and(|[a, b]| self.capture(3, &a, at, None) && self.capture(3, &b, at, None))
        } else {
            self.capture(ty, vs, at, None)
        };
        self.ovl.layers.fx.layer_kept += !r as u32;
        if let Some(t0) = t0 {
            self.ovl.layers.stats.ns += t0.elapsed().as_nanos() as u64;
        }
        r || self.retain_draw(ty, "layer-material-or-geometry")
    }

    fn capture(&mut self, _ty: u32, vs: &[Vtx; 3], at: u64, world: Option<[WVert; 3]>) -> bool {
        let c = ((at >> 9) & 1) as usize;
        let tex0 = self.r[0x06 + c];
        let m = if world.is_some() { fx_mode(at, self.r[0x47 + c], self.r[0x42 + c], tex0) } else { mode(at, self.r[0x47 + c], self.r[0x42 + c], tex0) };
        let Some((blend, decal)) = m else { return false };
        let (additive, replace) = (blend == Blend::Add, blend == Blend::Replace);
        // [b73 P] A FIX blend: the factor goes into the vertex colour, the texture is read without its alpha (TCC 0), no decal.
        let lash_source = if (additive || self.r[0x42+c] == 0x8000000044) && world.is_none() && at & 0x10 != 0 {
            self.lash.source(tex0,self.r[0x42+c])
        } else {None};
        let fix = fix_factor(self.r[0x42 + c]).filter(|_| !replace);
        let (tex0, decal_in) = if fix.is_some() { (tex0 & !(1 << 34), decal) } else { (tex0, false) };
        let decal = decal && fix.is_none();
        // ZBUF ZMSK off: the prim writes depth (a replace sheet keeps what is drawn after it behind it hidden).
        let zwrite = replace && (self.r[0x4e + c] >> 32) & 1 == 0;
        // Its alpha test decides which pixels write colour and depth (`pass_layer_replace`); over / add layers pass every pixel.
        let alpha = if replace { layer_tris::AlphaTest::of(self.r[0x47 + c]) } else { layer_tris::AlphaTest::ALWAYS };
        let fst = at & 0x100 != 0;
        // The texture's size is in its TEX0 (what the read returns).
        let (w, h) = ((1u32 << ((tex0 >> 26) & 15).min(10)) as f32, (1u32 << ((tex0 >> 30) & 15).min(10)) as f32);
        let o = self.r[0x18 + c];
        let (ox, oy) = ((o & 0xffff) as f32, ((o >> 32) & 0xffff) as f32);
        // [b73 Q2] PRIM IIP off (flat): the GS colours the whole prim with its last vertex (`gs_raster.rs` TriSetup `flat` = vertex 2).
        let flat = (at & 8 == 0).then_some(vs[2].rgba);
        let vert = |v: &Vtx| {
            // An untextured prim's S / T / Q are whatever the registers last held: no coordinate (the blank texel).
            let uv = if at & 0x10 == 0 {
                [0.0; 2]
            } else if fst {
                [v.u as f32 / 16.0 / w, v.v as f32 / 16.0 / h]
            } else if v.q != 0.0 {
                [v.s / v.q, v.t / v.q]
            } else {
                [0.0; 2]
            };
            let c = flat.unwrap_or(v.rgba);
            let rgba = fix.map_or(c, |k| fix_colour(c, k, decal_in, additive));
            LayerVert { px: (v.x as f32 - ox) / 16.0, py: (v.y as f32 - oy) / 16.0, z: v.z, rgba, uv, f: if at & 0x20 != 0 { v.f } else { 255 } }
        };
        let v = [vert(&vs[0]), vert(&vs[1]), vert(&vs[2])];
        if v.iter().any(|p| !p.uv[0].is_finite() || !p.uv[1].is_finite()) {
            return false;
        }
        let src = if at & 0x10 != 0 { self.layer_texture(tex0) } else { Some(Src::Ready(self.ovl.layers.blank.get_or_insert_with(|| Arc::new(Texture { w: 1, h: 1, rgba: vec![[255; 4]] })).clone(), 0)) };
        let Some(src) = src else { return false };
        if timing() && at & 0x20 != 0 {
            let st = &mut self.ovl.layers.stats;
            let m = vs.iter().map(|v| v.f).min().unwrap_or(255);
            st.fog_min = if st.fog_n == 0 { m } else { st.fog_min.min(m) };
            st.fog_n += (m < 255) as u32;
        }
        let l = &mut self.ovl.layers;
        let (tex, id) = match &src {
            Src::Ready(t, id) => (t.clone(), *id),
            Src::Pending(_) => (l.blank.get_or_insert_with(|| Arc::new(Texture { w: 1, h: 1, rgba: vec![[255; 4]] })).clone(), 0),
        };
        // An effect prim honours its own depth test; a world layer is always tested.
        let depth = world.is_none() || depth_tested(self.r[0x47 + c]);
        if world.is_some() {
            l.fx.tested += depth as u32;
            l.fx.no_depth += !depth as u32;
        }
        let slid = at & 0x10 != 0 && self.r[0x08 + c] & 15 == 5 && v.iter().any(|p| p.uv.iter().any(|x| !(-0.03..=1.03).contains(x)));
        let whole = LayerTri { slid, lash_source, v, tex, id, additive, decal, world, depth, untextured: at & 0x10 == 0, replace, zwrite, alpha };
        // The texture's CLAMP mode: a picture slid past its edge shows its outer texels there, not itself again (layer_edges.rs).
        let parts = (at & 0x10 != 0 && layer_edges::on()).then(|| layer_edges::split(&v, world, self.r[0x08 + c], [w, h], layer_tris::z_offset())).flatten();
        let parts = parts.filter(|p| l.tris.len() + p.len() < MAX_TRIS);
        if let Src::Pending(p) = src {
            let first = l.tris.len();
            l.pending[p].tris.extend(first..first + parts.as_ref().map_or(1, Vec::len));
        }
        // Nearly every one is drawn as it is: no list and no second handle of its picture for it.
        match parts {
            None => l.tris.push(whole),
            Some(parts) => l.tris.extend(parts.into_iter().map(|(v, world)| LayerTri { v, world, ..whole.clone() })),
        }
        true
    }

    /// The triangles captured since the last call (one field).
    pub fn take_layers(&mut self) -> Vec<LayerTri> {
        let t0 = timing().then(std::time::Instant::now);
        self.resolve(None);
        let l = &mut self.ovl.layers;
        if let Some(t0) = t0 {
            l.stats.ns += t0.elapsed().as_nanos() as u64;
        }
        l.field_no += 1;
        if legacy() {
            l.cache.clear();
        } else {
            let now = l.field_no;
            l.cache.retain(|e| now - e.last < 8);
            l.idx.clear();
        }
        l.recount();
        let n = l.tris.len();
        self.ovl.routes.report(n);
        let fx = std::mem::take(&mut l.fx);
        if fx_log() && (fx.hit + fx.no_rec + fx.no_mode + fx.no_type + fx.layer_kept > 0 || !l.fxw.is_empty()) {
            eprintln!("fxnative field {}: {} records, {} prims native ({} depth-tested, {} not), {} without a record, {} with a blend the layers do not reproduce, {} of a type not handled; {} world-layer prims left in the overlay", l.field_no, l.fxw.len(), fx.hit, fx.tested, fx.no_depth, fx.no_rec, fx.no_mode, fx.no_type, fx.layer_kept);
        }
        l.fxw.clear();
        if timing() && n > 0 {
            let st = std::mem::take(&mut l.stats);
            let cap = fx_native::take_cap_ns();
            eprintln!("layertime field {}: {} tris, {:.3} ms, {} texture reads, {} cache hits, fog: {} tris with F < 255 (min F {}), fogcol {:#x}; fx: {:.3} ms find+capture, {:.3} ms records (VIF thread)", l.field_no, n, st.ns as f64 / 1e6, st.reads, st.hits, st.fog_n, st.fog_min, self.r[0x3d], st.fx_ns as f64 / 1e6, cap as f64 / 1e6);
        } else {
            l.stats = Stats::default();
        }
        std::mem::take(&mut self.ovl.layers.tris)
    }
}

#[cfg(test)]
mod tests {
    use super::{Blend, Entry, Layers, fix_colour, fix_factor, fx_mode, mode};

    #[test]
    fn fix_blends_are_drawn_natively_with_the_factor_in_the_colour() {
        let (tme_abe, test) = (0x7c, 0x53001);
        // R&C3 Shock Blaster arcs (b73 P): world layers ALPHA 0x<FIX>00000068, PSMT8 modulate, ATST NEVER + AFAIL RGB_ONLY.
        for (alpha, fix) in [(0x80_0000_0068u64, 0x80u8), (0x2a_0000_0068, 0x2a), (0x1e_0000_0068, 0x1e)] {
            assert_eq!(mode(tme_abe, test, alpha, 0x8006_8225_9930_7415), Some((Blend::Add, false)));
            assert_eq!(fix_factor(alpha), Some(fix));
        }
        assert_eq!(fx_mode(tme_abe, test, 0x80_0000_0068, 0x13 << 20), Some((Blend::Add, false)));
        // A FIX blend from a direct-colour texture (a frame / chain buffer laid back) stays in the overlay; with C = As it is taken.
        assert_eq!(mode(tme_abe, test, 0x80_0000_0068, 0x6_2001_37a0), None);
        assert_eq!(mode(tme_abe, test, 0x48, 0x6_2001_37a0), Some((Blend::Add, false)));
        assert_eq!(fx_mode(0x40, test, 0x40_0000_0064, 0), Some((Blend::Over, false)));
        // C = As: no factor, whatever FIX holds (the lava's 0x88, the windows' 0x44).
        assert_eq!(fix_factor(0x80_0000_0088), None);
        assert_eq!(fix_factor(0x40_0000_0044), None);
        // Additive: rgb x FIX >> 7 at alpha 1.0 (128); over: the colour as it is at alpha FIX; a decal is a modulate by 128.
        assert_eq!(fix_colour([84, 84, 170, 127], 0x80, false, true), [84, 84, 170, 128]);
        assert_eq!(fix_colour([128, 64, 255, 0], 0x2a, false, true), [42, 21, 83, 128]);
        assert_eq!(fix_colour([200, 200, 200, 255], 0xff, false, true), [255, 255, 255, 128]);
        assert_eq!(fix_colour([10, 20, 30, 40], 0x40, false, false), [10, 20, 30, 0x40]);
        assert_eq!(fix_colour([10, 20, 30, 40], 0x40, true, false), [128, 128, 128, 0x40]);
        assert_eq!(fix_colour([10, 20, 30, 40], 0x40, true, true), [64, 64, 64, 128]);
    }
    use crate::level::Texture;
    use std::sync::Arc;

    #[test]
    fn the_canopy_and_lamp_glows_are_reproducible() {
        let tme_abe = 0x10 | 0x40;
        // Canopy glass: TEST 0x5380b ALPHA 0x44, T8 texture, modulate.
        assert_eq!(mode(tme_abe, 0x5380b, 0x44, 0x13 << 20), Some((Blend::Over, false)));
        // Additive glow (ALPHA 0x48), decal.
        assert_eq!(mode(tme_abe, 0x53001, 0x48, (0x00 << 20) | (1 << 35)), Some((Blend::Add, true)));
    }

    #[test]
    fn the_blend_table_takes_over_additive_and_replace_and_nothing_else() {
        let tme_abe = 0x10 | 0x40;
        // Level-14 lava: PRIM 0x7c, TEST 0x5380b, ALPHA 0x8000000088 (FIX 0x80 is not read: C = As), TEX0 PSMT8 modulate.
        let lava = 0x8006_5985_dd30_b2d0u64;
        assert_eq!(mode(0x7c, 0x5380b, 0x80_0000_0088, lava), Some((Blend::Replace, false)));
        // Level 6 windows 0x44 and the Aranos glows 0x48 keep their kinds.
        assert_eq!(mode(tme_abe, 0x5360b, 0x44, 0x8006_46a5_9930_728c), Some((Blend::Over, false)));
        assert_eq!(mode(tme_abe, 0x5380b, 0x80_0000_0048, 0x13 << 20), Some((Blend::Add, false)));
        // Every (A, B, C, D) but the three (over / additive also with C = FIX, b73 P): none (the overlay draws them). C = Ad, B = Cs,
        // D = Cs, A = Cd / 0, a replace with C = FIX.
        for alpha in 0..0x100u64 {
            let want = match alpha {
                0x44 | 0x64 => Some(Blend::Over),
                0x48 | 0x68 => Some(Blend::Add),
                0x88 => Some(Blend::Replace),
                _ => None,
            };
            assert_eq!(mode(tme_abe, 0x5380b, alpha, 0x13 << 20).map(|m| m.0), want, "ALPHA {alpha:#x}");
        }
        // The effect program's prims are over / additive only: a replace one stays in the overlay.
        assert_eq!(fx_mode(tme_abe, 0x5380b, 0x88, 0x13 << 20), None);
        assert_eq!(fx_mode(0x40, 0x5380b, 0x88, 0), None);
        assert_eq!(fx_mode(tme_abe, 0x5380b, 0x48, 0x13 << 20), Some((Blend::Add, false)));
    }

    #[test]
    fn a_replace_layer_takes_every_alpha_test_and_decodes_it() {
        use super::layer_tris::AlphaTest;
        let tme_abe = 0x10 | 0x40;
        // Every AFAIL (KEEP, FB_ONLY, ZB_ONLY, RGB_ONLY) of an alpha-tested replace prim is drawn natively; over / add keep RGB_ONLY only.
        for afail in 0..4u64 {
            let test = (0x5380b & !0x3000) | afail << 12;
            assert_eq!(mode(tme_abe, test, 0x88, 0x13 << 20).map(|m| m.0), Some(Blend::Replace), "AFAIL {afail}");
            assert_eq!(mode(tme_abe, test, 0x44, 0x13 << 20).is_some(), matches!(afail, 1 | 3), "over, AFAIL {afail}");
        }
        // The lava's TEST 0x5380b: ATE, ATST GEQUAL, AREF 0x80, AFAIL RGB_ONLY (ZTE, ZTST GEQUAL above bit 16 are not read here).
        let lava = AlphaTest::of(0x5380b);
        assert_eq!(lava, AlphaTest { atst: 5, aref: 0x80, afail: 3 });
        assert!(lava.passes(0x80) && lava.passes(0xff) && !lava.passes(0x7f));
        // ATE off: every pixel passes, whatever ATST / AREF / AFAIL say.
        assert_eq!(AlphaTest::of(0x5380a), AlphaTest::ALWAYS);
        assert_eq!(AlphaTest::of(0x30000), AlphaTest::ALWAYS);
        // ATST: NEVER, ALWAYS, LESS, LEQUAL, EQUAL, GEQUAL, GREATER, NOTEQUAL against AREF 0x40.
        let want = [[false, false, false], [true, true, true], [true, false, false], [true, true, false], [false, true, false], [false, true, true], [false, false, true], [true, false, true]];
        for (atst, w) in want.iter().enumerate() {
            let t = AlphaTest::of(1 | (atst as u64) << 1 | 0x40 << 4);
            assert_eq!(t.aref, 0x40);
            assert_eq!([t.passes(0x3f), t.passes(0x40), t.passes(0x41)], *w, "ATST {atst}");
        }
        assert_eq!(AlphaTest { atst: 5, aref: 0x80, afail: 3 }.word(), 5 | 0x80 << 3);
    }

    #[test]
    fn the_replace_draws_follow_afail_and_zmsk() {
        use super::layer_tris::AlphaTest;
        let t = |atst, afail| AlphaTest { atst, aref: 0x80, afail };
        // Depth-writing prim (the lava): passing pixels colour + depth; failing ones per AFAIL in a second draw.
        assert_eq!(t(5, 3).sides(true), ((true, true), Some((true, false))), "RGB_ONLY: colour, no depth");
        assert_eq!(t(5, 1).sides(true), ((true, true), Some((true, false))), "FB_ONLY: colour, no depth");
        assert_eq!(t(5, 2).sides(true), ((true, true), Some((false, true))), "ZB_ONLY: depth only");
        assert_eq!(t(5, 0).sides(true), ((true, true), None), "KEEP: nothing");
        // No depth writes (ZMSK on): RGB_ONLY / FB_ONLY failing pixels write what passing ones do -> one draw, no test.
        assert_eq!(t(5, 3).sides(false), ((true, false), None));
        assert_eq!(t(5, 3).first_draw(false), AlphaTest::ALWAYS);
        assert_eq!(t(5, 2).sides(false), ((true, false), None), "ZB_ONLY without depth writes: a failing pixel writes nothing");
        assert_eq!(t(5, 2).first_draw(false), t(5, 2));
        assert_eq!(t(5, 3).first_draw(true), t(5, 3), "the first draw keeps the test when the sides differ");
        // ATST ALWAYS / ATE off: one draw.
        assert_eq!(AlphaTest::ALWAYS.sides(true), ((true, true), None));
        assert_eq!(t(1, 0).sides(true), ((true, true), None));
        // NEVER: the first draw keeps nothing, the failing side draws every pixel.
        assert_eq!(t(0, 3).sides(true), ((true, true), Some((true, false))));
    }

    #[test]
    fn cut_outs_and_unknown_blends_stay_in_the_overlay() {
        let tme_abe = 0x10 | 0x40;
        // ATST GEQUAL with AFAIL KEEP cuts pixels out.
        assert_eq!(mode(tme_abe, 0x1380b & !0x3000, 0x44, 0x13 << 20), None);
        // A replace with fixed alpha (C = 2), Ad (C = 1), no blend, an untextured replace, highlight.
        assert_eq!(mode(tme_abe, 0x5380b, 0x80_0000_00a8, 0x13 << 20), None);
        assert_eq!(mode(tme_abe, 0x5380b, 0x54, 0x13 << 20), None);
        assert_eq!(mode(0x10, 0x5380b, 0x44, 0x13 << 20), None);
        assert_eq!(mode(0x40, 0x5380b, 0x88, 0), None);
        assert_eq!(mode(tme_abe, 0x5380b, 0x44, (0x13 << 20) | (2 << 35)), None);
        // ZB_ONLY cuts the colour too (the native over / add draw has no alpha test).
        assert_eq!(mode(tme_abe, 0x5280b, 0x44, 0x13 << 20), None);
    }

    #[test]
    fn b73_q2_untextured_and_colour_only_layers_are_drawn_natively() {
        // R&C3 level 4 nanotech level-up: untextured flat over tri-strips (PRIM 0x144, TEST 0x5380b ALPHA 0x44); the TEX0 left in
        // the register does not matter. Also with a FIX factor; a replace stays.
        assert_eq!(mode(0x144, 0x5380b, 0x44, 0x8006_7ea5_5530_73f9), Some((Blend::Over, false)));
        assert_eq!(mode(0x144, 0x5380b, 0x48, 0x2 << 35), Some((Blend::Add, false)));
        assert_eq!(mode(0x144, 0x5380b, 0x40_0000_0068, 0), Some((Blend::Add, false)));
        assert_eq!(mode(0x40, 0x5380b, 0x44, 0x13 << 20), Some((Blend::Over, false)));
        // ATST NEVER + AFAIL FB_ONLY (0x513f1, level 4): every pixel writes its colour and no depth = no cut-out for these draws.
        assert_eq!(mode(0x15c, 0x513f1, 0x44, 0x8006_6b25_5530_735d), Some((Blend::Over, false)));
        assert_eq!(mode(0x15c, 0x513f1, 0x88, 0x13 << 20), Some((Blend::Replace, false)));
        // KEEP still cuts.
        assert_eq!(mode(0x15c, 0x5080b, 0x44, 0x13 << 20), None);
    }

    #[test]
    fn b73_q2_a_line_becomes_a_one_pixel_quad_whose_last_vertex_is_the_second_end() {
        use super::super::Vtx;
        let v = |x: u16, y: u16, c: u8| Vtx { x, y, z: 0x1000, rgba: [c; 4], ..Vtx::default() };
        let [a, b] = super::line_quad(&[v(32000, 32000, 10), v(32160, 32000, 200), v(0, 0, 0)]).unwrap();
        // Horizontal, 10 pixels: half a pixel (8 sixteenths) above and below each end.
        assert_eq!([a[0].y, a[1].y, a[2].y], [32008, 31992, 32008]);
        assert_eq!([b[0].y, b[1].y, b[2].y], [31992, 31992, 32008]);
        assert_eq!([a[0].x, a[1].x, a[2].x, b[1].x], [32000, 32000, 32160, 32160]);
        // Vertex 2 of both is the second end (a flat line takes its colour).
        assert_eq!((a[2].rgba, b[2].rgba), ([200; 4], [200; 4]));
        assert!(super::line_quad(&[v(5, 5, 0), v(5, 5, 0), v(0, 0, 0)]).is_none());
    }

    #[test]
    fn an_upload_into_the_texture_or_its_palette_makes_the_cached_texels_stale() {
        let mut l = Layers::default();
        let t = Arc::new(Texture { w: 1, h: 1, rgba: vec![[0; 4]] });
        l.note_upload(0, 4); // before the read: harmless
        l.cache.push(Entry { key: 1, spans: [(100, 108), (200, 204)], read_gen: l.up_gen, checked: l.up_gen, last: 0, tex: t, id: 1, target: false, waits: false });
        assert!(l.fresh(0));
        l.note_upload(300, 310); // elsewhere
        assert!(l.fresh(0), "an upload elsewhere keeps the entry");
        l.note_upload(107, 109); // the last texture block
        assert!(!l.fresh(0), "an upload into the texture");
        l.cache[0].read_gen = l.up_gen;
        l.cache[0].checked = l.up_gen;
        assert!(l.fresh(0));
        l.note_upload(203, 204); // the palette
        assert!(!l.fresh(0), "an upload into the palette");
    }

    #[test]
    fn a_texture_inside_a_frame_buffer_is_kept_until_something_is_drawn_into_it() {
        let mut l = Layers::default();
        let t = Arc::new(Texture { w: 1, h: 1, rgba: vec![[0; 4]] });
        l.cache.push(Entry { key: 1, spans: [(0x3604, 0x3608), (0, 0)], read_gen: 0, checked: 0, last: 0, tex: t, id: 1, target: true, waits: false });
        l.targets = 1;
        l.note_draw((0x1e00, 0x2c00)); // the overlay
        l.note_draw((0x3500, 0x3604)); // ends where the texture begins
        assert_eq!((l.cache.len(), l.targets), (1, 1));
        l.note_draw((0x3500, 0x3605));
        assert!(l.cache.is_empty() && l.targets == 0);
    }

    #[test]
    fn the_last_upload_into_a_span_is_its_newest_block_stamp() {
        let mut l = Layers::default();
        assert_eq!(l.last_upload(0, 4), 0, "nothing counted yet");
        l.note_upload(2, 3);
        let g = l.up_gen;
        l.note_upload(10, 20);
        assert_eq!(l.last_upload(0, 4), g, "the upload into block 2");
        assert_eq!(l.last_upload(4, 10), 0, "never uploaded");
        assert_eq!(l.last_upload(0, 16), l.up_gen);
    }
}
