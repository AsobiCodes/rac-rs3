//! Winner drains outstanding writes before recording. Keep tie uploads in that order.
use super::{GatedQueue, Vertex};
use crate::viewer::{frame_clock, framecsv, profile};
use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};

#[cfg(any(feature = "scene-winner", test))]
const MIN_BYTES: usize = 256 << 10;

#[cfg(any(feature = "scene-winner", test))]
fn large(ranges: &[Range<usize>]) -> bool {
    let mut left = MIN_BYTES.div_ceil(size_of::<Vertex>());
    for r in ranges {
        if r.len() >= left {
            return true;
        }
        left -= r.len();
    }
    false
}

#[cfg(feature = "scene-winner")]
pub(super) fn batch(
    queue: &GatedQueue,
    ranges: &[Range<usize>],
    winner: bool,
) -> Option<GatedQueue> {
    let _drain = profile::span("ct_drain");
    if !winner
        || ranges.is_empty()
        || crate::devtune::f32("tie_direct", 1.) <= 0.5
        || !large(ranges)
    {
        return None;
    }
    queue.try_direct_batch()
}

/// Combine only exact neighbours, in input order.
pub(super) fn merged(
    ranges: &[Range<usize>],
    mut flush: impl FnMut(Range<usize>),
) -> (usize, usize) {
    let mut iter = ranges.iter().cloned();
    let Some(mut cur) = iter.next() else {
        return (0, 0);
    };
    let (mut writes, mut covered) = (0, 0);
    for next in iter {
        if cur.end == next.start {
            cur.end = next.end;
        } else {
            writes += 1;
            covered += cur.len();
            flush(cur);
            cur = next;
        }
    }
    writes += 1;
    covered += cur.len();
    flush(cur);
    (writes, covered)
}

pub(super) fn redraw() -> u64 {
    static DRAW: AtomicU64 = AtomicU64::new(0);
    if framecsv::events::enabled() {
        DRAW.fetch_add(1, Ordering::Relaxed)
    } else {
        0
    }
}

pub(super) fn counts(cpu: &[Range<usize>]) -> Option<(usize, usize)> {
    profile::on().then(|| (cpu.len(), cpu.iter().map(Range::len).sum()))
}

pub(super) fn note(
    queue: &GatedQueue,
    redraw: u64,
    (q_ranges, q_verts): (usize, usize),
    raw: usize,
    writes: usize,
    covered: usize,
) {
    if writes == 0 {
        return;
    }
    let deferred = queue.defers_writes();
    let stride = size_of::<Vertex>();
    let bytes = covered * stride;
    let q_bytes = q_verts * stride;
    let moved_bytes = bytes - q_bytes;
    let moved_ranges = raw - q_ranges;
    // Counts occupy microseconds in X, as in cull_tfrags.
    #[cfg(feature = "scene-winner")]
    let batched = queue.stages_batch();
    #[cfg(not(feature = "scene-winner"))]
    let batched = false;
    let route = if batched {
        "ct_batch_bytes"
    } else if deferred {
        "ct_defer_bytes"
    } else {
        "ct_direct_bytes"
    };
    for (name, count) in [
        (route, bytes),
        ("ct_moved_bytes", moved_bytes),
        ("ct_moved_ranges", moved_ranges),
        ("ct_q_stale_bytes", q_bytes),
        ("ct_q_stale_ranges", q_ranges),
        ("ct_n_writes", writes),
    ] {
        profile::span_add(name, count as f32 * 1e-3);
    }
    if framecsv::events::enabled() {
        let field = framecsv::FIELD.load(Ordering::Relaxed);
        let stamp = frame_clock::stamp();
        let detail = format!(
            "field={field} redraw={redraw} stamp={stamp} {route} writes={writes} \
             moved={moved_ranges}/{moved_bytes} q_stale={q_ranges}/{q_bytes}"
        );
        drop(framecsv::events::event("ct_batch", &detail, bytes));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn count_only_written_vertices_across_gaps() {
        let n = MIN_BYTES.div_ceil(size_of::<Vertex>());
        assert!(!large(&[]));
        assert!(!large(&[0..1, n..2 * n - 2]));
        assert!(large(&[0..1, n..2 * n - 1]));
        assert!(large(&[0..n]));
    }

    #[test]
    fn adjacent_ranges_merge_without_filling_gaps_or_overlaps() {
        let mut got = Vec::new();
        assert_eq!(merged(&[], |_| panic!("empty batch")), (0, 0));
        let ranges = [3..6, 6..10, 10..12, 14..18, 17..19, 19..20];
        let counts = merged(&ranges, |r| got.push(r));
        assert_eq!(got, [3..12, 14..18, 17..20]);
        assert_eq!(counts, (3, 16));
    }
}
