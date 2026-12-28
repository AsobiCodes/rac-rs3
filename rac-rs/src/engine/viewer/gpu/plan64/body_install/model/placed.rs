//! Keep the original logical span boundaries. Runs subdivide a span only
//! internally. A whole slot borrows its original upload allocation. A wider
//! read across runs still sees the exact contiguous bytes of the old model.
use super::{Arc, Range, Vertex};
use std::sync::OnceLock;

struct Run {
    range: Range<usize>,
    source: Arc<Vec<Vertex>>,
    offset: usize,
    original: bool,
}

impl Run {
    fn slice(&self, range: Range<usize>) -> &[Vertex] {
        let start = self.offset + (range.start - self.range.start);
        &self.source[start..start + range.len()]
    }

    fn keep(&self, range: Range<usize>) -> Self {
        // A shrinking slot must not pin each old upload through a tiny
        // unused suffix. Charge at most four times the retained vertices.
        // Original pieces are disjoint parts of the old model allocations,
        // including their pre-reserved growth room, never replacement data.
        if !self.original && self.source.capacity() > range.len().saturating_mul(4) {
            let source = Arc::new(self.slice(range.clone()).to_vec());
            return Self { range, source, offset: 0, original: false };
        }
        let offset = self.offset + (range.start - self.range.start);
        Self { range, source: self.source.clone(), offset, original: self.original }
    }
}

#[derive(Default)]
pub(super) struct Span {
    runs: Vec<Run>,
    tail: Vec<Vertex>,
    joined: OnceLock<Vec<Vertex>>,
}

impl From<Vec<Vertex>> for Span {
    fn from(tail: Vec<Vertex>) -> Self {
        Self { tail, ..Self::default() }
    }
}

impl Span {
    fn prefix(&self) -> usize {
        self.runs.last().map_or(0, |run| run.range.end)
    }

    pub(super) fn len(&self) -> usize {
        self.prefix() + self.tail.len()
    }

    pub(super) fn tail(&mut self) -> &mut Vec<Vertex> {
        self.joined.take();
        &mut self.tail
    }

    fn gather(&self) -> Vec<Vertex> {
        let mut v = Vec::with_capacity(self.len());
        for run in &self.runs {
            v.extend_from_slice(run.slice(run.range.clone()));
        }
        v.extend_from_slice(&self.tail);
        v
    }

    pub(super) fn whole(&mut self) -> &mut Vec<Vertex> {
        if !self.runs.is_empty() {
            self.tail = self.joined.take().unwrap_or_else(|| self.gather());
            self.runs.clear();
        }
        &mut self.tail
    }

    pub(super) fn get(&self, r: Range<usize>) -> Option<&[Vertex]> {
        let prefix = self.prefix();
        if r.start >= prefix {
            return self.tail.get(r.start - prefix..r.end.checked_sub(prefix)?);
        }
        if r.end < r.start || r.end > self.len() { return None; }
        let i = self.runs.partition_point(|run| run.range.end <= r.start);
        let run = &self.runs[i];
        if r.end <= run.range.end {
            return Some(run.slice(r));
        }
        self.joined.get_or_init(|| self.gather()).get(r)
    }

    // A legacy in-place writer needs a private contiguous range. Leave
    // unrelated slots untouched, including a queued copy of this slot.
    pub(super) fn write(&mut self, r: Range<usize>) -> &mut [Vertex] {
        self.joined.take();
        let prefix = self.prefix();
        if r.start >= prefix {
            return &mut self.tail[r.start - prefix..r.end - prefix];
        }
        let i = self.runs.partition_point(|run| run.range.end <= r.start);
        let run = &self.runs[i];
        if r.is_empty() { return &mut self.tail[..0]; }
        if r.end <= run.range.end && Arc::strong_count(&run.source) == 1 {
            let at = run.offset + (r.start - run.range.start);
            return &mut Arc::make_mut(&mut self.runs[i].source)[at..at + r.len()];
        }
        let mut v = Vec::with_capacity(r.len());
        for run in &self.runs[i..] {
            if run.range.start >= r.end { break; }
            let part = run.range.start.max(r.start)..run.range.end.min(r.end);
            v.extend_from_slice(run.slice(part));
        }
        if r.end > prefix { v.extend_from_slice(&self.tail[..r.end - prefix]); }
        self.replace(r.clone(), &Arc::new(v));
        let j = self.runs.partition_point(|run| run.range.end <= r.start);
        Arc::make_mut(&mut self.runs[j].source).as_mut_slice()
    }

    // Validated by Model before any writes. A new suffix starts exactly
    // at len(). Freeze the old tail once; future appends get a fresh Vec.
    pub(super) fn replace(&mut self, r: Range<usize>, source: &Arc<Vec<Vertex>>) {
        self.joined.take();
        if !self.tail.is_empty() {
            let range = self.prefix()..self.len();
            let source = Arc::new(std::mem::take(&mut self.tail));
            self.runs.push(Run { range, source, offset: 0, original: true });
        }
        let first = self.runs.partition_point(|run| run.range.end <= r.start);
        let after = self.runs.partition_point(|run| run.range.start < r.end);
        let mut next = Vec::with_capacity(3);
        if first < after && self.runs[first].range.start < r.start {
            let old = &self.runs[first];
            next.push(old.keep(old.range.start..r.start));
        }
        next.push(Run { range: r.clone(), source: source.clone(), offset: 0, original: false });
        if first < after && r.end < self.runs[after - 1].range.end {
            let old = &self.runs[after - 1];
            next.push(old.keep(r.end..old.range.end));
        }
        self.runs.splice(first..after, next);
    }
}
