//! Split only the mask-2 broad phase. The overflow BLAS itself, its
//! identity transform and its ordered triangles remain exactly as recorded.
use super::{Chunks, MAX, Span, Trace, cluster, kept};
use super::super::IDENTITY;

type Bounds = [f32; 8];
type Cursor = (usize, usize);
const GROUPS: usize = 16;
const _: () = assert!(kept::FORMER - 1 + GROUPS <= MAX);

#[derive(Default)]
pub(super) struct Subsets {
    enabled: bool,
    committed: bool,
    frame: u32,
    log: bool,
    ends: Vec<Cursor>,
}

impl Chunks {
    // Both the ordinary and parallel scenery paths start in begin_clear.
    // The pending ranges are separate from the previous BLAS and box caches.
    pub(in crate::viewer::studio::trace) fn begin_subsets(&mut self) {
        let mode = crate::devtune::f32("ray_subsets", 0.);
        let s = &mut self.subsets;
        s.ends.clear();
        s.committed = false;
        s.enabled = mode > 0.5 && self.local && kept::capacity() == kept::FORMER;
        s.frame = s.frame.wrapping_add(1);
        s.log = mode >= 1.5 && (s.frame <= 4 || s.frame % 120 == 0);
    }
}

impl Subsets {
    // Trace::append closes each accepted body here, including a cache hit.
    // A skipped or rejected body never contributes an endpoint.
    pub(super) fn append(&mut self, p: usize, t: usize, matrix: [f32; 12]) {
        if self.enabled {
            self.committed = false;
            self.enabled = matrix == IDENTITY;
            self.ends.push((p, t));
        }
    }

    pub(super) fn commit(&mut self) {
        self.committed = self.enabled;
    }

    pub(super) fn report(&self, live: usize, split: Option<(usize, usize)>) {
        if self.log {
            let (meshes, groups) = split.unwrap_or_default();
            eprintln!("ray subsets: frame={} live={live} meshes={meshes} groups={groups}", self.frame);
        }
    }

    pub(super) fn split(&self, trace: &Trace, span: &Span, out: &mut Vec<Bounds>) -> Option<Cursor> {
        if !self.committed || span.matrix != IDENTITY
            || (span.points.end, span.faces.end) != (trace.pos.len(), trace.tri.len())
            || trace.chunks.as_ref()?.spans.last() != Some(span)
        {
            return None;
        }

        // Reuse the output allocation as scratch. On any uncertainty leave
        // all earlier boxes untouched and let the caller emit its usual box.
        let base = out.len();
        if self.collect(trace, span, out).is_none() || out.len() <= base + 1 {
            out.truncate(base);
            return None;
        }
        let count = out.len() - base;
        if count > GROUPS {
            let mut bins = [[0.; 8]; GROUPS];
            partition(&mut out[base..], &mut bins);
            out.truncate(base);
            out.extend_from_slice(&bins);
        }
        Some((count, out.len() - base))
    }

    fn collect(&self, trace: &Trace, span: &Span, out: &mut Vec<Bounds>) -> Option<()> {
        let mut emit = |(lo, hi): ([f32; 3], [f32; 3])| {
            let mut b = [0.; 8];
            for i in 0..3 {
                if !lo[i].is_finite() || !hi[i].is_finite() || lo[i] > hi[i] { return None; }
                b[i] = lo[i] - 0.125;
                b[i + 4] = hi[i] + 0.125;
            }
            out.push(b);
            Some(())
        };
        let start = (span.points.start, span.faces.start);
        let mut at = kept::box_scan::world_prefix(&trace.slots, start, &mut emit)?;
        for &(p, t) in &self.ends {
            if p <= at.0 || t <= at.1 { return None; }
            // Validate every absolute index against this body's own points.
            // A smaller index wraps above the allowed range. Do this even
            // when the body was copied or reused from a previous view.
            let faces = trace.tri.get(at.1..t)?;
            let largest = faces.as_flattened().iter().fold(0u32, |m, &v| {
                m.max(v.wrapping_sub(at.0 as u32))
            });
            if largest as usize >= p - at.0 { return None; }
            emit(kept::extent(&[], &trace.pos, &(at.0..p))?)?;
            at = (p, t);
        }
        (at == (span.points.end, span.faces.end)).then_some(())
    }
}

// Median splits on the widest distribution of centres limit cluster::group
// to 31 + 16 entries even in a crowded room. A centre only selects a bin.
// Each leaf takes the union of complete padded boxes, so it encloses every
// vertex of every triangle assigned to it. At most four levels of splits.
fn partition(boxes: &mut [Bounds], bins: &mut [Bounds]) {
    if bins.len() == 1 {
        bins[0] = boxes[1..].iter().copied().fold(boxes[0], cluster::union);
        return;
    }
    let mut lo = [f32::INFINITY; 3];
    let mut hi = [f32::NEG_INFINITY; 3];
    for b in boxes.iter() {
        for i in 0..3 {
            let c = b[i] + b[i + 4];
            lo[i] = lo[i].min(c);
            hi[i] = hi[i].max(c);
        }
    }
    let mut axis = 0;
    for i in 1..3 {
        if hi[i] - lo[i] > hi[axis] - lo[axis] { axis = i; }
    }
    let centre = |b: &Bounds| b[axis] + b[axis + 4];
    let mid = boxes.len() / 2;
    boxes.select_nth_unstable_by(mid, |a, b| centre(a).total_cmp(&centre(b)));
    let (a, b) = boxes.split_at_mut(mid);
    let (left, right) = bins.split_at_mut(bins.len() / 2);
    partition(a, left);
    partition(b, right);
}
