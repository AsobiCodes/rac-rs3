//! Plan the ordered stream before asking for pages. Only typed live bodies
//! enter here. For a fixed body, (masked texture, style) identifies a page:
//! hole state depends on the key, role on the style, and every new pair gets
//! its own descriptor. The shelf protects keys asked for in this round.
//! Costumes with joint-dependent roles, source pages, split draws, pictures
//! and private installation never use this plan.
use super::{Chart, EXTRA_V, Live, Plan, Run, TintRun, body_page, decode, pack, paged};
use super::super::{ids::Ids, liquid::Window};
use rac_formats::mobies::KEY_MASK;
use rayon::prelude::*;
use std::sync::atomic::{AtomicBool, Ordering};

mod order;

const INVALID: u8 = u8::MAX;

impl Plan {
    pub(super) fn prime(a: &Live<'_>, chart: Chart, wet: Option<&Window>) -> Option<Self> {
        let _span = crate::viewer::profile::span("cast_prime");
        let c = a.class;
        let mesh = &c.mesh;
        let n = mesh.positions.len();
        let parallel = crate::viewer::bgpool::local_frame_threads() >= 2;
        if crate::devtune::f32("cast_order", 0.) > 0.5
            && crate::devtune::f32("cast_flat", 1.) > 0.5
            && let Some(plan) = order::build(a, chart, wet, parallel)
        { return Some(plan); }
        let mut ids = Ids::new(n);
        let mut indices = Vec::with_capacity(mesh.faces.len() * 3);
        let mut order = Vec::with_capacity(n);
        let mut runs: Vec<Run> = Vec::new();
        let mut patches: Vec<TintRun> = Vec::new();
        let styles = classify(a, chart, wet, parallel);
        let mut prior = None;
        for (f, &(material, face)) in mesh.faces.iter().enumerate() {
            let style = styles.as_ref().map_or(0, |s| s[f]);
            if style == INVALID { return None; }
            if prior != Some((material, style)) {
                if runs.len() >= 16384 { return None; }
                prior = Some((material, style));
                runs.push(Run { first: f as u32, faces: 0, start: order.len(), end: order.len() });
            }
            // Keep the full material above for request order, but use the
            // same masked key as Crowd::material for first-use vertex IDs.
            let page = (material & KEY_MASK) | (u32::from(style) << 24);
            let mut tri = [0; 3];
            for (dst, ix) in tri.iter_mut().zip(face) {
                if ix as usize >= n { return None; }
                let id = order.len() as u32;
                if let Some(old) = ids.intern(ix, page, id) {
                    *dst = old;
                    continue;
                }
                if order.len() >= EXTRA_V { return None; }
                if ix as usize >= c.colour_start && u32::from(style) != body_page::LIQUID {
                    if let Some(run) = patches.last_mut().filter(|r| r.offset + r.len == id) {
                        run.len += 1;
                    } else {
                        patches.push(TintRun { offset: id, len: 1 });
                    }
                }
                order.push((ix, u32::from(style)));
                *dst = id;
            }
            indices.extend_from_slice(&tri);
            let run = runs.last_mut()?;
            run.faces += 1;
            run.end = order.len();
        }
        drop(ids);

        let vertices = emit(a, chart, parallel, &order, |&pair| pair)?;
        Some(Self { runs, cursor: 0, vertices, indices, patches })
    }
}

fn emit<T: Sync>(a: &Live<'_>, chart: Chart, parallel: bool, order: &[T],
    unpack: impl Fn(&T) -> (u32, u32) + Sync) -> Option<Vec<[f32; 16]>> {
    let c = a.class;
    // Write the final stream directly. An invalid input falls back
    // before any page has been requested or any window state changed.
    let _vertices = crate::viewer::profile::span("cast_prime_vertices");
    let failed = AtomicBool::new(false);
    let make = |entry: &T| {
        let (ix, style) = unpack(entry);
        let i = ix as usize;
        let liquid = style == body_page::LIQUID;
        let tail = !liquid && i >= c.colour_start;
        if let Ok(mut v) = pack::vertex(a, chart, None, false, &mut None, tail, i, 0, 0, style) {
            // EXTRA_V bounds ix below 2^24. Resolve the window tint
            // and its first joint only after its real page is known.
            if liquid { v[7] = ix as f32; }
            v
        } else {
            failed.store(true, Ordering::Relaxed);
            [0.; 16]
        }
    };
    let mut vertices = Vec::with_capacity(order.len());
    if parallel && order.len() >= 8192 {
        order.par_iter().with_min_len(4096).map(make).collect_into_vec(&mut vertices);
    } else {
        vertices.extend(order.iter().map(make));
    }
    if failed.into_inner() { return None; }
    Some(vertices)
}

// Only the first corner controls figure and companion tags. A tint tail
// instead checks the whole face. Consume results in mesh order.
fn classify(a: &Live<'_>, chart: Chart, wet: Option<&Window>, parallel: bool) -> Option<Vec<u8>> {
    let c = a.class;
    let mesh = &c.mesh;
    let tint = a.tint.is_some() && c.colour_start < mesh.positions.len();
    if !chart.figure && !chart.equipment && !chart.on_page && !tint && wet.is_none() {
        return None;
    }
    let _span = crate::viewer::profile::span("cast_prime_styles");
    let style = |&(material, face): &(u32, [u32; 3])| {
        let raw = if chart.figure {
            let Some(&uv) = mesh.uvs.get(face[0] as usize) else { return INVALID };
            let Ok((tag, _)) = decode(uv, false) else { return INVALID };
            tag
        } else if chart.equipment { 39 }
        else if tint && face.iter().all(|&i| i as usize >= c.colour_start) { 46 }
        else { 0 };
        if wet.is_some_and(|w| w.takes(a, material & KEY_MASK, face)) {
            return body_page::LIQUID as u8;
        }
        paged::style(chart.on_page, mesh, face, chart.figure, raw) as u8
    };
    Some(if parallel && mesh.faces.len() >= 8192 {
        mesh.faces.par_iter().with_min_len(4096).map(style).collect()
    } else {
        mesh.faces.iter().map(style).collect()
    })
}
