//! R&C2 HUD overlay mode of the software GS (`overlay.rs` drives it): while rac-rs draws the 3D world natively, the GS draws
//! only the HUD (and the effect programs `overlay::progs` still runs) into a cleared, see-through buffer; the window lays
//! that over the native picture. Off (`GsOvl::on` false) for every R&C1 field. Child of `gs.rs` (Gs's private fields).
use super::super::gs_front::{Front, FrontPic};
use super::super::gs_mem::{a32, luts, span};
use super::super::gs_raster::Ctx;
use super::super::grab::Grab;
use super::super::ovl_vote::PLANE;
use super::Gs;

/// Overlay state of a field (Gs::ovl).
#[derive(Default)]
pub(in crate::gsfull) struct GsOvl {
    /// HUD overlay field (overlay::raster): on, the shown size, the buffer the HUD draws into this field (FBP blocks, FBW)
    /// and last field's.
    pub(in crate::gsfull) on: bool,
    size: (u32, u32),
    target: Option<(u32, u32)>,
    /// The part of the overlay buffer cleared this field (w, h): the HUD context's SCISSOR within the shown size.
    clip: (u32, u32),
    last: Option<u32>,
    /// The segment being fed is an effect program's (overlay::raster): its overlay pixels are depth-tested (Ctx::ozfx).
    pub(super) fx: bool,
    /// The prim being drawn is a world layer (`world_layer`): drawn into the overlay like an effect.
    pub(super) layer: bool,
    /// [b46 fix round] The qwords fed next are a flight field's cosmos (overlay::raster, `OvlField::space_at`): the picture's lowest
    /// layer. Its overlay pixels are kept apart from the HUD's (`Ctx::ozfar`, `ovl_vote::SPACE`: drawn under the whole native scene), and this GS draws them also
    /// when the GPU capture draws the HUD (`skip_hud` leaves `ozfx` draws alone).
    pub(super) space: bool,
    /// The world layers captured this field for the native draw (`gs_layers.rs`).
    pub(super) layers: super::layers::Layers,
    pub(super) routes: super::route::Routes,
    /// The flashes over the whole screen of this field, summed (gs_fill.rs): never overlay pixels.
    pub(super) fill: [u32; 3],
    /// The GPU capture draws this field's HUD (`set_hud_skip`; gscap/rc2.rs): the HUD prims are not drawn here, only the effects.
    pub(in crate::gsfull) skip_hud: bool,
    /// Effect Z per overlay pixel (1024 x 1024; allocated by the first overlay field): the depth of the effect that coloured the pixel
    /// most (`ovl_vote.rs`), then the same size of vote weights.
    z: Vec<u32>,
    /// See-through byte per overlay pixel (1024 x 1024, 255 = all of the native picture; `overlay_px` keeps it, `overlay_cover`
    /// reads it). Its own plane, not the buffer's top byte: the game keeps data there (Boldan: Ratchet's and his ship's T8H
    /// indices at TBP 0..0x6ff, under a 512 x 512 HUD buffer at FBP 0), which a clear to 0xff000000 turned into one colour.
    t: Vec<u8>,
    /// [b86 X] The see-through share above the whole native picture per overlay pixel (1024 x 1024, 0 = none; [b87 R1] halved:
    /// t + 2 tb = 255 T up to `OVL_T_MAX` 765 = 3 x): a pass that brightens the frame under it (the explosion flash disc, Cd As + Cd).
    /// Allocated and cleared with `t`.
    tb: Vec<u8>,
    /// [b14 S] The subtract plane (R&C3, with the mask plane): per pixel the rgb bytes a subtracting blend takes off the picture under it
    /// (`Ctx::osub`; 1024 x 1024 u32). Allocated and cleared with `t`; empty for the other games.
    sub: Vec<u32>,
    /// The grabbed-backdrop area (grab.rs; `set_grab`): None = off.
    pub(super) grab: Option<Grab>,
    omitted_restore: bool,
    /// The IMAGE transfer in progress lands in the area: its data is dropped (`Gs::image`; reset by every TRXDIR write).
    pub(super) trx_drop: bool,
    /// The depth planes were cleared for this field's frozen-screen menu (`menu_z_reset`).
    pub(super) z_reset: bool,
    /// The segment being fed is a Z-only moby run (`gs_front.rs`; overlay::raster).
    pub(super) zonly: bool,
    /// The front layer (allocated by the first Z-only draw) and whether a Z-only draw went into its moby plane this field.
    front: Option<Box<Front>>,
    /// [R3] The shown buffer's state (gs_dim.rs; used only while a pack has it on).
    dim: super::super::gs_dim::Dim,
    pub(super) mz_dirty: bool,
    /// The segment being fed is a cover segment (`gs_cover.rs`; overlay::raster), and the box of the effect prims queued so far
    /// in the field (None = none: nothing to cover).
    pub(super) cover: bool,
    pub(super) cover_box: Option<[i16; 4]>,
    /// The mask plane (gs_mask.rs; 1024 x 1024, 0 = no draw of the field wrote the alpha, else alpha + 1; allocated by the first
    /// overlay field of a pack that switched it on).
    m: Vec<u16>,
    /// [b14 S3] The retail bloom chain's buffers (gs_bloom.rs; used only while a pack has it on).
    bloom: super::super::gs_bloom::Bloom,
    /// [b18 R1, review 17 A n2] `overlay_depth`'s moby-row flags and row maxima, kept between presents (empty for the other games).
    mrows: Vec<bool>,
    mrm: Vec<u32>,
    /// [b19 B] `RAC_BLOOMLOG=2` find-out: the target's hot pixels after the last looked-at draw, and that draw's registers.
    who: (u32, String),
    /// [PC] What this field leaves out (gs_lean.rs), and the qwords it is fed from (address, count; None: not in `overlay::raster`).
    pub(super) lean: super::lean::Lean,
    pub(in crate::gsfull) lean_qs: Option<(usize, usize)>,
    /// [b75 GL] This field's glow sources taken at the shrink (`gs_bloom::glow_sources`: w, h, RGBA8; empty = none), handed to the native
    /// glow at the present (`take_overlay_glow`).
    glow: (u32, u32, Vec<u8>),
}

/// [b18 R1, review 17 A M2; b19 B, review 18 A m4] The shrink's look (`Gs::bloom_skip`, after the queue is rasterized): the shrink's
/// source `(tbp, tbw, psm)` holds an overlay pixel with alpha above 0x80 inside the cleared area `clip` and outside the `tiles` world
/// layers drew into this field [b19 B: Clank's lamp and eye are layers, no effect]. A source that is not this field's overlay target
/// holds no overlay pixel: not hot; a source the scan cannot read (not PSMCT32, past VRAM): hot (drawn).
/// [b20 F2, review 19 A m2] `limit`: the hot-pixel count inside the tiles above which the field is hot (`Bloom::layer_limit`).
fn shrink_look(vram: &[u8], target: Option<(u32, u32)>, clip: (u32, u32), (tbp, tbw, psm): (u32, u32, u32), tiles: &[u64], limit: u32) -> bool {
    if target.map(|t| t.0) != Some(tbp) {
        return false;
    }
    let b = |tiles: &[u64], limit| super::super::gs_bloom::hot_count(vram, (tbp, tbw, psm), clip, tiles, limit);
    // [b19 B] Outside the layers' tiles one pixel makes the field hot; inside them only more than `LAYER_PX` in all (a flash over
    // Ratchet / Clank lies in their tiles: run b19_flash_m1024).
    let hot = b(tiles, 1).is_none_or(|n| n > 0) || b(&[], limit + 1).is_none_or(|n| n > limit);
    if hot && super::super::gs_bloom::log_on() {
        let st = super::super::gs_bloom::hot_stats(vram, tbp, tbw, clip.0, clip.1);
        let own = super::super::gs_bloom::hot_count(vram, (tbp, tbw, psm), clip, tiles, u32::MAX).unwrap_or(0);
        eprintln!("bloomskip: hot at the shrink: {own} px outside layer tiles, {} px in all, box {:?}, max alpha {:#x}, first rgba {:08x}", st.0, st.1, st.2, st.3);
    }
    hot
}

/// [b19 B; b20 F2, review 19 A m1 / n1] The inclusive pixel box `(x0, y0, x1, y1)` of a layer prim (type `ty`, its first vertices
/// `vs` as `kick` orders them, window offset `of` in 1/16 pixels) clipped to the context's SCISSOR register `sc` (SCAX0 / SCAX1 /
/// SCAY0 / SCAY1, inclusive); None = nothing inside. A sprite's second corner is exclusive (pixels up to one before it).
pub(super) fn layer_px_box(ty: u32, (ofx, ofy): (i32, i32), vs: &[super::Vtx; 3], sc: u64) -> Option<(i32, i32, i32, i32)> {
    let n = match ty {
        0 => 1,
        1 | 2 | 6 => 2,
        _ => 3,
    };
    let end = if ty == 6 { 1 } else { 0 };
    let (mut b0, mut b1) = ((i32::MAX, i32::MAX), (i32::MIN, i32::MIN));
    for v in &vs[..n] {
        let (x, y) = (v.x as i32 - ofx, v.y as i32 - ofy);
        (b0, b1) = ((b0.0.min(x >> 4), b0.1.min(y >> 4)), (b1.0.max((x - end) >> 4), b1.1.max((y - end) >> 4)));
    }
    let f = |s: u32| ((sc >> s) & 0x7ff) as i32;
    let (x0, y0, x1, y1) = (b0.0.max(f(0)), b0.1.max(f(32)), b1.0.min(f(16)), b1.1.min(f(48)));
    (x0 <= x1 && y0 <= y1).then_some((x0, y0, x1, y1))
}

impl Gs {
    /// Path, VU1 program and HUD flag of the data fed next (overlay fields: the overlay context depends on the HUD flag).
    pub fn set_seg(&mut self, path: u8, prog: u8, hud: bool) {
        if hud != self.hud {
            self.ctx_dirty = true;
        }
        // [b72 D] A skipped world program (PATH1, not drawn here: the native picture replaces it) would have left the FOG register at
        // its last vertex's F, unfogged on the PS2; without it a later XYZ2 prim with FGE took a stale F 0 (black smoke). Its own
        // XYZF2 / FOG writes, if any, still come after this (gs_mask.rs `set_world_fog`; R&C3 only).
        if path == 1 && !hud && self.ovl.on && super::super::gs_mask::world_fog() {
            self.fog = 255;
        }
        (self.path, self.prog, self.hud) = (path, prog, hud);
    }

    /// Starts a field in HUD overlay mode (shown size w x h) or not. The game draws the HUD into its back buffer (Aranos:
    /// FBP 0x1e00 blocks) and copies that to the shown one at the next field's start [C: rac2 shots RAC2_FBLOG field 2540],
    /// so the overlay is the buffer of the first HUD draw, cleared just before it; last field's buffer gets no scene draws.
    pub fn set_overlay(&mut self, on: bool, size: (u32, u32)) {
        if on != self.ovl.on {
            self.ctx_dirty = true;
        }
        self.ovl.last = if on { self.ovl.target.map(|o| o.0) } else { None };
        if on && super::super::gs_bloom::on() {
            self.ovl.bloom.begin_field(); // [b15 B M1] this field's chain is skipped only if the native glow is drawn (fixed for the field)
        }
        (self.ovl.on, self.ovl.size, self.ovl.target) = (on, size, None);
        self.ovl.z_reset = false;
        self.ovl.fill = [0; 3];
        self.ovl.routes.reset();
        self.ovl.cover_box = None;
        self.lean_field(on);
        self.ovl.glow.2.clear(); // [b75 GL] a field without a shrink hands no glow sources
        self.front_reset();
    }

    /// gs.rs `draw`: true = the prim is a flash over the whole screen, taken into the field's fill (gs_fill.rs).
    pub(super) fn screen_fill(&mut self, ty: u32, at: u64, vs: &[super::Vtx; 3]) -> bool {
        use super::super::gs_fill;
        if !(3..=6).contains(&ty) || !gs_fill::on() || !self.cur.ovl || !self.cur.ozfx {
            return false;
        }
        let c = ((at >> 9) & 1) as usize;
        let r = gs_fill::Regs { alpha: self.r[0x42 + c], test: self.r[0x47 + c], frame: self.r[0x4c + c], offset: self.r[0x18 + c] };
        let Some(add) = gs_fill::of(ty, at, vs, &r, self.ovl.clip, |z| super::super::layer_tris::depth_with(z, super::super::layer_tris::z_offset())) else { return false };
        for (s, a) in self.ovl.fill.iter_mut().zip(add) {
            *s = (*s + a).min(510); // in halves (gs_fill.rs `of`)
        }
        true
    }

    /// This field's flash over the whole screen as a 0..=1 colour (`ovl_pipe::Frame::fill`).
    pub fn overlay_fill(&self) -> [f32; 3] {
        self.ovl.fill.map(|v| v as f32 / 510.0)
    }

    /// A new field: the front layer (`gs_front.rs`) starts without moby depth and empty. Last field's picture was read before this
    /// (`overlay_front`, at its present).
    fn front_reset(&mut self) {
        // [b74 ZL] Last field's held Z-only prims are not needed any more (gs_zlazy.rs); the moby plane holds depth only where one
        // of them reached the raster.
        let field = self.ovl.layers.field_no;
        let mz = self.queue.zl_field(|| field);
        let used = self.ovl.front.as_ref().is_some_and(|f| f.used.load(std::sync::atomic::Ordering::Relaxed));
        if !mz && !used {
            self.ovl.mz_dirty = false;
            return;
        }
        self.finish();
        let t = std::time::Instant::now();
        if let Some(f) = &self.ovl.front {
            // SAFETY: the raster is finished: no worker holds the planes.
            unsafe {
                if mz {
                    f.clear_mz();
                }
                if used {
                    f.clear_layer();
                }
            }
        }
        if crate::gsfull::gstime::on() {
            crate::gsfull::gstime::add(crate::gsfull::gstime::CLEAR, t.elapsed().as_nanos() as u64);
        }
        self.ovl.mz_dirty = false;
    }

    /// The segment fed next is (not) a Z-only moby run (`gs_front::ZONLY`).
    pub fn set_zonly(&mut self, zonly: bool) {
        if zonly != self.ovl.zonly {
            self.ctx_dirty = true;
        }
        self.ovl.zonly = zonly;
    }

    /// The segment fed next is (not) a cover segment (`gs_cover.rs`).
    pub fn set_cover(&mut self, cover: bool) {
        if cover != self.ovl.cover {
            self.ctx_dirty = true;
        }
        self.ovl.cover = cover;
        if cover {
            self.ovl.layer = false;
        }
    }

    /// make_ctx of a cover segment: a prim into the overlay's buffer becomes a colour-only draw over the effect pixels at or behind
    /// it (`Ctx::ocover`); without an overlay picture there is nothing to cover and the prim is not drawn (gs.rs `draw`).
    fn cover_ctx(&mut self, cx: &mut Ctx, fbp: u32, fpsm: u32) {
        if fpsm > 1 || self.ovl.target.map(|o| o.0) != Some(fbp) || self.ovl.t.is_empty() || self.ovl.z.is_empty() {
            return;
        }
        (cx.ovl, cx.ocover, cx.zwrite, cx.date) = (true, true, false, false);
        (cx.oz, cx.ozfx, cx.ot) = (self.ovl.z.as_mut_ptr() as usize, true, self.ovl.t.as_mut_ptr() as usize);
    }

    /// The box a cover prim is drawn in: its own box cut to the effect prims queued before it (None: none there).
    pub(super) fn cover_box(&self, bb: [i16; 4]) -> Option<[i16; 4]> {
        super::super::gs_cover::meet(self.ovl.cover_box, bb)
    }

    /// An effect prim with box `bb` was queued into the overlay.
    pub(super) fn cover_note(&mut self, bb: [i16; 4]) {
        self.ovl.cover_box = Some(super::super::gs_cover::join(self.ovl.cover_box, bb));
    }

    /// make_ctx of a Z-only moby run: a prim that writes depth into the shown picture's buffer becomes a draw into the front layer's
    /// moby plane (depth test against that plane, no colour, no texture: a cut-out moby counts whole); any other prim is not drawn
    /// (`Ctx::ozonly` stays false, gs.rs `draw`). Alpha test NEVER writes depth only with AFAIL ZB_ONLY.
    fn zonly_ctx(&mut self, cx: &mut Ctx, fbw: u32) {
        fn zonly_atest() -> bool {
            static V: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
            *V.get_or_init(|| std::env::var("RAC_ZONLY_ATEST").map_or(true, |v| v.trim() != "0"))
        }
        let never = cx.ate && cx.atst == 0 && cx.afail != 2;
        if !cx.zwrite || never || cx.fpsm > 1 || fbw * 64 < self.ovl.size.0 {
            return;
        }
        let f = self.ovl.front.get_or_insert_with(Front::new);
        (cx.ozonly, cx.ofr) = (true, &**f as *const Front as usize);
        // The overlay's depth plane, once there is an overlay picture: a moby over a pixel drawn before it (`gs_front::sink`).
        cx.oz = if self.ovl.target.is_some() && !self.ovl.z.is_empty() { self.ovl.z.as_mut_ptr() as usize } else { 0 };
        // [b15 D3] A cut-out moby (alpha test ON, not ALWAYS, failing pixels keep no z: AFAIL KEEP / FB_ONLY / RGB_ONLY) writes z only
        // where its texel passes the test, as on the PS2: the plane keeps tme / tfx / tcc / lodsel / ate and `shade` samples [C: R&C3
        // Veldin, the robot's TEST 0x5360b = ATE GEQUAL AREF 0x60 AFAIL RGB_ONLY; counted whole, its cut-out parts capped the effects
        // the PS2 drew in front of them, runs d15_pix3 / d15_pix3g]. Find-out switch RAC_ZONLY_ATEST=0: the whole moby, as before.
        let cut = cx.ate && cx.atst != 1 && cx.afail != 2 && zonly_atest() && !self.ovl.lean.again;
        if !cut {
            (cx.tme, cx.ate, cx.lodsel) = (false, false, false);
        }
        (cx.fge, cx.abe, cx.date, cx.need_dst, cx.ovl) = (false, false, false, false, false);
        cx.fbmsk = 0;
    }

    /// [b75 GL] This field's overlay glow sources (`GsOvl::glow`) for a w x h overlay picture, or an empty Vec (none, another size).
    pub fn take_overlay_glow(&mut self, w: u32, h: u32) -> Vec<u8> {
        let (gw, gh, px) = std::mem::take(&mut self.ovl.glow);
        if gw == w && gh == h && px.len() == (w * h * 4) as usize { px } else { Vec::new() }
    }

    /// The front layer's picture of this field (`gs_front.rs`; w x h as `crtc::present_overlay`'s), None when no effect pixel
    /// landed in it.
    pub fn overlay_front(&mut self, w: u32, h: u32) -> Option<FrontPic> {
        self.queue.zl_settle(); // [b74 ZL] (settled by `overlay_depth` already: nothing held)
        let (fbp, fbw) = self.ovl.target?;
        if !self.ovl.front.as_ref()?.used.load(std::sync::atomic::Ordering::Relaxed) {
            return None;
        }
        self.finish();
        let c = crate::gsfull::layer_tris::z_offset();
        let f = self.ovl.front.as_ref()?;
        // SAFETY: the raster is finished.
        Some(unsafe { f.picture(fbp, fbw, w, h, |z| crate::gsfull::layer_tris::depth_with(z, c)) })
    }

    /// A frozen-screen menu field starts (its first upload into the grabbed area, `trx_start`): the GS depth planes still hold the last
    /// world that was drawn here (the live fields skip the world programs, so nothing refreshed them), and the menu's own 3D (the vendor's
    /// weapon model) would be depth-tested against that stale world: parts of it vanish. Cleared, once per field, behind the raster.
    /// Also before the first world layer the overlay draws in a field (gs.rs `draw`): the same stale world hid it.
    pub(in crate::gsfull) fn menu_z_reset(&mut self) {
        if !self.ovl.on || self.ovl.z_reset {
            return;
        }
        self.ovl.z_reset = true;
        let t0 = super::layers::fx_log().then(std::time::Instant::now);
        self.finish();
        self.zplanes.iter_mut().for_each(|p| p.fill(0));
        if let Some(t0) = t0 {
            let ms = t0.elapsed().as_secs_f64() * 1e3;
            eprintln!("zreset field {}: {} depth planes cleared, {ms:.3} ms with the raster finish", self.ovl.layers.field_no, self.zplanes.len());
        }
    }

    /// The grabbed-backdrop area of the fields fed next (None: off): the IMAGE uploads that land in it are dropped (grab.rs).
    pub(crate) fn omitted_restore(&mut self, omitted: bool) {
        self.ovl.omitted_restore = omitted;
    }

    pub fn set_grab(&mut self, grab: Option<Grab>) {
        self.ovl.grab = grab;
    }

    /// The segment fed next is an effect program's (its overlay pixels are depth-tested against the native picture).
    pub fn set_fx(&mut self, fx: bool) {
        if fx != self.ovl.fx {
            self.ctx_dirty = true;
        }
        self.ovl.fx = fx;
    }

    /// [b46 fix round] The qwords fed next are (not) a flight field's cosmos (`GsOvl::space`).
    pub fn set_space(&mut self, space: bool) {
        if space != self.ovl.space {
            self.ctx_dirty = true;
        }
        self.ovl.space = space;
    }

    /// The HUD of the overlay fields fed next is drawn by the GPU capture at the window's resolution (gscap/rc2.rs): this GS then
    /// draws only the effect programs' and the world layers' overlay pixels (nothing is drawn twice).
    pub fn set_hud_skip(&mut self, on: bool) {
        self.ovl.skip_hud = on;
    }

    /// The overlay's depth for the w x h shown rectangle: per pixel the view depth (metres) of the effect that coloured it most
    /// (`ovl_vote.rs`; one depth per pixel), 0 where the HUD drew or nothing did (always in front). GS Z = 2^24 Q - C with Q = 1 / (32 depth) for
    /// every R&C2 VU1 program [C: level 1 field 2700 vertices of programs 2-11, RAC2_ZQLOG: C = 480], so depth = 524288 / (Z + C); C is per
    /// level (480 / 142.76 / 96: `layer_tris::z_offset_of`).
    pub fn overlay_depth(&mut self, w: u32, h: u32) -> Vec<f32> {
        // [b74 ZL] The held Z-only prims near an older field's vote are drawn now, the rest is not read (gs_zlazy.rs).
        self.queue.zl_settle();
        self.finish();
        let mut out = vec![0f32; (w * h) as usize];
        if self.ovl.z.is_empty() {
            return out;
        }
        let c = crate::gsfull::layer_tris::z_offset();
        let depth = |z: u32| crate::gsfull::layer_tris::depth_with(z, c);
        // Only a translucent effect can need the flash edge repair.
        // Pulling an opaque surface up to the nearest model within two
        // texels paints a stepped border of the surface over solid ground.
        // The coverage test at the model's own pixel remains unchanged.
        let can_lift = |i: usize, mz: u32| {
            mz == 0 && self.ovl.t.get(i).copied() != Some(0)
                && !super::super::ovl_vote::masked_light(self.ovl.z[PLANE+i])
        };
        // [b16 D4] This field's moby depth (front layer on, a Z-only moby drawn: R&C3 only; read before the next field's `front_reset`).
        let mz = self.ovl.front.as_ref().filter(|_| self.ovl.mz_dirty).map(|f| f.p.mz as *const u32);
        // [b17 D] Rows holding any moby pixel (the search of `read_depth` runs only within `gs_front::AROUND` rows of one).
        // [b18 R1, review 17 A n1 / n2] AROUND past the picture as `moby_around` (`gs_front::moby_rows`); both planes reused.
        let (sw, sh) = (w.min(1024) as usize, h.min(1024) as usize);
        let (mut rows, mut rm) = (std::mem::take(&mut self.ovl.mrows), std::mem::take(&mut self.ovl.mrm));
        rows.clear();
        rm.clear();
        // SAFETY: `finish` above: no raster job holds the plane; sw, sh <= 1024.
        if let Some(p) = mz {
            unsafe { super::super::gs_front::moby_rows(p, sw, sh, &mut rows) };
        }
        let near_rows = |y: usize| {
            let a = super::super::gs_front::AROUND;
            rows[y.saturating_sub(a)..(y + a + 1).min(rows.len())].iter().any(|&r| r)
        };
        // [b17 D2] The moby search in two passes (`gs_front::row_max_into` / `around_from`; same answer as `moby_around`).
        let rh = super::super::gs_front::reach(sh);
        if let Some(p) = mz {
            // SAFETY: as `rows`.
            unsafe { super::super::gs_front::row_max_into(p, sw, rh, |y| rows[y], &mut rm) };
        }
        // [b17 D] RAC_FRONTPIX: what this read sees and decides at the named pixels (a find-out probe; `gs_front::frontpix`).
        let probe = super::super::gs_front::frontpix();
        if !probe.is_empty() {
            let n = super::super::gs_front::FRONTPIX_N.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            for &(x, y0, y1) in probe.iter().filter(|p| p.0 < 1024) {
                for y in y0..=y1.min(1023) {
                    let i = (y * 1024 + x) as usize;
                    let (zv, t) = (self.ovl.z.get(i).copied().unwrap_or(0), self.ovl.t.get(i).copied().unwrap_or(255));
                    // SAFETY: `finish` above; x, y < 1024.
                    let (mzp, m) = mz.map_or((0, 0), |p| unsafe { (*p.add(i), super::super::gs_front::moby_around(p, x as usize, y as usize)) });
                    let lift = can_lift(i, mzp);
                    let d = super::super::gs_front::read_depth(zv, mzp, if lift { m } else { 0 }, &depth);
                    eprintln!("FRONTPIX ovl n{n} {x},{y} zv {zv} t {t} mz {mzp} m {m} front {} -> {d} (d4 {}, own {})", mz.is_some(), super::super::gs_front::front_depth(zv, mzp, &depth), depth(zv));
                }
            }
        }
        // [b159 G1-4] Bands of rows on the raster workers, idle since `finish`; the planes are only read here.
        let mz = mz.map(|p| p as usize);
        let read = |y: usize, row: &mut [f32]| {
            if y >= 1024 {
                return;
            }
            let near = mz.is_some() && near_rows(y);
            for (x, px) in row.iter_mut().enumerate().take(1024) {
                let i = y * 1024 + x;
                let z = self.ovl.z[i];
                if z == super::super::ovl_vote::SPACE {
                    *px = super::super::ovl_vote::SPACE_M; // [b46] the flight's cosmos: under the whole scene
                } else if z != 0 && z != u32::MAX {
                    *px = match mz {
                        // [b16 D4] A pixel over the moby (a world-layer pixel the PS2 drew over it, `gs_raster::front_of`) is tested in
                        // front of the native moby, as the front layer's (`gs_front::front_depth`). Applied here, not stored in the
                        // vote: a moby drawn later in the field between the pixel's Z and that floor still sinks it (`gs_front::sink`)
                        // [review 15 A m2].
                        // [b17 D] A pixel BESIDE the PS2's moby (none under it, one around it) is tested in front of that moby
                        // (`gs_front::read_depth`; replaces b16 D5's near plane).
                        // SAFETY: `finish` above: no raster job holds the plane; `i` < PLANE.
                        Some(p) => unsafe {
                            let mzp = *(p as *const u32).add(i);
                            // A projected mask light must stay on the surface beside a model.
                            // Quick 40 at (251,300) has no model at the pixel. Promoting the
                            // 8.02 m light to 7.04 m from a neighbour put a blue rim at the feet.
                            // Still honour direct coverage and the ordinary flash edge repair.
                            let lift = can_lift(i, mzp);
                            let m = if lift && near { super::super::gs_front::around_from(&rm, sw, rh, x, y) } else { 0 };
                            super::super::gs_front::read_depth(z, mzp, m, &depth)
                        },
                        None => depth(z),
                    };
                }
            }
        };
        self.queue.rows(&mut out, w as usize, read);
        (self.ovl.mrows, self.ovl.mrm) = (rows, rm);
        out
    }

    /// [R3] gs.rs `draw` with `gs_dim::on()`: a prim as the shown buffer sees it (the copy into it, a fade drawn straight into it).
    pub(super) fn dim_note(&mut self, ty: u32, at: u64, vs: &[super::Vtx; 3]) {
        let c = ((at >> 9) & 1) as usize;
        let frame = self.r[0x4c + c];
        if !(3..=6).contains(&ty) || (frame >> 24) & 0x3f > 1 || ((frame >> 16) & 0x3f) as u32 * 64 < self.ovl.size.0 {
            return;
        }
        let ofy = (self.r[0x18 + c] >> 32 & 0xffff) as i32;
        let v = &vs[..if ty == 6 { 2 } else { 3 }];
        let span = |f: fn(&super::Vtx) -> u16, o: i32| {
            let (lo, hi) = v.iter().fold((i32::MAX, i32::MIN), |(lo, hi), p| (lo.min(f(p) as i32), hi.max(f(p) as i32)));
            ((hi - o) >> 4) - ((lo - o) >> 4)
        };
        let h = self.ovl.size.1 as i32;
        let d = super::super::gs_dim::Draw {
            textured: at & 0x10 != 0,
            blend: at & 0x40 != 0,
            alpha: self.r[0x42 + c],
            tbp: (self.r[0x06 + c] & 0x3fff) as u32,
            fbp: (frame & 0x1ff) as u32 * 32,
            tall: span(|p| p.y, ofy) >= h * 3 / 4, // any width: the copy comes as 16 sprites 32 pixels wide
            rgba: v[v.len() - 1].rgba,
        };
        let target = self.ovl.target.map(|t| t.0).or(self.ovl.last);
        self.ovl.dim.note(&d, target);
    }

    /// [R3] The field's overlay picture was read (`ovl_pipe`): held and darkened as the PS2's shown buffer is (gs_dim.rs).
    pub fn overlay_dim(&mut self, size: (&mut u32, &mut u32), rgba: &mut Vec<u8>, depth: &mut Vec<f32>, no_world: &mut bool) {
        if super::super::gs_dim::on() {
            self.ovl.dim.present(size, rgba, depth, no_world, self.ovl.target.map(|t| t.0));
        }
    }

    /// The buffer (FBP blocks, FBW) the HUD went into this field (None: no HUD draw).
    pub fn overlay_target(&self) -> Option<(u32, u32)> {
        self.ovl.target
    }

    /// The cleared part of the overlay buffer (w, h); outside it the buffer holds other data, not HUD.
    pub fn overlay_clip(&self) -> (u32, u32) {
        self.ovl.clip
    }

    /// Clears the shown rectangle (FBP blocks, FBW, DBX, DBY, w, h) to black (rgb only: the top byte is the game's data, R&C2 keeps
    /// T8H texture indices there [C: Boldan, RAC2_OVLLOG + RAC2_TEXDUMP]), fully see-through (plane `t` 255).
    /// [R3] With the mask plane (gs_mask.rs) the top byte of a draw buffer (not FBP 0 [I]: the Boldan buffer) becomes 0x80, the frame
    /// alpha the game's alpha floor leaves on the world: R&C3's own glow chain takes every frame pixel with an alpha above 0x80 as
    /// a light source, and the byte left from an earlier field (0xdf) made it blur the whole overlay and add it back (TEX0
    /// 0x6200137a0, ALPHA 0x8000000068): the Shock Blaster's shots flashed white for a field [C: Veldin, state l1_2640_w, runs
    /// v3py_n0 / v3py_g0, RAC_GSPIX 256,250: 0xdf6b89d5 + texel (255, 249, 220) natively, texel 0 on the PS2].
    fn overlay_clear(&mut self, (fbp, fbw, x0, y0, w, h): (u32, u32, u32, u32, u32, u32)) {
        let (lo, hi) = span(0, fbp, fbw, x0, y0, w, h);
        self.flush(lo, hi);
        self.finish();
        if self.ovl.t.is_empty() {
            self.ovl.t = vec![255; PLANE];
            self.ovl.tb = vec![0; PLANE];
        }
        if self.ovl.m.is_empty() && super::super::gs_mask::on() {
            self.ovl.m = vec![0; PLANE];
        }
        if self.ovl.sub.is_empty() && super::super::gs_mask::on() {
            self.ovl.sub = vec![0; PLANE];
        }
        if w > 0 && h > 0 && x0 < 1024 && y0 < 1024 {
            let c = |v: u32| v.min(1023) as i16;
            self.queue.zl_cleared([c(x0), c(y0), c(x0 + w - 1), c(y0 + h - 1)]); // [b74 ZL] the votes there are gone
        }
        let floor = !self.ovl.m.is_empty() && fbp != 0;
        self.overlay_clear_plane((fbp, fbw, x0, y0, w, h), floor);
    }

    /// The overlay picture's alpha (`crtc::present_overlay`): rgba holds the w x h HUD buffer read from (0, 0); each pixel's alpha
    /// becomes 255 - its see-through byte (plane `t`; 255 = see-through outside the plane or before the first overlay field).
    pub fn overlay_cover(&self, rgba: &mut [u8], w: u32) {
        for (i, p) in rgba.chunks_exact_mut(4).enumerate() {
            let (x, y) = (i as u32 % w.max(1), i as u32 / w.max(1));
            let t = if x < 1024 && y < 1024 { self.ovl.t.get((y * 1024 + x) as usize).copied().unwrap_or(255) } else { 255 };
            p[3] = 255 - t;
        }
    }

    /// [b86 X] The boost plane of the w x h overlay picture (`overlay_cover`'s pixels; `ovl_pipe::Frame::boost`): per pixel the share of
    /// the native picture above the whole one, halved ([b87 R1] 255 = 3 x, 128 = 2 x), or an empty Vec when no pixel has any (the usual
    /// field: nothing to send).
    pub fn overlay_boost(&mut self, w: u32, h: u32) -> Vec<u8> {
        self.finish();
        let (cw, ch) = (w.min(1024) as usize, h.min(1024) as usize);
        if super::super::gs_raster::boost_log() {
            self.boost_report(cw, ch);
        }
        if self.ovl.tb.is_empty() || !(0..ch).any(|y| self.ovl.tb[y * 1024..y * 1024 + cw].iter().any(|&b| b != 0)) {
            return Vec::new();
        }
        let mut out = vec![0u8; (w * h) as usize];
        for y in 0..ch {
            out[y * w as usize..y * w as usize + cw].copy_from_slice(&self.ovl.tb[y * 1024..y * 1024 + cw]);
        }
        out
    }

    /// [b14 S] The subtract plane of the w x h overlay picture as RGBA8 (alpha 255): per pixel what the overlay takes OFF the picture under
    /// it (`ovl_pipe::Frame::sub`), or an empty Vec when no pixel has any (the usual field; always empty outside R&C3).
    pub fn overlay_sub(&mut self, w: u32, h: u32) -> Vec<u8> {
        self.finish();
        let (cw, ch) = (w.min(1024) as usize, h.min(1024) as usize);
        if self.ovl.sub.is_empty() || !(0..ch).any(|y| self.ovl.sub[y * 1024..y * 1024 + cw].iter().any(|&b| b & 0xff_ffff != 0)) {
            return Vec::new();
        }
        let mut out = vec![0u8; (w * h) as usize * 4];
        for y in 0..ch {
            for x in 0..cw {
                let b = self.ovl.sub[y * 1024 + x];
                let o = (y * w as usize + x) * 4;
                out[o..o + 4].copy_from_slice(&[b as u8, (b >> 8) as u8, (b >> 16) as u8, 255]);
            }
        }
        out
    }

    /// [b88 X] `RAC2_BOOSTLOG=1`: this field's brightening pixels (`gs_raster::BOOST_N`, then cleared) and the boost plane in the
    /// picture's area (bytes > 0, > 127, largest) on stderr.
    #[cold]
    fn boost_report(&self, cw: usize, ch: usize) {
        use std::sync::atomic::Ordering::Relaxed;
        let n = super::super::gs_raster::BOOST_N.each_ref().map(|a| a.swap(0, Relaxed));
        let (mut nz, mut hi, mut mx) = (0usize, 0usize, 0u8);
        if !self.ovl.tb.is_empty() {
            for y in 0..ch {
                for &b in &self.ovl.tb[y * 1024..y * 1024 + cw] {
                    nz += (b != 0) as usize;
                    hi += (b > 127) as usize;
                    mx = mx.max(b);
                }
            }
        }
        eprintln!("boostlog gs: px {} t>255 {} no-plane {} fbmsk {} tmax {} | plane {cw}x{ch} alloc {} nz {nz} >127 {hi} max {mx} target {:?}", n[0], n[1], n[2], n[3], n[4], !self.ovl.tb.is_empty(), self.ovl.target);
    }

    /// make_ctx in an overlay field: the first HUD draw picks (and clears) the overlay buffer; draws into it get Ctx::ovl.
    pub(super) fn overlay_ctx(&mut self, cx: &mut Ctx, fbp: u32, fbw: u32, fpsm: u32, sc: u64) {
        if self.ovl.zonly {
            return self.zonly_ctx(cx, fbw);
        }
        if self.ovl.cover {
            return self.cover_ctx(cx, fbp, fpsm);
        }
        let hud = self.hud || self.ovl.layer;
        // A buffer narrower than the shown picture is never the HUD buffer: R&C3's bloom chain works in 256 / 128 / 64 pixel wide
        // buffers and, on the levels with no other draw after the 3D (the Qwark vid-comics, levels 32 / 33), its first downscale was
        // taken for the target: a black 256 x 256 overlay over the whole window [C: runs a2_32, p32_32: "picture (256x256)"].
        let hud = hud && crate::gsfull::zlayer::hud_buffer(fbw, fpsm, self.ovl.size.0);
        if hud && self.ovl.target.is_none() {
            self.ovl.target = Some((fbp, fbw));
            // Only the drawing area (SCISSOR): the game keeps CLUTs right after its 512 x 448 HUD buffer, which a clear of
            // the 512-line shown size wiped [C: Aranos FBP 0x1e00, Ratchet's T8H CLUTs at CBP 0x2c00..0x2cac; Ratchet
            // black in the window].
            let (w, h) = self.ovl.size;
            let (w, h) = (w.min(((sc >> 16) & 0x7ff) as u32 + 1), h.min(((sc >> 48) & 0x7ff) as u32 + 1));
            self.ovl.clip = (w, h);
            if std::env::var_os("RAC2_OVLLOG").is_some() {
                eprintln!("overlay: fbp {fbp:#x} fbw {fbw} shown {:?} scissor {sc:#x} clear {w}x{h}", self.ovl.size);
            }
            self.overlay_clear((fbp, fbw, 0, 0, w, h));
        }
        cx.ovl = hud && self.ovl.target.map(|o| o.0) == Some(fbp);
        if cx.ovl {
            if self.ovl.z.is_empty() {
                self.ovl.z = vec![0; 2 * PLANE];
            }
            (cx.oz, cx.ozfx) = (self.ovl.z.as_mut_ptr() as usize, self.ovl.fx || self.ovl.layer || self.ovl.space);
            cx.ozfar = self.ovl.space;
            // The clear above allocated the see-through plane (the target is always cleared before its first draw).
            cx.ot = if self.ovl.t.is_empty() { 0 } else { self.ovl.t.as_mut_ptr() as usize };
            cx.otb = if self.ovl.tb.is_empty() { 0 } else { self.ovl.tb.as_mut_ptr() as usize };
            cx.osub = if self.ovl.sub.is_empty() { 0 } else { self.ovl.sub.as_mut_ptr() as usize };
            cx.om = if self.ovl.m.is_empty() { 0 } else { self.ovl.m.as_mut_ptr() as usize };
            // An effect pixel in front of this field's moby depth goes to the front layer (gs_front.rs).
            // [R3] A world layer the EE sends itself gets only the depth cap behind a nearer moby (`Ctx::ocap`): the comm monitor's
            // screen is such a layer, z-tested by the PS2 against the bezel moby around it; without the cap the window's head start
            // put the screen's edges over the native bezel [C: R&C3 level 20, runs l20px1n / l20h1n: TEX0 0x620013be0, TEST 0x70000].
            if self.ovl.mz_dirty && (self.ovl.fx || self.ovl.layer) && !self.ovl.space && cx.ot != 0 {
                cx.ofr = self.ovl.front.as_ref().map_or(0, |f| &**f as *const Front as usize);
                cx.ocap = self.ovl.layer;
            }
            // [R3] A see-through HUD pixel moves the effect under it into the front layer first (`gs_raster.rs hud_over_fx`).
            if !cx.ozfx && cx.ot != 0 && super::super::gs_front::on() {
                cx.oev = &**self.ovl.front.get_or_insert_with(Front::new) as *const Front as usize;
            }
        }
    }

    /// Debug inventory (RAC2_OVLKIND=1): every distinct kind of prim that reaches the overlay is logged once (`kind` fx = an effect
    /// program's, layer = a world layer the EE sends itself, hud; GIF path, VU1 program, prim type, TEST, ALPHA, TEX0, first vertex).
    pub(super) fn kind_log(&self, ty: u32, at: u64, v0: (u16, u16, u32)) {
        static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if !*ON.get_or_init(|| std::env::var_os("RAC2_OVLKIND").is_some()) {
            return;
        }
        static SEEN: std::sync::Mutex<Vec<(u8, u8, u8, u32, u64, u64, u64)>> = std::sync::Mutex::new(Vec::new());
        let c = ((at >> 9) & 1) as usize;
        let kind = if self.ovl.layer { 2 } else if self.ovl.fx { 1 } else { 0 };
        // The texture slot changes every field for an animated one: key on the TEX0 without its base pointer.
        let key = (kind, self.path, self.prog, ty, self.r[0x47 + c], self.r[0x42 + c], self.r[0x06 + c] & !0x3fff);
        let Ok(mut seen) = SEEN.lock() else { return };
        if seen.contains(&key) {
            return;
        }
        seen.push(key);
        let name = ["hud", "fx", "layer"][kind as usize];
        eprintln!("ovlkind {name} path {} prog {} ty {ty} test {:#x} alpha {:#x} tex0 {:#x} at {at:#x} v0 ({},{}) z {}", self.path, self.prog, key.4, key.5, self.r[0x06 + c], v0.0 / 16, v0.1 / 16, v0.2);
    }

    /// draw in an overlay field: true = skip this prim. A world layer (`world_layer`) is drawn into the overlay as an effect;
    /// the rest of what is drawn before the HUD (the sky, the world clears) is not needed.
    pub(super) fn overlay_draw(&mut self, at: u64) -> bool {
        let layer = self.world_layer(at);
        if layer != self.ovl.layer {
            self.ovl.layer = layer;
            self.ctx_dirty = true;
        }
        if layer {
            self.bloom_read(at); // [b15 B m1] a world layer that samples a chain buffer makes it real
        }
        if super::super::gs_bloom::who_on() {
            self.bloom_who(at);
        }
        !layer && (self.overlay_skip(at) || self.bloom_skip(at))
    }

    /// [b15 B m1] A draw that does not pass `bloom_skip` but samples a chain buffer (gs_bloom.rs `Bloom::read`).
    fn bloom_read(&mut self, at: u64) {
        if super::super::gs_bloom::on() {
            let c = ((at >> 9) & 1) as usize;
            self.ovl.bloom.read(super::super::gs_bloom::Draw { at, frame: self.r[0x4c + c], tex0: self.r[0x06 + c], alpha: self.r[0x42 + c], test: self.r[0x47 + c] });
        }
    }

    /// [b14 S3] A draw of R&C3's retail bloom chain while the native glow replaces it (gs_bloom.rs).
    fn bloom_skip(&mut self, at: u64) -> bool {
        if !super::super::gs_bloom::on() {
            return false;
        }
        let c = ((at >> 9) & 1) as usize;
        let d = super::super::gs_bloom::Draw { at, frame: self.r[0x4c + c], tex0: self.r[0x06 + c], alpha: self.r[0x42 + c], test: self.r[0x47 + c] };
        let w = self.ovl.size.0;
        // [b17 G, RV15 A m1] an overlay effect pixel above 0x80 in the draw buffer keeps this field's chain (its PS2 halo); the queue is
        // rasterized once per field, only in a field whose chain would be skipped, before the scan.
        // [b18 R1, review 17 A M2] Only the area the overlay cleared this field (`clip` = SCISSOR within the shown size: 512 x 448; the
        // shown size's last 64 rows hold CLUTs). A shrink source that is not this field's overlay buffer holds no overlay pixel (the
        // overlay draws only into its target, cleared before its first draw) [I]: not hot.
        let (target, clip) = (self.ovl.target, self.ovl.clip);
        let (queue, vram, rstats) = (&mut self.queue, &self.vram, &mut self.rstats);
        let tiles = self.ovl.bloom.take_tiles(); // (the look reads them while `skip_with` holds the Bloom)
        let limit = self.ovl.bloom.layer_limit();
        // [b75 GL] With the pack's overlay glow (gs_bloom.rs `ovl_glow`) the look takes the sources for the native glow instead and the
        // chain is skipped (never hot).
        let (glow, tplane) = (&mut self.ovl.glow, &self.ovl.t);
        let skip = self.ovl.bloom.skip_with(d, w, |tbp, tbw, psm| {
            if target.map(|t| t.0) != Some(tbp) {
                return false;
            }
            let t = std::time::Instant::now();
            *rstats = queue.sync();
            let sync_us = t.elapsed().as_micros();
            if super::super::gs_bloom::ovl_glow() && psm == 0 {
                let px = super::super::gs_bloom::glow_sources(vram, (tbp, tbw), clip, tplane);
                if super::super::gs_bloom::log_on() {
                    eprintln!("bloomskip: overlay glow sources {} px, sync {sync_us} us, look {} us", px.chunks_exact(4).filter(|p| p[3] != 0).count(), t.elapsed().as_micros() - sync_us);
                }
                let (cw, ch) = (clip.0.min(tbw * 64).min(1024), clip.1.min(1024));
                *glow = (cw, ch, px);
                return false;
            }
            let hot = shrink_look(vram, target, clip, (tbp, tbw, psm), &tiles, limit);
            if super::super::gs_bloom::log_on() {
                // [b19 B, review 18 A m5] the wait for the queued raster at the look, and the look itself
                eprintln!("bloomskip: look: sync {sync_us} us, look {} us, hot {hot}", t.elapsed().as_micros() - sync_us);
            }
            hot
        });
        self.ovl.bloom.put_tiles(tiles);
        skip
    }

    /// [b19 B] A world layer's prim `vs` (type `ty`) was drawn into the overlay: its pixel box goes to the bloom look
    /// (`gs_bloom::Bloom::layer_box`), so a layer's own alpha above 0x80 (Clank's lamp and eye) never makes the field hot.
    pub(super) fn bloom_layer(&mut self, ty: u32, at: u64, vs: &[super::Vtx; 3]) {
        if !super::super::gs_bloom::on() || !self.ovl.bloom.wants_layers() {
            return;
        }
        let c = ((at >> 9) & 1) as usize;
        // [b20 F2, review 19 A m1] Only a prim that lands in this field's overlay target marks tiles (as `overlay_ctx` sets `cx.ovl`):
        // a layer drawn into another buffer leaves no pixel the look reads.
        let frame = self.r[0x4c + c];
        let fpsm = ((frame >> 24) & 0x3f) as u32;
        if fpsm > 1 || self.ovl.target.map(|t| t.0) != Some((frame & 0x1ff) as u32 * 32) {
            return;
        }
        let xy = self.r[0x18 + c];
        let (ofx, ofy) = ((xy & 0xffff) as i32, (xy >> 32 & 0xffff) as i32);
        if let Some(b) = layer_px_box(ty, (ofx, ofy), vs, self.r[0x40 + c]) {
            self.ovl.bloom.layer_box(b);
        }
    }

    /// [b19 B] `RAC_BLOOMLOG=2` (find-out, slow: one raster sync per draw): until this field's shrink, which drawn prim first put a
    /// pixel with alpha above 0x80 into the overlay target (`bloomwho:` stderr lines; fields 2..6 and every 50th, or `RAC_BLOOMWHO=a-b`).
    fn bloom_who(&mut self, at: u64) {
        let f = self.ovl.bloom.field();
        let Some((tbp, tbw)) = self.ovl.target.filter(|_| super::super::gs_bloom::who_field(f) && self.ovl.bloom.hot().is_none()) else {
            self.ovl.who = (0, String::new());
            return;
        };
        self.rstats = self.queue.sync();
        let (w, h) = self.ovl.clip;
        let st = super::super::gs_bloom::hot_stats(&self.vram, tbp, tbw, w, h);
        if st.0 > self.ovl.who.0 {
            eprintln!("bloomwho: field {f} +{} px after [{}]: {} px, box {:?}, max alpha {:#x}, first rgba {:08x}", st.0 - self.ovl.who.0, self.ovl.who.1, st.0, st.1, st.2, st.3);
        }
        self.ovl.who.0 = st.0;
        {
            let c = ((at >> 9) & 1) as usize;
            let kind = if self.ovl.layer { "layer" } else if self.ovl.fx { "fx" } else if self.hud { "hud" } else { "world" };
            self.ovl.who.1 = format!("{kind} path {} prog {} at {at:#x} frame {:#x} test {:#x} alpha {:#x} tex0 {:#x} zonly {} cover {}", self.path, self.prog, self.r[0x4c + c], self.r[0x47 + c], self.r[0x42 + c], self.r[0x06 + c], self.ovl.zonly, self.ovl.cover);
        }
    }

    /// One of the game's own world layers that the native picture does not draw (`zlayer::is_world_layer`, shared with the GPU
    /// capture): a prim that the EE sends itself (not a VU1 program's output: VIF DIRECT or GIF), tests depth against the world
    /// drawn before it (ZTE, ZTST GEQUAL / GREATER) and draws a colour of its own, also in the HUD part of the field (the lamp
    /// glows come after the last PATH1 segment). Level 6's lit tower windows: white quads (TEST 0x5360b, ALPHA 0x44, TEX0
    /// 0x800646a59930728c) laid over the tie bodies by VIF DIRECT, still drawn with every VU1 program skipped [C: level 6 field
    /// 3000, emulated picture; RAC_GSPIX 174,107]. Not the shadow passes (alpha test NEVER, sampling the frame they draw into [C:
    /// same field, RAC_GSPIX 335,425]) or a draw with RGB masked off: as overlay pixels they came out as black blobs.
    fn world_layer(&self, at: u64) -> bool {
        let c = ((at >> 9) & 1) as usize;
        // [b46 U5c] not a dst-alpha pass (glass platform heat haze: black box in the plane; zlayer.rs is_layer_draw)
        crate::gsfull::zlayer::is_layer_draw(self.path, at, self.r[0x47 + c], self.r[0x06 + c], self.r[0x4c + c], self.r[0x42 + c])
    }

    /// What is drawn into the shown buffer before the HUD is not needed, and a HUD-part draw that samples the HUD buffer
    /// itself is a screen effect over the 3D picture (Aranos: a full-screen sprite reading FBP 0x1e00), which the native
    /// picture does not have yet [P].
    fn overlay_skip(&self, at: u64) -> bool {
        let c = ((at >> 9) & 1) as usize;
        if self.ovl.omitted_restore && self.hud && self.path == 2 && !self.ovl.fx
            && super::super::grab::display_strip(at, self.r[0x4c+c], self.r[6+c], self.r[0x42+c]) {
            return true;
        }
        if self.hud && crate::gsfull::zlayer::is_depth_repack(at, self.r[0x4c + c], self.r[6 + c], self.r[0x4e + c]) {
            return true;
        }
        if let Some(fb) = self.ovl.last.filter(|_| !self.hud) {
            if (self.r[0x4c + c] & 0x1ff) as u32 * 32 == fb {
                return true;
            }
        }
        if self.hud && crate::gsfull::zlayer::is_dst_alpha_pass(at, self.r[0x42 + c]) {
            // The hover-board flame's alpha mask / frame-copy blend: black boxes in the plane (zlayer.rs). With the mask plane a
            // mask pass and a black colour pass are drawn from the frame's true alpha (gs_mask.rs: R&C3's screen wipe), a blend of
            return self.ovl.m.is_empty() || crate::gsfull::zlayer::is_frame_copy_blend(at, self.r[0x42 + c], self.r[0x06 + c]); // a frame copy never
        }
        if self.hud && crate::gsfull::zlayer::is_frame_filter(at, self.r[0x42 + c]) {
            return true; // [b50 V5] the Visibomb view's subtractive screen filter: opaque black over the native view (zlayer.rs)
        }
        self.hud && at & 0x10 != 0 && (self.r[0x06 + c] & 0x3fff) as u32 == (self.r[0x4c + c] & 0x1ff) as u32 * 32
    }
}

#[cfg(test)]
mod tests {
    use super::super::VRAM_SIZE;
    use super::*;

    #[test]
    fn projected_light_keeps_its_depth_beside_a_model_but_flashes_still_cover_the_edge() {
        use crate::gsfull::{gs_front::Front, layer_tris, ovl_vote};
        let mut g = Gs::new(vec![0u8; VRAM_SIZE], 0);
        g.ovl.z = vec![0; 2 * PLANE];
        let (x, y) = (251usize, 300usize);
        let i = y * 1024 + x;
        // The two otherwise identical pixels straddle a one-pixel model.
        // These are the measured depths from VR quick 40.
        let f = Front::new();
        // SAFETY: private front plane, no raster jobs, offset below PLANE.
        unsafe { *f.p.mz.add(i+1) = 69806; }
        g.ovl.front = Some(f);
        g.ovl.mz_dirty = true;
        for (index, light) in [(i,true),(i+2,false)] {
            let (z,w) = ovl_vote::overlay_vote(0,0,64885,140,light);
            g.ovl.z[index] = z;
            g.ovl.z[PLANE+index] = w;
        }
        let view = g.overlay_depth(512,448);
        let d = layer_tris::depth_with(64885,layer_tris::z_offset());
        assert_eq!(view[y*512+x],d);
        assert!(view[y*512+x+2] < d);
    }

    #[test]
    fn opaque_water_behind_ground_is_not_lifted_to_a_neighbour() {
        use crate::gsfull::{gs_front::Front, layer_tris};
        let mut g = Gs::new(vec![0u8; VRAM_SIZE], 0);
        g.ovl.z = vec![0; 2 * PLANE];
        g.ovl.t = vec![255; PLANE];
        // q200 saved camera. First pile at (134,235), 9.18 m.
        // The opaque water is one metre below it, 11.94 m along the view.
        let (x, y) = (134usize, 235usize);
        let i = y * 1024 + x;
        let f = Front::new();
        // SAFETY: private model plane, no jobs, i < PLANE.
        unsafe { *f.p.mz.add(i) = 56661; }
        g.ovl.front = Some(f);
        g.ovl.mz_dirty = true;
        g.ovl.t[i-1] = 0;
        g.ovl.z[i-1] = 43430;
        g.ovl.z[i+1] = 43430;
        let view = g.overlay_depth(512, 448);
        let d = layer_tris::depth_with(43430, layer_tris::z_offset());
        assert_eq!(view[y * 512 + x - 1], d);
        assert!(view[y * 512 + x + 1] < d, "additive effects retain edge coverage");
    }

    /// Review B3/4 R5: the depth buffer holds two planes, so a cleared row >= 1024 used to pass `get_mut` and index the weight plane
    /// out of range (a garbage CRTC / SCISSOR height). Rows below 1024 are cleared in both planes, the rest is left alone, no panic.
    #[test]
    fn overlay_clear_stays_inside_the_planes_for_tall_rectangles() {
        let mut g = Gs::new(vec![0u8; VRAM_SIZE], 0);
        g.ovl.z = vec![7; 2 * PLANE];
        g.overlay_clear((0, 16, 0, 1020, 16, 12));
        let at = |g: &Gs, plane: usize, y: usize, x: usize| g.ovl.z[plane + y * 1024 + x];
        for y in 1020..1024 {
            assert_eq!((at(&g, 0, y, 3), at(&g, PLANE, y, 3)), (0, 0), "row {y} is cleared in both planes");
        }
        assert_eq!((at(&g, 0, 1019, 3), at(&g, PLANE, 1019, 3)), (7, 7), "the row above the rectangle is kept");
        assert_eq!((at(&g, 0, 0, 3), at(&g, PLANE, 0, 3)), (7, 7), "row 1024 did not wrap onto row 0");
        // An overlay buffer that was never allocated is no error either.
        let mut g = Gs::new(vec![0u8; VRAM_SIZE], 0);
        g.overlay_clear((0, 16, 0, 1020, 16, 12));
        assert!(g.ovl.z.is_empty());
    }

    /// Batch 38 (Boldan: teal Ratchet + ship after the travel): the game keeps T8H texture indices in the top byte of a frame buffer
    /// that one overlay field used as its HUD buffer (FBP 0, 512 x 512). The clear blacks only rgb, keeps that byte, and the see-through
    /// state (255) lives in the plane that `overlay_cover` reads.
    #[test]
    fn overlay_clear_keeps_the_games_top_byte() {
        let mut g = Gs::new(vec![0u8; VRAM_SIZE], 0);
        let l = luts();
        for (x, y) in [(0, 0), (37, 5), (511, 447)] {
            let a = a32(l, 0, 8, x, y);
            g.vram[a..a + 4].copy_from_slice(&0x5a12_3456u32.to_le_bytes());
        }
        g.overlay_clear((0, 8, 0, 0, 512, 448));
        for (x, y) in [(0, 0), (37, 5), (511, 447)] {
            let a = a32(l, 0, 8, x, y);
            assert_eq!(u32::from_le_bytes(g.vram[a..a + 4].try_into().unwrap()), 0x5a00_0000, "({x},{y}): rgb black, T8H index kept");
        }
        let mut rgba = vec![9u8; 4 * 4];
        g.overlay_cover(&mut rgba, 2);
        assert!(rgba.chunks_exact(4).all(|p| p[3] == 0), "a cleared pixel is fully see-through");
        g.ovl.t[1024 + 1] = 64;
        g.overlay_cover(&mut rgba, 2);
        assert_eq!((rgba[3], rgba[15]), (0, 191), "alpha = 255 - the plane's byte at (x, y)");
        // No overlay field yet: everything shows the native picture.
        let g = Gs::new(vec![0u8; VRAM_SIZE], 0);
        let mut rgba = vec![9u8; 8];
        g.overlay_cover(&mut rgba, 2);
        assert_eq!((rgba[3], rgba[7]), (0, 0));
    }

    /// [R3] With the mask plane a draw buffer's top byte is the world's frame alpha after the clear; FBP 0 keeps the game's byte.
    #[test]
    fn overlay_clear_floors_the_alpha_of_a_draw_buffer_with_the_mask_plane() {
        let mut g = Gs::new(vec![0u8; VRAM_SIZE], 0);
        g.ovl.m = vec![0; PLANE];
        let l = luts();
        for fbp in [0, 0x1e00] {
            let a = a32(l, fbp, 8, 37, 5);
            g.vram[a..a + 4].copy_from_slice(&0xdf12_3456u32.to_le_bytes());
            g.overlay_clear((fbp, 8, 0, 0, 512, 448));
            let want = if fbp == 0 { 0xdf00_0000 } else { 0x8000_0000 };
            assert_eq!(u32::from_le_bytes(g.vram[a..a + 4].try_into().unwrap()), want, "FBP {fbp:#x}");
        }
    }

    /// [b86 X] The boost plane: cleared with the see-through plane, empty when no pixel of the picture has a share above the whole
    /// native picture (nothing sent), else the w x h bytes; a share outside the picture does not count.
    #[test]
    fn overlay_boost_is_empty_unless_a_pixel_of_the_picture_is_brightened() {
        let mut g = Gs::new(vec![0u8; VRAM_SIZE], 0);
        assert!(g.overlay_boost(2, 2).is_empty(), "no overlay field yet");
        g.ovl.t = vec![255; PLANE];
        g.ovl.tb = vec![7; PLANE];
        g.overlay_clear((0, 8, 0, 0, 512, 448));
        assert!(g.overlay_boost(512, 448).is_empty(), "cleared");
        g.ovl.tb[5 * 1024 + 600] = 9;
        assert!(g.overlay_boost(512, 448).is_empty(), "outside the picture");
        g.ovl.tb[1024 + 1] = 245;
        let b = g.overlay_boost(2, 2);
        assert_eq!(b, vec![0, 0, 0, 245]);
    }

    /// [b19 B, review 18 A m4] The wiring of the shrink's look: only this field's overlay target counts (another source: not hot), only
    /// its cleared area `clip` (512 x 448, not the 512-line shown size), not the tiles a world layer drew into (Clank's lamp: calm) unless
    /// they hold more than `LAYER_PX` (a flash over Clank: hot), and
    /// a source the scan cannot read is hot (the chain is drawn).
    #[test]
    fn the_shrink_look_reads_the_target_inside_the_clip() {
        let mut vram = vec![0u8; VRAM_SIZE];
        let (tbp, tbw, clip) = (0x1e00, 8, (512, 448));
        let target = Some((tbp, tbw));
        let l = luts();
        let look = |vram: &[u8], target, clip, src, tiles: &[u64]| shrink_look(vram, target, clip, src, tiles, crate::gsfull::gs_bloom::LAYER_PX);
        assert!(!look(&vram, target, clip, (tbp, tbw, 0), &[]), "all alpha 0: calm");
        vram[a32(l, tbp, tbw, 300, 460) + 3] = 0xc0; // below row 448: CLUT rows, not the overlay's
        assert!(!look(&vram, target, clip, (tbp, tbw, 0), &[]), "outside the clip: calm");
        assert!(look(&vram, target, (512, 512), (tbp, tbw, 0), &[]), "(the same byte inside a 512-row clip counts)");
        // Clank's lamp: a world layer's pixels in its own tiles (tile column 257 / 8 = 32, tile row 294 / 8 = 36).
        vram[a32(l, tbp, tbw, 257, 294) + 3] = 0xba;
        let mut tiles = vec![0u64; 37];
        tiles[36] = 1 << 32;
        assert!(!look(&vram, target, clip, (tbp, tbw, 0), &tiles), "a layer's own lamp: calm");
        assert!(look(&vram, target, clip, (tbp, tbw, 0), &[]), "(the same lamp counts without its tile)");
        // A flash over Clank: more than LAYER_PX hot pixels, all inside the layers' tiles (rows 288..295, the whole tile row 36).
        tiles[36] = u64::MAX;
        let n = crate::gsfull::gs_bloom::LAYER_PX;
        for i in 0..n - 1 {
            vram[a32(l, tbp, tbw, i % 256, 288 + i / 256) + 3] = 0xe0;
        }
        assert!(!look(&vram, target, clip, (tbp, tbw, 0), &tiles), "LAYER_PX in all inside the tiles: calm");
        // [b20 F2, review 19 A m2] right after a hot field the lower limit holds: the same count stays hot.
        let low = crate::gsfull::gs_bloom::LAYER_PX_LOW;
        assert!(shrink_look(&vram, target, clip, (tbp, tbw, 0), &tiles, low), "after a hot field: LAYER_PX_LOW holds it hot");
        vram[a32(l, tbp, tbw, 300, 290) + 3] = 0xe0;
        assert!(look(&vram, target, clip, (tbp, tbw, 0), &tiles), "one more: the flash is hot");
        for i in 0..n {
            vram[a32(l, tbp, tbw, i % 256, 288 + i / 256) + 3] = 0;
        }
        vram[a32(l, tbp, tbw, 300, 290) + 3] = 0;
        tiles[36] = 1 << 32;
        vram[a32(l, tbp, tbw, 100, 200) + 3] = 0x81;
        assert!(look(&vram, target, clip, (tbp, tbw, 0), &tiles), "an effect pixel elsewhere: hot");
        assert!(!look(&vram, Some((0x2000, 8)), clip, (tbp, tbw, 0), &[]), "not this field's overlay target: not hot");
        assert!(!look(&vram, None, clip, (tbp, tbw, 0), &[]), "no target yet: not hot");
        assert!(look(&vram, Some((0x1e10, 8)), clip, (0x1e10, tbw, 0), &[]), "a source the scan cannot read (not page aligned): hot");
        assert!(look(&vram, target, clip, (tbp, tbw, 2), &[]), "a 16-bit source: hot (drawn)");
    }

    /// [b20 F2, review 19 A m1 / n1] A layer prim's box: inclusive, a sprite's far corner exclusive, clipped to SCISSOR.
    #[test]
    fn a_layer_box_is_inclusive_and_inside_the_scissor() {
        let v = |x: u16, y: u16| crate::gsfull::gs::Vtx { x, y, ..Default::default() };
        let of = (0x8000 - 256 * 16, 0x8000 - 224 * 16);
        let (ox, oy) = (of.0 as u16, of.1 as u16);
        let full = 511u64 << 16 | 447u64 << 48;
        // A sprite from pixel (8, 16) to (16, 24): pixels 8..15 x 16..23, ending on a tile border without the next tile.
        let s = [v(ox + 8 * 16, oy + 16 * 16), v(ox + 16 * 16, oy + 24 * 16), v(0, 0)];
        assert_eq!(layer_px_box(6, of, &s, full), Some((8, 16, 15, 23)));
        // A triangle's box takes its last pixel.
        let t = [v(ox + 8 * 16, oy + 16 * 16), v(ox + 16 * 16, oy + 16 * 16), v(ox + 8 * 16 + 8, oy + 24 * 16)];
        assert_eq!(layer_px_box(3, of, &t, full), Some((8, 16, 16, 24)));
        // SCISSOR (10, 20)..(12, 22) cuts it; one outside it gives nothing.
        let sc = 10u64 | 12u64 << 16 | 20u64 << 32 | 22u64 << 48;
        assert_eq!(layer_px_box(3, of, &t, sc), Some((10, 20, 12, 22)));
        let away = 100u64 | 120u64 << 16 | 20u64 << 32 | 22u64 << 48;
        assert_eq!(layer_px_box(3, of, &t, away), None);
    }
}

include!("overlay_pixels.rs");
