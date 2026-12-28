//! Compute IDs in source order. The first page and emitted ID occupy one
//! word per corner. The order list also needs only one word per new point.
use super::{Chart, EXTRA_V, INVALID, KEY_MASK, Live, Plan, Run, TintRun, Window, body_page, classify, emit};
use std::collections::HashMap;

const ID_BITS: u32 = 20;
const ID_MASK: u32 = (1 << ID_BITS) - 1;
const BLOCK: usize = 256;
type Face = (u32, [u32; 3]);

struct Corners {
    first: Vec<u32>,
    second: Vec<Option<Box<[u32; BLOCK]>>>,
    others: HashMap<(u32, u32), u32>,
    order: Vec<u32>,
}

impl Corners {
    #[inline]
    fn id(&mut self, ix: u32, tag: u32, style: u32) -> Option<u32> {
        let slot = self.first.get_mut(ix as usize)?;
        if *slot & !ID_MASK == tag { return Some(*slot & ID_MASK); }
        if *slot != 0 { return self.conflict(ix, tag, style); }
        let id = self.order.len() as u32;
        if id > ID_MASK { return None; }
        *slot = tag | id;
        self.order.push(ix | style);
        Some(id)
    }

    // Allocate just the blocks that cross page boundaries. The full
    // (corner, page) pair is still compared on a third or later page.
    fn conflict(&mut self, ix: u32, tag: u32, style: u32) -> Option<u32> {
        let i = ix as usize;
        let block = self.second[i / BLOCK].get_or_insert_with(|| Box::new([0; BLOCK]));
        let slot = &mut block[i % BLOCK];
        if *slot & !ID_MASK == tag { return Some(*slot & ID_MASK); }
        let id = self.order.len() as u32;
        if *slot == 0 {
            *slot = tag | id;
        } else {
            let found = *self.others.entry((ix, tag)).or_insert(id);
            if found != id { return Some(found); }
        }
        if id > ID_MASK { return None; }
        self.order.push(ix | style);
        Some(id)
    }
}

struct Stream {
    runs: Vec<Run>,
    indices: Vec<u32>,
    order: Vec<u32>,
}

// Split on the full material and style. Only ID equality uses a masked
// material, exactly like the regular prime path. Tag zero is never assigned.
fn walk(n: usize, faces: &[Face], style: impl Fn(usize, [u32; 3]) -> u8) -> Option<Stream> {
    let _span = crate::viewer::profile::span("cast_order");
    let mut ids = Corners {
        first: vec![0; n],
        second: vec![None; n.div_ceil(BLOCK)],
        others: HashMap::new(),
        order: Vec::with_capacity(n),
    };
    let mut pages = HashMap::new();
    let mut runs: Vec<Run> = Vec::new();
    let mut indices = Vec::with_capacity(faces.len() * 3);
    let mut tag = 0;
    let mut prior = u64::MAX;
    for (f, &(material, face)) in faces.iter().enumerate() {
        let code = style(f, face);
        let signature = u64::from(material) | (u64::from(code) << 32);
        let finish = u32::from(code) << 24;
        if prior != signature {
            if code == INVALID || runs.len() >= 16384 { return None; }
            if let Some(last) = runs.last_mut() {
                last.faces = f as u32 - last.first;
                last.end = ids.order.len();
            }
            runs.push(Run { first: f as u32, faces: 0, start: ids.order.len(), end: 0 });
            prior = signature;
            let next = pages.len() as u32 + 1;
            let number = *pages.entry((material & KEY_MASK) | finish).or_insert(next);
            if number > u32::MAX >> ID_BITS { return None; }
            tag = number << ID_BITS;
        }
        let [a, b, c] = face;
        let tri = [ids.id(a, tag, finish)?, ids.id(b, tag, finish)?, ids.id(c, tag, finish)?];
        indices.extend_from_slice(&tri);
    }
    let last = runs.last_mut()?;
    last.faces = faces.len() as u32 - last.first;
    last.end = ids.order.len();
    Some(Stream { runs, indices, order: ids.order })
}

pub(super) fn build(a: &Live<'_>, chart: Chart, wet: Option<&Window>, parallel: bool) -> Option<Plan> {
    let c = a.class;
    let n = c.mesh.positions.len();
    let faces = &c.mesh.faces;
    if EXTRA_V != 1 << ID_BITS || n > EXTRA_V { return None; }
    let Stream { runs, indices, order } = if !chart.figure && !chart.on_page && wet.is_none() {
        // Plain finishes need no temporary style list or parallel join.
        if chart.equipment {
            walk(n, faces, |_, _| 39)?
        } else if a.tint.is_some() && c.colour_start < n {
            let start = c.colour_start as u32;
            walk(n, faces, |_, [x, y, z]| if x.min(y).min(z) >= start { 46 } else { 0 })?
        } else {
            walk(n, faces, |_, _| 0)?
        }
    } else if chart.on_page && !chart.figure && wet.is_none()
        && crate::devtune::f32("cast_warm", 0.) > 0.5
    {
        // For a companion page with no window, style is independent of
        // tint and raw swatch. Fold classification into the ordered walk.
        walk(n, faces, |_, face| super::paged::style(true, &c.mesh, face, false, 0) as u8)?
    } else {
        let styles = classify(a, chart, wet, parallel)?;
        walk(n, faces, |i, _| styles[i])?
    };

    let mut patches: Vec<TintRun> = Vec::new();
    if c.colour_start < n {
        for (i, &packed) in order.iter().enumerate() {
            if (packed & KEY_MASK) < c.colour_start as u32 || packed >> 24 == body_page::LIQUID { continue; }
            let offset = i as u32;
            if let Some(run) = patches.last_mut().filter(|r| r.offset + r.len == offset) {
                run.len += 1;
            } else {
                patches.push(TintRun { offset, len: 1 });
            }
        }
    }
    let vertices = emit(a, chart, parallel, &order, |&word| (word & KEY_MASK, word >> 24))?;
    Some(Plan { runs, cursor: 0, vertices, indices, patches })
}
