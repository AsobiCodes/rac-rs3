//! A dirty overflow block can contain many untouched meshes. Break large
//! writes at equal pages, without changing the enclosing BLAS build decision.
use super::{GatedQueue, Range, extend_write};

pub(super) const PAGE: usize = 2048 * 12;

use super::{Span, kept};

/// Both paths compare with the last *submitted* view. A block which moved
/// must be rebuilt even when its old address already has the desired bytes.
pub(super) fn differences(
    old: &Span, new: &Span, known: Option<&kept::Known>, retry: bool,
    pos: &[[f32; 3]], tri: &[[u32; 3]],
    prior: Option<(&[[f32; 3]], &[[u32; 3]])>,
) -> (Vec<Range<usize>>, Range<usize>, bool, bool) {
    let open = kept::open_faces(known, &new.faces);
    let mut send = kept::open_points(known, &new.points);
    send.retain(|r| retry || known.is_none() && old.points != new.points ||
        prior.is_some_and(|(v, _)| v.get(r.clone()).map(bytemuck::cast_slice::<_,u8>)
            != Some(bytemuck::cast_slice::<_,u8>(&pos[r.clone()]))));
    let vertices = !send.is_empty() || old.points != new.points;
    let faces = retry || old.faces != new.faces ||
        prior.is_some_and(|(_, v)| v.get(open.clone()) != Some(&tri[open.clone()]));
    (send, open, vertices, faces)
}

// After changed/indexed decided a range needs sending, any equal page in
// the same committed span already has the desired bytes. Missing history,
// moved ranges and retries use the original full write.
pub(super) fn write(
    queue: &GatedQueue, buffer: &wgpu::Buffer, data: &[u8], old: Option<&[u8]>,
    pending: &mut Range<usize>, merge: bool, range: Range<usize>,
) -> usize {
    let r = range.start * 12..range.end * 12;
    let mut bytes = 0;
    let mut emit = |part: Range<usize>| {
        bytes += part.len();
        if merge {
            extend_write(queue, buffer, data, pending, part);
        } else {
            queue.write_buffer(buffer, part.start as u64, &data[part]);
        }
    };
    if r.len() >= 2 * PAGE && let Some(prior) = old.and_then(|v| v.get(r.clone())) {
        let mut start = None;
        for (i, (a, b)) in data[r.clone()].chunks(PAGE).zip(prior.chunks(PAGE)).enumerate() {
            let at = r.start + i * PAGE;
            if a != b {
                start.get_or_insert(at);
            } else if let Some(from) = start.take() {
                emit(from..at);
            }
        }
        if let Some(from) = start { emit(from..r.end); }
    } else {
        emit(r);
    }
    bytes
}
