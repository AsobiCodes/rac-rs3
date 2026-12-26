//! [PC] Overlay fields without the work nobody reads (RAC_TUNE ovl_lean, default 0). Child of `gs.rs`.
//!
//! With the front layer on (R&C3) every body the engine draws is drawn again here as depth only (`gs_front::ZONLY`), 9,000 to 15,000
//! triangles a field. That depth has two readers: an effect pixel of the overlay as it is drawn (`gs_raster::front_of`, `sink`) and
//! `Gs::overlay_depth` at a pixel such an effect coloured. The engine draws nearly all effects itself, so most fields have no reader
//!
//! So the runs are left out until the first effect prim lands in the overlay: of a run only the registers are followed, without its
//! triangles. When such a prim comes, the runs left out so far in this field are drawn before it (`lean_catch_up`), in their order, and
//! this field and the next `FULL` draw everything as before. One difference is left, in that first field only: a body with a cut-out
//! texture counts whole there (its texture and palette may be overwritten by then).
//!
//! The same knowledge spares the present: without a visible prim in the overlay its see-through, depth, boost and subtract planes are
//! as the clear left them (`overlay_untouched`).
use super::super::gs_raster::Ctx;
use super::{Gs, Tag, Vtx};

/// Overlay fields drawn in full after one with an effect.
const FULL: u32 = 100;
/// Deferred uploads that may wait at a field's start; more are applied (the triangles left out would have read them).
const PEND: usize = 64;

/// The drawing state a run starts from.
#[derive(Clone)]
struct Regs {
    r: [u64; 0x80],
    tag: Tag,
    rgbaq: ([u8; 4], f32),
    st: (f32, f32),
    packed_q: f32,
    uv: (u16, u16),
    fog: u8,
    vq: [Vtx; 3],
    nvq: usize,
    clut_off: usize,
}

#[derive(Default)]
pub(in crate::gsfull) struct Lean {
    on: bool,
    /// Runs are left out in this field.
    leave: bool,
    /// Fields still to be drawn in full.
    full: u32,
    /// The runs left out so far: qwords of the field, and the state before them.
    held: Vec<(std::ops::Range<usize>, Box<Regs>)>,
    /// `kick` counts vertices but draws nothing.
    pub(super) mute: bool,
    /// The runs left out are being drawn: no transfer, no palette load, bodies whole.
    pub(super) again: bool,
    /// A prim that can show was drawn into the overlay in this field.
    seen: bool,
    /// The rectangle whose planes still are as a clear left them.
    clean: Option<(u32, u32, u32, u32)>,
    /// Log (RAC_TUNE ovl_lean_log=1): fields, fields with an effect, catch-ups, runs caught up, untouched fields.
    n: [u64; 5],
}

/// A prim into the overlay that changes no colour, see-through share or depth vote: RGB masked, and no blend by the frame's alpha
/// (`gs_mask::px` darkens by it whatever the mask says).
fn unseen(cx: &Ctx) -> bool {
    cx.fbmsk & 0xff_ffff == 0xff_ffff && !(cx.abe && cx.bc == 1)
}

/// The register list of a packed tag holds vertices only (colour, texture place, position, fog), one position a round.
fn vertices(regs: u64, nreg: u32) -> bool {
    let d = |j: u32| regs >> (4 * j) & 0xf;
    (0..nreg).all(|j| matches!(d(j), 1..=5 | 0xa | 0xf)) && (0..nreg).filter(|&j| matches!(d(j), 4 | 5)).count() == 1
}

impl Gs {
    /// A new field (`set_overlay`).
    pub(super) fn lean_field(&mut self, overlay: bool) {
        let on = overlay && super::super::gs_front::on() && crate::devtune::f32("ovl_lean", 1.) > 0.5;
        let l = &mut self.ovl.lean;
        (l.mute, l.again) = (false, false);
        l.held.clear();
        if on && l.on && crate::devtune::f32("ovl_lean_log", 0.) > 0.5 {
            l.n[0] += 1;
            l.n[4] += !l.seen as u64;
            if l.n[0] % 50 == 0 {
                eprintln!("ovl_lean: fields {} with an effect {} caught up {} ({} runs) untouched {}", l.n[0], l.n[1], l.n[2], l.n[3], l.n[4]);
            }
        }
        l.on = on;
        l.seen = false;
        if !on {
            l.clean = None;
        }
        l.leave = on && l.full == 0;
        l.full = l.full.saturating_sub(1);
        if on && self.pend.len() > PEND {
            self.flush_all();
        }
    }

    /// The field's qwords, for `lean_catch_up`; None when they go.
    pub fn lean_from(&mut self, qs: Option<&[u128]>) {
        self.ovl.lean_qs = qs.map(|q| (q.as_ptr() as usize, q.len()));
    }

    /// The prim in hand changes nothing that shows (`unseen`).
    pub(super) fn lean_unseen(&self) -> bool {
        self.ovl.lean.on && unseen(&self.cur)
    }

    /// Z-only runs are left out at this point of the field.
    pub fn lean_leaves(&self) -> bool {
        self.ovl.lean.leave
    }

    /// Follows the Z-only run `qs[at]` without drawing it.
    pub fn lean_skip(&mut self, qs: &[u128], at: std::ops::Range<usize>) {
        if at.is_empty() {
            return;
        }
        let regs = self.lean_regs();
        self.ovl.lean.held.push((at.clone(), regs));
        self.ovl.lean.mute = true;
        let qs = &qs[at];
        let mut i = 0;
        while i < qs.len() {
            // A long strip: its last three rounds leave the same registers and the same two vertices behind.
            let t = &mut self.tag;
            if t.nloop > 3 && t.j == 0 && t.flg == 0 && self.r[0] & 7 == 4 && vertices(t.regs, t.nreg) {
                let skip = ((t.nloop - 3) * t.nreg) as usize;
                if i + skip <= qs.len() {
                    t.nloop = 3;
                    i += skip;
                    self.stats.qw_in += skip as u64;
                    continue;
                }
            }
            self.gif(qs[i]);
            i += 1;
        }
        self.ovl.lean.mute = false;
    }

    /// gs.rs `draw`, before a prim goes into the queue: an effect in the overlay reads the bodies' depth, so the runs left out of the
    /// field `qs` are drawn first. True: they were, the prim's context must be made again.
    pub(super) fn lean_reader(&mut self) -> bool {
        if !self.ovl.lean.on || !self.cur.ovl || unseen(&self.cur) {
            return false;
        }
        self.ovl.lean.seen = true;
        self.ovl.lean.clean = None;
        if !self.cur.ozfx {
            return false; // the HUD: in front of everything, whatever the bodies' depth
        }
        let l = &mut self.ovl.lean;
        l.n[1] += (l.full != FULL) as u64;
        l.full = FULL;
        l.leave = false;
        if l.held.is_empty() {
            return false;
        }
        self.lean_catch_up();
        true
    }

    /// The overlay's planes over `rect` are cleared now: are they as an earlier clear left them?
    pub(super) fn lean_clean(&mut self, rect: (u32, u32, u32, u32)) -> bool {
        let l = &mut self.ovl.lean;
        let was = l.clean == Some(rect);
        l.clean = l.on.then_some(rect);
        was && l.on
    }

    fn lean_catch_up(&mut self) {
        let held = std::mem::take(&mut self.ovl.lean.held);
        let Some((qs, len)) = self.ovl.lean_qs else { return };
        // SAFETY: `overlay::raster` sets it to the field it feeds and takes it back before the field goes.
        let qs = unsafe { std::slice::from_raw_parts(qs as *const u128, len) };
        self.ovl.lean.n[2] += 1;
        self.ovl.lean.n[3] += held.len() as u64;
        let now = self.lean_regs();
        let o = &self.ovl;
        let seg = (o.fx, o.layer, o.space, o.zonly, o.cover, self.path, self.prog, self.hud);
        (self.ovl.fx, self.ovl.layer, self.ovl.space, self.ovl.zonly, self.ovl.cover) = (false, false, false, true, false);
        (self.path, self.prog, self.hud) = (1, super::super::gs_front::ZONLY, false);
        self.ovl.lean.again = true;
        for (at, regs) in held {
            self.lean_set(&regs);
            for &q in &qs[at] {
                self.gif(q);
            }
        }
        self.ovl.lean.again = false;
        self.lean_set(&now);
        (self.ovl.fx, self.ovl.layer, self.ovl.space, self.ovl.zonly, self.ovl.cover, self.path, self.prog, self.hud) = seg;
    }

    fn lean_regs(&self) -> Box<Regs> {
        Box::new(Regs {
            r: self.r,
            tag: self.tag,
            rgbaq: self.rgbaq,
            st: self.st,
            packed_q: self.packed_q,
            uv: self.uv,
            fog: self.fog,
            vq: self.vq,
            nvq: self.nvq,
            clut_off: self.clut_off,
        })
    }

    fn lean_set(&mut self, g: &Regs) {
        (self.r, self.tag, self.rgbaq, self.st, self.packed_q) = (g.r, g.tag, g.rgbaq, g.st, g.packed_q);
        (self.uv, self.fog, self.vq, self.nvq, self.clut_off) = (g.uv, g.fog, g.vq, g.nvq, g.clut_off);
        self.ctx_dirty = true;
    }

    /// Nothing that can show was drawn into this field's overlay: see-through 255, depth 0, no boost, nothing taken off.
    pub fn overlay_untouched(&self) -> bool {
        self.ovl.lean.on && !self.ovl.lean.seen
    }
}
