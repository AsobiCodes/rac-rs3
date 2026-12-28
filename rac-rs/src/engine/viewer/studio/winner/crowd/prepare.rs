//! Build a stream directly in first-use order when the material runs
//! have disjoint source vertices. Until the proof and every vertex check
//! succeed this does no page lookup or other externally visible work.
use super::{EXTRA_V, Live, TintRun, decode, known::Chart, pack, paged};
use crate::viewer::studio::body_page;
use super::liquid::Window;
mod prime;
mod templates;
mod overlap;
pub(super) use overlap::Queue;
pub(super) use templates::Templates;
use rayon::prelude::*;
use std::sync::atomic::{AtomicBool, Ordering};

type Vertex = [f32; 16];
type Face = (u32, [u32; 3]);

#[derive(Clone)]
struct Run {
    first: u32,
    faces: u32,
    start: usize,
    end: usize,
}

#[derive(Clone)]
pub(super) struct Plan {
    runs: Vec<Run>,
    cursor: usize,
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
    patches: Vec<TintRun>,
}

impl Plan {
    pub(super) fn build(a: &Live<'_>, chart: Chart, typed: bool, wet: Option<&Window>) -> Option<Self> {
        let c = a.class;
        let mesh = &c.mesh;
        let n = mesh.positions.len();
        if typed && (4096..=EXTRA_V).contains(&n) && n <= mesh.faces.len() * 3
            && crate::devtune::f32("cast_prime", 0.) > 0.5
            && let Some(plan) = Self::prime(a, chart, wet)
        { return Some(plan); }
        if wet.is_some() || !(1024..=EXTRA_V).contains(&n) || n > mesh.faces.len() * 3
            || (!chart.figure && !chart.equipment && typed && a.tint.is_some())
            || crate::devtune::f32("cast_prepare", 0.) <= 0.5
        { return None; }
        let _span = crate::viewer::profile::span("cast_stream");
        let mut runs = Vec::new();
        let mut ids = vec![u32::MAX; n];
        let mut indices = Vec::with_capacity(mesh.faces.len() * 3);
        let mut order = Vec::with_capacity(n);
        let mut patches: Vec<TintRun> = Vec::new();
        let mut faces = mesh.faces.as_slice();
        while let Some(&(material, first)) = faces.first() {
            if runs.len() >= 256 { return None; }
            let raw = if chart.figure { decode(*mesh.uvs.get(first[0] as usize)?, false).ok()?.0 }
                else if chart.equipment { 39 } else { 0 };
            let style = paged::style(chart.on_page, mesh, first, chart.figure, raw);
            let start = order.len();
            let begin = indices.len() / 3;
            let len = append(faces, material, style, start, &mut ids, &mut indices, &mut order)?;
            runs.push(Run { first: begin as u32, faces: len as u32, start, end: order.len() });
            faces = &faces[len..];
        }
        drop(ids);
        if typed && c.colour_start < n {
            for (id, &(ix, _)) in order.iter().enumerate() {
                if (ix as usize) < c.colour_start { continue; }
                let offset = id as u32;
                if let Some(run) = patches.last_mut().filter(|p| p.offset + p.len == offset) {
                    run.len += 1;
                } else {
                    patches.push(TintRun { offset, len: 1 });
                }
            }
        }
        // Every referenced point must agree with the material's style.
        // On untagged figures vertex() checks the decoded tag too. Tagged
        // figures use the same style for every raw tag (32..38), none of
        // which select hair or strands. No costume enters this path.
        let failed = AtomicBool::new(false);
        let make = |&(ix, style): &(u32, u32)| {
            let i = ix as usize;
            let tail = typed && i >= c.colour_start;
            if (!chart.on_page || body_page::on_page(mesh.uvs[i]) == body_page::tagged(style))
                && let Ok(v) = pack::vertex(a, chart, None, false, &mut None, tail, i, 0, 0, style)
            {
                return v;
            }
            failed.store(true, Ordering::Relaxed);
            [0.; 16]
        };
        let mut vertices = Vec::with_capacity(order.len());
        if order.len() >= 8192 && crate::viewer::bgpool::local_frame_threads() >= 2 {
            order.par_iter().with_min_len(4096).map(make).collect_into_vec(&mut vertices);
        } else {
            vertices.extend(order.iter().map(make));
        }
        if failed.into_inner() { return None; }
        Some(Self { runs, cursor: 0, vertices, indices, patches })
    }

    pub(super) fn first(&self) -> u32 { self.runs[self.cursor].first }

    // Only called after the original first face's material request.
    pub(super) fn assign(&mut self, page: u32, hair: &mut Vec<u32>, a: &Live<'_>,
        key: u32, style: u32, wet: &mut Option<Window>) -> usize {
        let r = &self.runs[self.cursor];
        if hair.last() == Some(&r.first) { hair.extend(r.first+1..r.first+r.faces); }
        let points = &mut self.vertices[r.start..r.end];
        if style == body_page::LIQUID && let Some(window) = wet {
            for v in points {
                v[3] = page as f32;
                v[7] = window.corner(a, v[7] as usize, page, key);
            }
        } else {
            for v in points { v[3] = page as f32; }
        }
        self.cursor += 1;
        r.faces as usize
    }

    pub(super) fn finish(self) -> (Vec<Vertex>, Vec<u32>, Vec<TintRun>) {
        (self.vertices, self.indices, self.patches)
    }
}

// One ID per source corner is valid only if it never crosses a run
// boundary. A cross-run corner might share a page or require a new ID.
// Leave that choice to the regular page-aware table.
fn append(faces: &[Face], material: u32, style: u32, start: usize, ids: &mut [u32],
    indices: &mut Vec<u32>, order: &mut Vec<(u32, u32)>) -> Option<usize> {
    let mut count = 0;
    for &(key, face) in faces {
        if key != material { break; }
        let mut tri = [0; 3];
        for (out, ix) in tri.iter_mut().zip(face) {
            let id = ids.get_mut(ix as usize)?;
            if *id == u32::MAX {
                *id = order.len() as u32;
                order.push((ix, style));
            } else if (*id as usize) < start {
                return None;
            }
            *out = *id;
        }
        indices.extend_from_slice(&tri);
        count += 1;
    }
    Some(count)
}
