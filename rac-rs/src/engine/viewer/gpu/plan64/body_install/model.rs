//! Whole slots stay contiguous. Publishing a prepared suffix moves only handles.
use crate::viewer::Vertex;
use std::ops::{Index, IndexMut, Range, RangeFrom};

use std::sync::Arc;
mod placed;
use placed::Span;

pub struct Model {
    spans: Vec<(usize, Span)>,
}

impl From<Vec<Vertex>> for Model {
    fn from(v: Vec<Vertex>) -> Self {
        Self { spans: vec![(0, v.into())] }
    }
}

impl Model {
    pub fn len(&self) -> usize {
        self.spans.last().map_or(0, |(start, v)| start + v.len())
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub(in crate::viewer) fn count(&self) -> usize {
        self.spans.len()
    }
    pub(super) fn suffix(count: usize) -> Self {
        Self {
            spans: Vec::with_capacity(count + 1),
        }
    }
    pub(super) fn attach(&mut self, live: &mut Self, vertices: &mut Vec<Vertex>) {
        let start = live.len();
        self.spans.append(&mut live.spans);
        if !vertices.is_empty() {
            self.spans.push((start, std::mem::take(vertices).into()));
        }
        std::mem::swap(self, live);
    }
    // A legacy append also supplies complete slots, never half a range.
    pub(in crate::viewer::gpu) fn append_owned(&mut self, vertices: Vec<Vertex>) {
        if !vertices.is_empty() {
            self.spans.push((self.len(), vertices.into()));
        }
    }
    pub(in crate::viewer) fn tail(&mut self) -> &mut Vec<Vertex> {
        self.spans.last_mut().unwrap().1.tail()
    }
    pub fn get(&self, r: Range<usize>) -> Option<&[Vertex]> {
        let i = self
            .spans
            .partition_point(|(start, _)| *start <= r.start)
            .checked_sub(1)?;
        let (start, v) = &self.spans[i];
        v.get(r.start - start..r.end.checked_sub(*start)?)
    }
    // Check an address without materializing unused vertices across
    // adjacent runs. Only original logical seams reject a placement.
    pub(in crate::viewer::gpu) fn fits(&self, r: &Range<usize>) -> bool {
        let Some(i) = self.spans.partition_point(|(start, _)| *start <= r.start).checked_sub(1)
            else { return false };
        let (start, storage) = &self.spans[i];
        r.start <= r.end && r.end - start <= storage.len()
    }

    pub(in crate::viewer::gpu) fn replace_shared(
        &mut self, updates: &mut [(Range<usize>, &Arc<Vec<Vertex>>)], end: usize,
    ) -> bool {
        if self.spans.is_empty() { return false; }
        let old = self.len();
        let mut next = old;
        let mut prior = 0;
        updates.sort_unstable_by_key(|(r, _)| r.start);
        for (r, source) in updates.iter() {
            if r.is_empty() || r.len() != source.len() || r.start < prior
                || source.capacity() > r.len().saturating_mul(4) { return false; }
            if r.start < old {
                if !self.fits(r) { return false; }
            } else {
                if r.start != next { return false; }
                next = r.end;
            }
            prior = r.end;
        }
        if next != end { return false; }
        for (r, source) in updates.iter() {
            let i = self.spans.partition_point(|(start, _)| *start <= r.start) - 1;
            let (start, storage) = &mut self.spans[i];
            storage.replace(r.start - *start..r.end - *start, source);
        }
        true
    }

    // Write only whole, disjoint ranges. Check every boundary before touching
    // storage so the caller can still fall back to ordered mutable indexing.
    pub(in crate::viewer::gpu) fn replace_disjoint(
        &mut self, updates: &mut [(Range<usize>, &[Vertex])], end: usize,
    ) -> bool {
        use rayon::prelude::*;
        let old = self.len();
        let mut next = old;
        let mut prior = 0;
        updates.sort_unstable_by_key(|(r, _)| r.start);
        for (r, source) in updates.iter() {
            if r.is_empty() || r.len() != source.len() || r.start < prior { return false; }
            if r.start < old {
                if !self.fits(r) { return false; }
            } else {
                if r.start != next { return false; }
                next = r.end;
            }
            prior = r.end;
        }
        if next != end { return false; }

        let split = updates.partition_point(|(r, _)| r.start < old);
        let (existing, added) = updates.split_at(split);
        if !added.is_empty() {
            let tail = self.tail();
            tail.reserve(end - old);
            for (_, src) in added { tail.extend_from_slice(src); }
        }
        if existing.is_empty() { return true; }

        // Splitting each span from left to right makes the worker slices
        // disjoint even for holes and out-of-order slot numbers.
        const GRAIN: usize = 8192;
        let mut jobs = Vec::new();
        let mut cursor = 0;
        for (start, storage) in &mut self.spans {
            let mut base = *start;
            let limit = base + storage.len();
            if existing[cursor].0.start >= limit { continue; }
            let mut rest = storage.whole().as_mut_slice();
            while let Some((r, source)) = existing.get(cursor) {
                if r.start >= limit { break; }
                let (_, after_gap) = rest.split_at_mut(r.start - base);
                let (dst, after) = after_gap.split_at_mut(r.len());
                jobs.extend(dst.chunks_mut(GRAIN).zip(source.chunks(GRAIN)));
                rest = after;
                base = r.end;
                cursor += 1;
            }
            if cursor == existing.len() { break; }
        }
        debug_assert_eq!(cursor, existing.len());
        jobs.into_par_iter().for_each(|(dst, src)| dst.copy_from_slice(src));
        true
    }
    // A legacy replacement can span several old slots.
    pub(in crate::viewer) fn flat(&mut self) -> &mut Vec<Vertex> {
        if self.spans.len() > 1 {
            let mut pieces = self.spans.drain(1..).collect::<Vec<_>>();
            let head = self.spans[0].1.whole();
            head.reserve(pieces.iter().map(|(_, v)| v.len()).sum());
            for (_, v) in &mut pieces {
                head.append(v.whole());
            }
        }
        self.spans[0].1.whole()
    }
}
impl Index<Range<usize>> for Model {
    type Output = [Vertex];
    fn index(&self, r: Range<usize>) -> &[Vertex] {
        self.get(r).expect("prop range")
    }
}
impl Index<RangeFrom<usize>> for Model {
    type Output = [Vertex];
    fn index(&self, r: RangeFrom<usize>) -> &[Vertex] {
        &self[r.start..self.len()]
    }
}
impl IndexMut<Range<usize>> for Model {
    fn index_mut(&mut self, r: Range<usize>) -> &mut [Vertex] {
        if !self.fits(&r) {
            return &mut self.flat()[r];
        }
        let i = self.spans.partition_point(|(start, _)| *start <= r.start) - 1;
        let (start, v) = &mut self.spans[i];
        v.write(r.start - *start..r.end - *start)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn attaching_never_copies_vertices_and_legacy_can_recast_across_a_seam() {
        let z = <Vertex as bytemuck::Zeroable>::zeroed();
        let mut live = Model::from(vec![z; 5]);
        let old = live[0..5].as_ptr();
        let mut tail = vec![z; 3];
        let new = tail.as_ptr();
        Model::suffix(live.count()).attach(&mut live, &mut tail);
        assert_eq!(live[0..5].as_ptr(), old);
        assert_eq!(live[5..].as_ptr(), new);
        live[4..7].fill(z);
        assert_eq!(live.len(), 8);
        assert_eq!(live.count(), 1);
    }
}
