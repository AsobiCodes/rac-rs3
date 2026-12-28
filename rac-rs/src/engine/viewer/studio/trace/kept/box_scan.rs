//! Bounds belong to the committed point range, before its TLAS transform.
//! record_chunks invalidates the slot even when no view asked for boxes.
use super::{Slot, scenery_extent};
use std::sync::OnceLock;

type Extent = ([f32; 3], [f32; 3]);

// Equal vertex bytes alone do not guarantee the same order of reductions:
// scenery may be partitioned differently or carry a new set of extrema.
pub(in crate::viewer::studio::trace) fn same_scenery(old: &[Slot], new: &[Slot]) -> bool {
    old.len() == new.len() && old.iter().zip(new).all(|(a, b)| {
        a.era == b.era && a.tie == b.tie && a.points == b.points
            && a.low.map(f32::to_bits) == b.low.map(f32::to_bits)
            && a.high.map(f32::to_bits) == b.high.map(f32::to_bits)
    })
}

/// Walk the current live scenery from an exact mesh boundary in the world
/// overflow. moved::cut emits three consecutive vertices per triangle,
/// anew() rebases within each piece, and again() keeps that topology. A
/// reused pose carries its extrema with the very same copied vertices.
pub(in crate::viewer::studio::trace) fn world_prefix(
    slots: &[Slot], mut cursor: (usize, usize), mut emit: impl FnMut(Extent) -> Option<()>,
) -> Option<(usize, usize)> {
    let first = slots.partition_point(|s| s.points.end <= cursor.0);
    if first > 0 && slots[first - 1].faces.end > cursor.1 { return None; }
    for s in &slots[first..] {
        if (s.points.start, s.faces.start) != cursor { return None; }
        if s.state != super::State::In {
            if s.points.end != cursor.0 || s.faces.end != cursor.1 { return None; }
            continue;
        }
        if s.own.is_some() || s.faces.is_empty() || s.points.len() != 3 * s.faces.len() {
            return None;
        }
        emit((s.low, s.high))?;
        cursor = (s.points.end, s.faces.end);
    }
    Some(cursor)
}

#[derive(Default)]
pub(in crate::viewer::studio::trace) struct Cache(OnceLock<Extent>);

impl Cache {
    pub(in crate::viewer::studio::trace) fn clear(&mut self) {
        let _ = self.0.take();
    }

    pub(in crate::viewer::studio::trace) fn get(
        &self, slots: &[Slot], points: &[[f32; 3]], start: usize,
    ) -> Extent {
        *self.0.get_or_init(|| {
            let (mut b, at) = scenery_extent(slots, &(start..start + points.len()));
            let remaining = &points[at - start..];
            #[cfg(target_arch = "x86_64")]
            scan(&mut b, remaining);
            #[cfg(not(target_arch = "x86_64"))]
            super::wider(&mut b, remaining);
            b
        })
    }
}

// Same twelve lanes as wider(). MINPS/MAXPS select operand two on ties
// (including opposite zero signs) and unordered comparisons. The running
// value starts at an extremum or infinity and never takes a NaN.
#[cfg(target_arch = "x86_64")]
fn scan(b: &mut Extent, points: &[[f32; 3]]) {
    use std::arch::x86_64::{_mm_loadu_ps, _mm_max_ps, _mm_min_ps, _mm_storeu_ps};
    let mut lo: [f32; 12] = std::array::from_fn(|i| b.0[i % 3]);
    let mut hi: [f32; 12] = std::array::from_fn(|i| b.1[i % 3]);
    let (groups, tail) = points.as_flattened().as_chunks::<12>();
    // SAFETY: SSE is baseline on x86-64. All unaligned loads and stores
    // cover four floats starting at 0, 4 or 8 of a twelve-float array.
    unsafe {
        let mut low = [0, 4, 8].map(|i| _mm_loadu_ps(lo.as_ptr().add(i)));
        let mut high = [0, 4, 8].map(|i| _mm_loadu_ps(hi.as_ptr().add(i)));
        for group in groups {
            for i in 0..3 {
                let v = _mm_loadu_ps(group.as_ptr().add(i * 4));
                low[i] = _mm_min_ps(v, low[i]);
                high[i] = _mm_max_ps(v, high[i]);
            }
        }
        for i in 0..3 {
            _mm_storeu_ps(lo.as_mut_ptr().add(i * 4), low[i]);
            _mm_storeu_ps(hi.as_mut_ptr().add(i * 4), high[i]);
        }
    }
    super::finish_wider(b, lo, hi, tail);
}
