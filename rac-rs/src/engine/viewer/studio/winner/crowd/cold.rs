//! Packed corners of consecutive faces on one page. Called only after
//! the normal first face has completed its material request.
use super::{EXTRA_V, Live, TintRun, colour, ids::Ids, known::Chart, paged};

type Face = (u32, [u32; 3]);
type Vertex = [f32; 16];

pub(super) fn enabled() -> bool { crate::devtune::f32("cast_cold", 0.) > 0.5 }

/// A run ends on a different material, style, or face-local role. The
/// first corner's decoded tag also controls strand selection, so equal
/// page numbers alone are not sufficient. No validation errors are
/// reported here: the next face must take its normal ordered path.
pub(super) fn length(
    a: &Live<'_>, chart: Chart, base: &[Vertex], typed: bool, faces: &[Face], style: u32,
) -> usize {
    let c = a.class;
    let (material, first) = faces[0];
    let suit = a.costume_crc != 0;
    let labelled = suit || chart.figure;
    let tag = if labelled { base[first[0] as usize][3] as u32 } else { 0 };
    let mixed = typed && a.tint.is_some() && !chart.equipment && !labelled && !chart.on_page;
    let mut len = 1;
    for &(key, f) in &faces[1..] {
        if key != material { break; }
        if labelled && !base.get(f[0] as usize).is_some_and(|p| p[3] as u32 == tag) { break; }
        if chart.on_page && paged::style(true, &c.mesh, f, chart.figure, tag) != style { break; }
        if mixed && f.iter().all(|&i| i as usize >= c.colour_start) != (style == 46) { break; }
        len += 1;
    }
    len
}

// Existing IDs must win even when a corner also appeared on a different
// page. Both tie breaking and the order of new IDs follow the source faces.
#[allow(clippy::too_many_arguments)]
#[inline]
pub(super) fn emit(
    a: &Live<'_>, chart: Chart, base: &[Vertex], typed: bool, faces: &[Face],
    style: u32, page: u32, ids: &mut Ids, vertices: &mut Vec<Vertex>,
    indices: &mut Vec<u32>, patches: &mut Vec<TintRun>,
) -> Result<(), &'static str> {
    let suit = a.costume_crc != 0;
    let tagged = crate::viewer::studio::body_page::tagged(style);
    let verify = (suit || chart.figure) && !tagged;
    let tint = colour(a.tint);
    let tail = if !typed { usize::MAX } else if suit && a.tint.is_some() { 0 } else { a.class.colour_start };
    for &(_, face) in faces {
        let mut tri = [0; 3];
        for (out, ix) in tri.iter_mut().zip(face) {
            if let Some(id) = ids.get(ix, page) { *out = id; continue; }
            let i = ix as usize;
            let mut v = *base.get(i).ok_or("face index")?;
            if vertices.len() >= EXTRA_V { return Err("vertex capacity"); }
            if verify && v[3] as u32 != style { return Err("mixed costume triangle"); }
            v[3] = page as f32;
            if tagged { v[9] *= 2.; }
            let id = vertices.len() as u32;
            if i >= tail {
                v[7] = tint;
                if !v[7].is_finite() { return Err("nonfinite vertex or UV"); }
                if let Some(run) = patches.last_mut().filter(|p| p.offset + p.len == id) {
                    run.len += 1;
                } else {
                    patches.push(TintRun { offset: id, len: 1 });
                }
            }
            ids.put(ix, page, id);
            vertices.push(v);
            *out = id;
        }
        indices.extend_from_slice(&tri);
    }
    Ok(())
}
