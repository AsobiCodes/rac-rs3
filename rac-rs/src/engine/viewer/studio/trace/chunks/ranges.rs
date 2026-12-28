//! Stage changes in block order. Decide which BLAS changed while comparing
//! its pages, then issue only the contiguous runs of dirty bytes.
use super::{Chunks, GatedQueue, Span, kept, stream::PAGE};
use std::ops::Range;

type Geometry<'a> = (&'a [[f32; 3]], &'a [[u32; 3]]);

#[derive(Clone, Copy, PartialEq)]
enum Input { Points, Faces }

struct Writes(Vec<(Input, Range<usize>)>, Vec<Range<usize>>);

impl Writes {
    fn push(&mut self, input: Input, range: Range<usize>) {
        if let Some((kind, prior)) = self.0.last_mut()
            && *kind == input && prior.end == range.start
        {
            prior.end = range.end;
        } else {
            self.0.push((input, range));
        }
    }

    // Suppress only entire certified runs or pages. Keep the original
    // page boundaries and byte comparisons for every partial overlap.
    fn known(&self, input: Input, start: usize, len: usize) -> bool {
        if input != Input::Faces || self.1.is_empty() { return false; }
        let i = self.1.partition_point(|r| r.end <= start);
        self.1.get(i).is_some_and(|r| r.start <= start && r.end >= start + len)
    }

    // Only the same committed span can suppress individual equal pages.
    // No earlier bytes means the original full write, even on a short tail.
    fn compare(&mut self, input: Input, range: Range<usize>, now: &[u8], old: &[u8],
        force: bool, split: bool) -> bool {
        let bytes = range.start * 12..range.end * 12;
        if bytes.is_empty() { return force || bytes.end > old.len(); }
        let Some(before) = old.get(bytes.clone()).filter(|_| !force) else {
            self.push(input, bytes);
            return true;
        };
        if self.known(input, bytes.start, bytes.len()) { return false; }
        let current = &now[bytes.clone()];
        if !split || bytes.len() < 2 * PAGE {
            if current == before { return false; }
            self.push(input, bytes);
            return true;
        }
        let mut changed = false;
        for (i, (a, b)) in current.chunks(PAGE).zip(before.chunks(PAGE)).enumerate() {
            let start = bytes.start + i * PAGE;
            if !self.known(input, start, a.len()) && a != b {
                self.push(input, start..start + a.len());
                changed = true;
            }
        }
        changed
    }
}

pub(super) fn stage(chunks: &Chunks, known: Option<&kept::Known>, split: bool, clean: Vec<Range<usize>>,
    (pos, tri): Geometry<'_>, (old_pos, old_tri): Geometry<'_>, queue: &GatedQueue,
    (vertex, index): (&wgpu::Buffer, &wgpu::Buffer)) -> (u64, u64) {
    let scan = crate::viewer::profile::span("as_range_scan");
    let vertices = bytemuck::cast_slice(pos);
    let indices = bytemuck::cast_slice(tri);
    let old_vertices = bytemuck::cast_slice(old_pos);
    let old_indices = bytemuck::cast_slice(old_tri);
    let mut masks = (0u64, 0u64);
    let mut writes = Writes(Vec::with_capacity(chunks.spans.len()), clean);
    let empty = Span::default();
    for (i, span) in chunks.spans.iter().enumerate() {
        // Match Chunks::block on allocation and growth. A moved span still
        // rebuilds even when its entire input is in the known prefix.
        let old = chunks.blocks.get(i).filter(|b| b.capacity >= span.faces.len())
            .map_or(&empty, |b| &b.span);
        let moved = old.points != span.points;
        let mut changed = moved;
        for r in kept::open_points(known, &span.points) {
            changed |= writes.compare(Input::Points, r, vertices, old_vertices,
                moved && known.is_none(), split && !moved);
        }
        if changed { masks.0 |= 1 << i; }

        let moved = old.faces != span.faces;
        let open = kept::open_faces(known, &span.faces);
        let dirty = writes.compare(Input::Faces, open, indices, old_indices, moved, split && !moved);
        if moved || dirty { masks.1 |= 1 << i; }
    }
    drop(scan);
    if writes.0.is_empty() { return masks; }

    // Use the ordinary ordered write list while the prior submit is busy.
    // Raw queue access elsewhere still drains the list before use. On a
    // missed image the caller keeps the existing full retry and settlement.
    let gate = crate::viewer::profile::span("as_range_gate");
    let direct = queue.try_direct_batch();
    let dst = direct.as_ref().unwrap_or(queue);
    drop(gate);
    let _upload = crate::viewer::profile::span("as_range_write");
    for (kind, range) in writes.0 {
        let (buffer, bytes) = match kind {
            Input::Points => (vertex, vertices),
            Input::Faces => (index, indices),
        };
        dst.write_buffer(buffer, range.start as u64, &bytes[range]);
    }
    masks
}
