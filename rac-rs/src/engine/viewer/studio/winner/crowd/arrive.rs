//! Decide IDs and rejection in the original face order. Keep only the
//! source corner and page during that walk. Once all requests have succeeded
//! the final point records can be gathered in parallel, before apron and coat.
use super::{EXTRA_V, Live, TintRun, colour, ids::Ids, known::Chart};
use rayon::prelude::*;

type Vertex = [f32; 16];
type Face = (u32, [u32; 3]);
const TAGGED: u32 = 1 << 31;

pub(super) fn enabled() -> bool { crate::devtune::f32("cast_arrive", 0.) > 0.5 }

pub(super) struct Plan<'a> {
    base: &'a [Vertex],
    order: Vec<(u32, u32)>,
    labelled: bool,
    tail: usize,
    tint: f32,
}

impl<'a> Plan<'a> {
    pub(super) fn new(a: &Live<'_>, chart: Chart, base: &'a [Vertex], typed: bool) -> Option<Self> {
        // Only prepared, validated points arrive here. The top bit in a
        // temporary source ID records the double-height companion UV.
        if !enabled() || base.len() >= TAGGED as usize { return None; }
        let suit = a.costume_crc != 0;
        let tail = if !typed { usize::MAX }
            else if suit && a.tint.is_some() { 0 }
            else { a.class.colour_start };
        Some(Self {
            base, order: Vec::with_capacity(base.len()), labelled: suit || chart.figure,
            tail, tint: colour(a.tint),
        })
    }

    pub(super) fn emit(
        &mut self, faces: &[Face], style: u32, page: u32,
        ids: &mut Ids, indices: &mut Vec<u32>, patches: &mut Vec<TintRun>,
    ) -> Result<(), &'static str> {
        let tagged = crate::viewer::studio::body_page::tagged(style);
        let verify = self.labelled && !tagged;
        let flag = if tagged { TAGGED } else { 0 };
        for &(_, face) in faces {
            let mut tri = [0; 3];
            for (dst, ix) in tri.iter_mut().zip(face) {
                let i = ix as usize;
                if i >= self.base.len() { return Err("face index"); }
                let next = self.order.len() as u32;
                if let Some(id) = ids.intern(ix, page, next) {
                    *dst = id;
                    continue;
                }
                if self.order.len() >= EXTRA_V { return Err("vertex capacity"); }
                if verify && self.base[i][3] as u32 != style { return Err("mixed costume triangle"); }
                if i >= self.tail {
                    if !self.tint.is_finite() { return Err("nonfinite vertex or UV"); }
                    if let Some(run) = patches.last_mut().filter(|p| p.offset + p.len == next) {
                        run.len += 1;
                    } else {
                        patches.push(TintRun { offset: next, len: 1 });
                    }
                }
                self.order.push((ix | flag, page));
                *dst = next;
            }
            indices.extend_from_slice(&tri);
        }
        Ok(())
    }

    pub(super) fn finish(self, vertices: &mut Vec<Vertex>) {
        let _span = crate::viewer::profile::span("cast_gather");
        let Self { base, order, tail, tint, .. } = self;
        let point = |&(code, page): &(u32, u32)| {
            let i = (code & !TAGGED) as usize;
            let mut v = base[i];
            v[3] = page as f32;
            if code & TAGGED != 0 { v[9] *= 2.; }
            if i >= tail { v[7] = tint; }
            v
        };
        // Indexed collect writes every destination once in first-use order.
        if order.len() >= 8192 {
            order.par_iter().with_min_len(4096).map(point).collect_into_vec(vertices);
        } else {
            vertices.extend(order.iter().map(point));
        }
    }
}
