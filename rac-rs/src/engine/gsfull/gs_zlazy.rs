//! [b74 ZL] Lazy raster of the front layer's Z-only moby runs (`gs_front.rs`). In an overlay field with the front layer on (R&C3)
//! every moby the native picture draws runs again on this GS as Z-only prims, only to write the game's moby depth (plane `mz`) and to
//! sink the effect votes behind it (`gs_front::sink`). On Aquatos that is ~1 M pixels and ~15 k prims per field against ~18 effect
//! prims of ~18 k pixels [C: runs b74P2_gst8_a / b, RAC_GSTIME class 0x8044 fl 0x38]: almost all of that depth is never read.
//!
//! The moby depth is read only by an effect pixel (`gs_raster::front_of`, ctx `ofr`), by `Gs::overlay_depth` at a voted pixel and the
//! `gs_front::AROUND` pixels around it, and by `Front::picture` at a front-layer pixel; a Z-only prim changes nothing else than `mz`
//! and the real votes under it. So the Z-only prims are HELD here in stream order (`Queue::hold`) and drawn only in the 32 x 32
//! cells a later prim that reads the depth or writes / reads votes touches (its box + AROUND), just before that prim (`new_rects`):
//! a cell is drawn whole (a box cut to whole cells is a set of whole raster tiles), once, with every held prim in stream order, so
//! each of its pixels ends as in the serial order. A field without such prims draws nothing of them.
//!
//! A cell counts as drawn from the first such prim on, also with nothing held: a Z-only prim that comes later is drawn there at
//! once (it sinks that prim's votes, in stream order) and held for its other cells. Everything is released at once (and nothing
//! more is held in the field) where the order could show otherwise: a held texture written (upload, copy, a prim's frame rows) while
//! a held run is not commutative (`Lazy::comm`; else only the runs reading the written blocks are drawn, `Queue::zl_write`), a
//! serial-kind prim, a real vote left from an older field under a prim that sinks (`stale`), more than `MAX_SCANS` new releases.
//! [b75 ZL2] Before that, a write over held textures SAVES them (`Queue::zl_save`, `Pre::TexSave`: the moby textures stream through
//! the same VRAM, so nearly every held run met a later upload): the run stays held and reads the copy (`Ctx::tsave`); a Z-only prim
//! writes no VRAM, so it has no frame rows and is never serial-kind (Veldin). A held paletted prim keeps its CLUT through a saved
//! copy (`Pre::ClutSave` / `ClutSet` in gs_queue.rs). At the present (`Queue::zl_settle`) the rest is dropped unless an older vote
//! lies within AROUND of it. OPT-IN since build 74 (no gain yet): `RAC_ZLAZY=1` (also off under the `RAC_FRONTPIX` probe, which reads any pixel).
use super::gs_raster::{Ctx, Prim};

/// Cell side in pixels: a multiple of the raster tile (`gs_raster::TS`), so a box cut to whole cells is a set of whole tiles.
pub(super) const CS: i32 = 32;
const CN: usize = 1024 / CS as usize;
const _: () = assert!(CS % super::gs_raster::TS == 0 && CN == 32);
/// New releases per field before everything is released at once (each one scans the held prims).
pub(super) const MAX_SCANS: u32 = 64;
/// [b75 ZL2] Texture saves per field (`Queue::zl_save`; the ring in gs_queue.rs holds more than twice this) and blocks per save.
pub(super) const MAX_TSAVES: u32 = 96;
pub(super) const MAX_TBLK: u32 = 1024;

/// Why everything was released at once (log counters).
pub(super) const R_UPLOAD: usize = 0;
pub(super) const R_DIRECT: usize = 1;
pub(super) const R_COPY: usize = 2;
pub(super) const R_FRAME: usize = 3;
pub(super) const R_SERIAL: usize = 4;
pub(super) const R_STALE: usize = 5;
pub(super) const R_SCANS: usize = 6;
pub(super) const R_OFF: usize = 7;
const NR: usize = 8;
const R_NAMES: [&str; NR] = ["upload", "direct", "copy", "frame", "serial", "stale", "scans", "off"];

pub fn on() -> bool {
    static V: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *V.get_or_init(|| std::env::var("RAC_ZLAZY").map_or(false, |v| v.trim() == "1") && super::gs_front::frontpix().is_empty())
}

/// [b75 ZL2] Held runs whose texture is overwritten keep being held with a saved copy of it (`Queue::zl_save`); `RAC_ZLAZY_TSAVE=0`:
/// they are drawn at the write as in build 74.
pub fn tsave_on() -> bool {
    static V: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *V.get_or_init(|| std::env::var("RAC_ZLAZY_TSAVE").map_or(true, |v| v.trim() != "0"))
}

pub(super) fn logging() -> bool {
    log_every() != 0
}

fn log_every() -> u64 {
    static V: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *V.get_or_init(|| std::env::var("RAC_ZLAZY_LOG").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(0))
}

/// One context of held prims: the ctx as the queue would have stored it, its texture blocks and its saved CLUT (paletted only).
pub(super) struct Run {
    pub ctx: Ctx,
    pub tex: Option<(u32, u32)>,
    pub slot: Option<u32>,
    pub cg: u64,
    /// Its first prim in `Lazy::prims` (a run's prims follow each other); drawn already in every cell not drawn (`Queue::zl_write`).
    pub start: u32,
    pub gone: bool,
}

#[derive(Default)]
struct Stats {
    fields: u64,
    held: u64,
    pushed: u64,
    cells: u64,
    scans: u64,
    dropped: u64,
    all: [u64; NR],
    part: [u64; NR],
    tsaves: u64,
    tblocks: u64,
    tmiss: [u64; NR],
    /// What `frame_rows` would call the held prims by their moby frame: tiles, format, wide, feedback (log only).
    kind: [u64; 4],
}

#[derive(Default)]
pub(super) struct Lazy {
    /// Nothing more is held this field (everything was released at once, or the present settled it).
    pub stop: bool,
    pub runs: Vec<Run>,
    /// The held prims in stream order (`Prim::ctx` = index into `runs`).
    pub prims: Vec<Prim>,
    /// The front end changed its context (`Queue::new_ctx`): the next held prim starts a run.
    pub new_run: bool,
    /// Cells drawn this field (row y: bit x).
    done: [u32; CN],
    /// The union of the held prims' boxes, of their texture blocks.
    held_box: Option<[i16; 4]>,
    tex_any: Option<(u32, u32)>,
    /// The union of the boxes of the vote-writing prims since the vote plane was last cleared over it (all fields), and the part
    /// of it from before this field (`stale`: real votes a Z-only prim of this field may meet in the serial order).
    votes: Option<[i16; 4]>,
    pub stale: Option<[i16; 4]>,
    pub scans: u32,
    /// CLUT save slots used this field, and (CLUT generation, slot) of the last save.
    slots: u32,
    pub saved: Option<(u64, u32)>,
    /// A Z-only prim went to the raster this field (the moby plane needs its clear).
    pub mz_written: bool,
    /// Every held run is commutative (z test GEQUAL / GREATER, no destination alpha test, one z format): see `Queue::zl_write`.
    pub comm: bool,
    zmask: Option<u32>,
    /// [b75 ZL2] Texture saves this field.
    tsaves: u32,
    st: Stats,
}

/// Do two inclusive boxes meet?
pub(super) fn meets(a: Option<[i16; 4]>, b: [i16; 4]) -> bool {
    a.is_some_and(|a| a[0] <= b[2] && b[0] <= a[2] && a[1] <= b[3] && b[1] <= a[3])
}

/// The part of box `a` inside `b` (None: they do not meet).
pub(super) fn cut(a: [i16; 4], b: [i16; 4]) -> Option<[i16; 4]> {
    let m = [a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])];
    (m[0] <= m[2] && m[1] <= m[3]).then_some(m)
}

/// Box `b` grown by `m` pixels on every side, inside the 1024 x 1024 plane.
pub(super) fn grow(b: [i16; 4], m: i16) -> [i16; 4] {
    [(b[0] - m).max(0), (b[1] - m).max(0), (b[2] + m).min(1023), (b[3] + m).min(1023)]
}

fn join(a: Option<[i16; 4]>, b: [i16; 4]) -> [i16; 4] {
    super::gs_cover::join(a, b)
}

/// Cell range (inclusive) of a box.
fn cells(b: [i16; 4]) -> (usize, usize, usize, usize) {
    let c = |v: i16| (v.clamp(0, 1023) as i32 / CS) as usize;
    (c(b[0]), c(b[1]), c(b[2]), c(b[3]))
}

impl Lazy {
    /// The held prims' cells a box touches hold any cell drawn already.
    pub fn meets_done(&self, b: [i16; 4]) -> bool {
        let (x0, y0, x1, y1) = cells(b);
        let m = (u32::MAX >> (31 - x1)) & !((1u32 << x0) - 1);
        self.done[y0..=y1].iter().any(|&r| r & m != 0)
    }

    /// The cells of box `b` not drawn yet, as boxes (row runs, rows with the same run merged); they count as drawn from now on.
    pub fn new_rects(&mut self, b: [i16; 4]) -> Vec<[i16; 4]> {
        let out = self.rects(b, false);
        let (x0, y0, x1, y1) = cells(b);
        let m = (u32::MAX >> (31 - x1)) & !((1u32 << x0) - 1);
        self.done[y0..=y1].iter_mut().for_each(|r| *r |= m);
        self.st.cells += out.iter().map(|r| ((r[2] - r[0] + 1) as u64 / CS as u64) * ((r[3] - r[1] + 1) as u64 / CS as u64)).sum::<u64>();
        out
    }

    /// The cells of box `b` drawn already, as boxes (a Z-only prim is drawn there at once, in stream order).
    pub fn done_rects(&self, b: [i16; 4]) -> Vec<[i16; 4]> {
        self.rects(b, true)
    }

    /// The cells of box `b` (not) drawn yet, as boxes: row runs, rows with the same run merged.
    pub fn rects(&self, b: [i16; 4], drawn: bool) -> Vec<[i16; 4]> {
        let (x0, y0, x1, y1) = cells(b);
        let m = (u32::MAX >> (31 - x1)) & !((1u32 << x0) - 1);
        let mut out: Vec<[i16; 4]> = Vec::new();
        // (row mask of the open boxes, index in out) for the previous row
        let mut open: Vec<(u32, usize)> = Vec::new();
        for y in y0..=y1 {
            let mut free = m & if drawn { self.done[y] } else { !self.done[y] };
            let mut next = Vec::new();
            while free != 0 {
                let a = free.trailing_zeros();
                let run = (free >> a).trailing_ones();
                let rm = if run == 32 { u32::MAX } else { ((1u32 << run) - 1) << a };
                free &= !rm;
                let px = |c: u32| (c as i32 * CS) as i16;
                let yb = (y as i32 * CS) as i16;
                if let Some(&(_, i)) = open.iter().find(|o| o.0 == rm) {
                    out[i][3] = yb + CS as i16 - 1;
                    next.push((rm, i));
                } else {
                    out.push([px(a), yb, px(a + run) - 1, yb + CS as i16 - 1]);
                    next.push((rm, out.len() - 1));
                }
            }
            open = next;
        }
        out
    }

    /// The not-drawn cells of every held prim (everything is released).
    pub fn all_rects(&mut self) -> Vec<[i16; 4]> {
        self.held_box.map_or(Vec::new(), |b| self.new_rects(b))
    }

    /// A prim of box `b` reading texture blocks `tex` is held.
    pub fn note_held(&mut self, b: [i16; 4], tex: Option<(u32, u32)>) {
        self.held_box = Some(join(self.held_box, b));
        if let Some(t) = tex {
            self.tex_any = Some(self.tex_any.map_or(t, |a| (a.0.min(t.0), a.1.max(t.1))));
        }
        self.st.held += 1;
    }

    /// Does a write of blocks [lo, hi) meet a held prim's texture?
    pub fn tex_meets(&self, (lo, hi): (u32, u32)) -> bool {
        let ov = |t: (u32, u32)| t.0 < hi && lo < t.1;
        !self.prims.is_empty() && self.tex_any.is_some_and(ov) && self.runs.iter().any(|r| !r.gone && r.tex.is_some_and(ov))
    }

    /// A run starts with a ctx that is (not) commutative, of z format mask `zmask`.
    pub fn note_comm(&mut self, ok: bool, zmask: u32) {
        if !ok || self.zmask.is_some_and(|m| m != zmask) {
            self.comm = false;
        }
        self.zmask.get_or_insert(zmask);
    }

    /// The runs marked `gone` by a write `why` were drawn (stats); the texture union of the runs left.
    pub fn note_part(&mut self, why: usize, runs: &[Run]) {
        self.st.part[why] += runs.iter().filter(|r| r.gone).count() as u64;
    }

    pub fn retex(&mut self) {
        self.tex_any = self.runs.iter().filter(|r| !r.gone).filter_map(|r| r.tex).reduce(|a, t| (a.0.min(t.0), a.1.max(t.1)));
    }

    pub fn any_tex(&self) -> bool {
        !self.prims.is_empty() && self.tex_any.is_some()
    }

    pub fn held_box(&self) -> Option<[i16; 4]> {
        self.held_box
    }

    /// A new CLUT save slot of this field.
    pub fn slot(&mut self) -> u32 {
        self.slots += 1;
        self.slots - 1
    }

    /// The held prims were pushed `n` times (cut to cells).
    pub fn note_pushed(&mut self, n: u64) {
        self.st.pushed += n;
    }

    /// Everything is released / dropped: nothing more is held this field.
    pub fn clear_held(&mut self, why: Option<usize>) {
        match why {
            Some(w) => self.st.all[w] += 1,
            None => {
                let n = self.prims.len();
                let end = |k: usize| self.runs.get(k + 1).map_or(n, |r| r.start as usize);
                self.st.dropped += (0..self.runs.len()).filter(|&k| !self.runs[k].gone).map(|k| end(k) - self.runs[k].start as usize).sum::<usize>() as u64;
            }
        }
        self.prims.clear();
        self.runs.clear();
        (self.held_box, self.tex_any, self.stop, self.comm, self.zmask) = (None, None, true, true, None);
    }

    /// [b75 ZL2] Room for `n` more texture saves this field.
    pub fn tsave_room(&self, n: u32) -> bool {
        self.tsaves + n <= MAX_TSAVES
    }

    /// A texture save of `blocks` blocks was queued.
    pub fn note_tsave(&mut self, blocks: u32) {
        self.tsaves += 1;
        self.st.tsaves += 1;
        self.st.tblocks += blocks as u64;
    }

    /// (log) A held prim's frame-rows kind by its moby frame (`gs_queue::frame_rows`: None tiles, Some(0..=2) serial reasons).
    pub fn note_kind(&mut self, k: Option<u8>) {
        self.st.kind[k.map_or(0, |k| k as usize + 1).min(3)] += 1;
    }

    /// A write `why` met held textures that could not be saved (too big, or no room left).
    pub fn note_tsave_miss(&mut self, why: usize) {
        self.st.tmiss[why] += 1;
    }

    pub fn note_scan(&mut self) {
        self.scans += 1;
        self.st.scans += 1;
    }

    /// A prim that writes votes into box `b` was queued.
    pub fn note_votes(&mut self, b: [i16; 4]) {
        self.votes = Some(join(self.votes, b));
    }

    /// The overlay cleared the vote plane over the inclusive box `r` (`Gs::overlay_clear`).
    pub fn cleared(&mut self, r: [i16; 4]) {
        let inside = |a: Option<[i16; 4]>| a.is_some_and(|a| a[0] >= r[0] && a[1] >= r[1] && a[2] <= r[2] && a[3] <= r[3]);
        if inside(self.votes) {
            self.votes = None;
        }
        if inside(self.stale) {
            self.stale = None;
        }
    }

    /// A new field: last field's held prims are not needed (dropped); nothing drawn, every older vote stale.
    pub fn begin_field(&mut self, field_log: impl FnOnce() -> u64) {
        if !self.prims.is_empty() {
            self.clear_held(None);
        }
        let n = log_every();
        if n != 0 {
            self.st.fields += 1;
            if self.st.fields % n == 0 {
                let s = &self.st;
                let f = s.fields as f64;
                let all: Vec<String> = R_NAMES.iter().zip(s.all).filter(|a| a.1 != 0).map(|(n, v)| format!("{n} {v}")).collect();
                let part: Vec<String> = R_NAMES.iter().zip(s.part).filter(|a| a.1 != 0).map(|(n, v)| format!("{n} {:.0}", v as f64 / f)).collect();
                let miss: Vec<String> = R_NAMES.iter().zip(s.tmiss).filter(|a| a.1 != 0).map(|(n, v)| format!("{n} {v}")).collect();
                eprintln!(
                    "ZLAZY f{} per field: held {:.0} pushed {:.0} cells {:.1} scans {:.1} dropped {:.0} tex saves {:.1} ({:.0} blocks) | all-at-once {} | runs drawn by writes {} | saves missed {} | by frame: tiles {} fmt {} wide {} feedback {}",
                    field_log(),
                    s.held as f64 / f,
                    s.pushed as f64 / f,
                    s.cells as f64 / f,
                    s.scans as f64 / f,
                    s.dropped as f64 / f,
                    s.tsaves as f64 / f,
                    s.tblocks as f64 / f,
                    all.join(", "),
                    part.join(", "),
                    miss.join(", "),
                    s.kind[0],
                    s.kind[1],
                    s.kind[2],
                    s.kind[3]
                );
                self.st = Stats::default();
            }
        }
        self.done = [0; CN];
        (self.stop, self.scans, self.slots, self.saved, self.new_run, self.comm, self.zmask, self.tsaves) = (false, 0, 0, None, true, true, None, 0);
        self.stale = self.votes;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_cells_are_released_once_as_merged_boxes() {
        let mut l = Lazy::default();
        // 40..100 x 10..70: cells 1..3 x 0..2 -> one box of whole cells
        assert_eq!(l.new_rects([40, 10, 100, 70]), vec![[32, 0, 127, 95]]);
        assert!(l.meets_done([100, 90, 120, 95]));
        assert!(!l.meets_done([128, 0, 200, 10]));
        // overlapping box: only the new cells (column 4 of rows 0..2, then row 3 cells 1..4)
        assert_eq!(l.new_rects([64, 64, 130, 100]), vec![[128, 64, 159, 95], [64, 96, 159, 127]]);
        assert!(l.new_rects([40, 10, 100, 70]).is_empty());
        assert_eq!(l.done_rects([0, 0, 200, 40]), vec![[32, 0, 127, 63]]);
        assert_eq!(l.done_rects([0, 64, 200, 127]), vec![[32, 64, 159, 95], [64, 96, 159, 127]]);
        // the far corner: the last cell
        assert_eq!(l.new_rects([1023, 1023, 1023, 1023]), vec![[992, 992, 1023, 1023]]);
        // a full row run
        let mut l = Lazy::default();
        assert_eq!(l.new_rects([0, 0, 1023, 31]), vec![[0, 0, 1023, 31]]);
    }

    #[test]
    fn boxes_meet_cut_and_grow_inside_the_plane() {
        assert!(meets(Some([0, 0, 10, 10]), [10, 10, 20, 20]));
        assert!(!meets(Some([0, 0, 10, 10]), [11, 0, 20, 20]));
        assert!(!meets(None, [0, 0, 1, 1]));
        assert_eq!(cut([0, 0, 40, 40], [32, 0, 63, 31]), Some([32, 0, 40, 31]));
        assert_eq!(cut([0, 0, 31, 31], [32, 0, 63, 31]), None);
        assert_eq!(grow([1, 1, 1022, 1022], 2), [0, 0, 1023, 1023]);
    }

    #[test]
    fn a_clear_over_the_votes_forgets_them_and_older_votes_turn_stale() {
        let mut l = Lazy::default();
        l.note_votes([10, 10, 20, 20]);
        l.begin_field(|| 0);
        assert_eq!(l.stale, Some([10, 10, 20, 20]));
        l.cleared([0, 0, 511, 447]);
        assert_eq!((l.votes, l.stale), (None, None));
        l.note_votes([600, 10, 700, 20]);
        l.cleared([0, 0, 511, 447]);
        assert!(l.votes.is_some());
    }
}
