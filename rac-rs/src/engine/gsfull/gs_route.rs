//! Dependencies of draws split between the native world and the GS overlay.
//! A model token alone says nothing about visible geometry. Record bounds
//! only after clipping, in submission order, on the GS thread.
use super::super::overlay::{models_keep_layers, CLEAR_FX, MODEL_FX};
use super::super::texreq;
use super::{bbox, Gs, Vtx};

#[derive(Default)]
pub(super) struct Routes {
    // One bit per 16x16 tile in the 1024x1024 GS raster. Empty until the
    // first main-target model primitive. Never read or wait for GS pixels.
    rows: Vec<u64>,
    targets: Vec<(u32, u32)>,
    pub(super) field: u64,
	pub(super) packet32: u64,
	pub(super) draw32: u64,
    blocked: &'static str,
    models: u32,
    overlap: u32,
    feedback: u32,
    retained: u32,
}

fn tiles([x0, y0, x1, y1]: [i16; 4]) -> (std::ops::RangeInclusive<usize>, u64) {
    let cols = (u64::MAX << (x0 >> 4)) & (u64::MAX >> (63 - (x1 >> 4)));
    ((y0 as usize >> 4)..=(y1 as usize >> 4), cols)
}

fn trace() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("RAC_LAYER_TRACE").is_ok_and(|s| s.trim() == "1"))
}

impl Routes {
    pub(super) fn reset(&mut self) {
        self.rows.clear();
        self.targets.clear();
        self.models = 0;
        self.overlap = 0;
        self.feedback = 0;
        self.retained = 0;
    }

    pub(super) fn report(&self, native: usize) {
        if super::layers::fx_log() {
            eprintln!("layerroute field {} view={} native_tris={native} gs_models={} gs_overlap={} gs_target_reads={} gs_retained={}",
                self.field, self.blocked, self.models, self.overlap, self.feedback, self.retained);
        }
    }
}

impl Gs {
    pub(in crate::gsfull) fn begin_layer_routes(&mut self, field: u64, frozen: bool, standalone: bool, camera: bool) {
        let r = &mut self.ovl.routes;
        r.field = field;
		r.packet32 = 0;
		r.draw32 = 0;
        r.blocked = if frozen { "frozen" } else if standalone { "standalone" } else if !camera { "no-camera" } else { "world" };
    }

    #[inline]
    pub(super) fn model_segment(&self) -> bool {
        self.path == 1 && matches!(self.prog, MODEL_FX | CLEAR_FX)
    }

    pub(super) fn note_model_draw(&mut self, bb: [i16; 4]) {
        if self.prog == CLEAR_FX {
            // The synthetic clear is already queued before the model. A
            // later menu_z_reset would erase that model's new depth.
            if self.cur.ovl && self.cur.zwrite && self.cur.zte {
                self.ovl.z_reset = true;
            }
            return;
        }
        if self.cur.zte && self.cur.ztst == 0 {
            return;
        }
        let colour = self.cur.fbmsk & 0x00ff_ffff != 0x00ff_ffff;
        if !colour && !(self.cur.zte && self.cur.zwrite) {
            return;
        }
        self.ovl.routes.models += 1;
        if trace() {
            eprintln!("layerroute field {} gs=model target={:#x} main={} box={bb:?}", self.ovl.routes.field, self.cur.fbp, self.cur.ovl);
        }
        if !models_keep_layers() {
            return;
        }
        if self.cur.ovl {
            let (rows, cols) = tiles(bb);
            let map = &mut self.ovl.routes.rows;
            map.resize(64, 0);
            for row in &mut map[rows] {
                *row |= cols;
            }
        } else if colour {
            // An offscreen model is a producer, independent of screen XY.
            // Retain consumers of this framebuffer even with a native bezel.
            let (lo, hi) = self.fb_span(((self.cur.at >> 9) & 1) as usize);
            let targets = &mut self.ovl.routes.targets;
            for span in texreq::in_vram(lo, hi) {
                if span.0 < span.1 && !targets.contains(&span) {
                    targets.push(span);
                }
            }
        }
    }

    pub(super) fn dependency(&mut self, ty: u32, vs: &[Vtx; 3]) -> Option<&'static str> {
        let r = &mut self.ovl.routes;
        if !self.cur.ovl {
            return Some("offscreen");
        }
        if !r.targets.is_empty() && self.cur_tex.is_some_and(|(lo, hi)| r.targets.iter().any(|&(a, b)| lo < b && a < hi)) {
            r.feedback += 1;
            return Some("model-texture");
        }
        if !r.rows.is_empty() {
            let (rows, cols) = tiles(bbox(&self.cur, ty, vs)?);
            if r.rows[rows].iter().any(|row| row & cols != 0) {
                r.overlap += 1;
                return Some("model-overlap");
            }
        }
        None
    }

    /// False leaves the original primitive on the normal GS submission path.
    pub(super) fn retain_draw(&mut self, ty: u32, why: &str) -> bool {
        let r = &mut self.ovl.routes;
        r.retained += 1;
        if trace() {
            eprintln!("layerroute field {} view={} gs={why} path={} prog={} type={ty} tex={:#x} test={:#x} alpha={:#x}",
                r.field, r.blocked, self.path, self.prog, self.cur.tex0, self.cur.test, self.cur.alpha);
        }
        false
    }
}
