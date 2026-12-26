//! What the scene layers put in the place of the game's own ties and shrubs. The loader takes the original's faces out as a whole, so an
//! instance without draws can mean both: a new mesh stands there, or nothing does (`layer_fx/boards.rs`).
use super::{LayerSet, norm};
use std::collections::HashMap;

/// A placed mesh: layer and run.
pub(in crate::viewer) type Stand = (u32, u32);
const CELL: f32 = 8.0;

#[derive(Default)]
pub(in crate::viewer) struct Stands {
    /// The meshes made for this very instance.
    pub ties: HashMap<usize, Vec<Stand>>,
    pub shrubs: HashMap<usize, Vec<Stand>>,
    /// All of them by the place of their centre, with their size (half the diagonal).
    spots: HashMap<[i32; 3], Vec<([f32; 3], f32, Stand)>>,
}

fn cell(p: [f32; 3]) -> [i32; 3] {
    p.map(|v| (v / CELL).floor() as i32)
}

impl Stands {
    /// The meshes of about this size whose centre lies within `off` of `p`.
    pub(in crate::viewer) fn near(&self, p: [f32; 3], size: f32, off: f32) -> impl Iterator<Item = &Stand> {
        let (a, b) = (cell(p.map(|v| v - off)), cell(p.map(|v| v + off)));
        (a[0]..=b[0]).flat_map(move |x| (a[1]..=b[1]).flat_map(move |y| (a[2]..=b[2]).map(move |z| [x, y, z])))
            .filter_map(|c| self.spots.get(&c)).flatten()
            .filter(move |(c, s, _)| *s > 0.35 * size && *s < 3.0 * size && norm(std::array::from_fn(|k| c[k] - p[k])) < off)
            .map(|x| &x.2)
    }
}

impl LayerSet {
    pub(in crate::viewer) fn stands(&self) -> Stands {
        let mut own: HashMap<usize, Vec<Stand>> = HashMap::new();
        let mut out = Stands::default();
        for (layer, b) in self.layers.iter().enumerate() {
            for (run, r) in b.runs.iter().enumerate() {
                for j in r.start as usize..r.end as usize {
                    let Some(&Some((_, _, piece))) = b.inventory.placements.get(j) else { continue };
                    let (stand, (c, x)) = ((layer as u32, run as u32), b.boxes[j]);
                    out.spots.entry(cell(c)).or_default().push((c, norm(x), stand));
                    if piece != u32::MAX as usize { own.entry(piece).or_default().push(stand); }
                }
            }
        }
        for (i, piece) in &self.resident.ties {
            if let Some(l) = own.get(piece) { out.ties.insert(*i, l.clone()); }
        }
        for (i, piece) in &self.resident.shrubs {
            if let Some(l) = own.get(piece) { out.shrubs.insert(*i, l.clone()); }
        }
        out
    }

    /// Does the scene draw it from here (vegetation setting, reach of the extra plants)?
    pub(in crate::viewer) fn stand_shown(&self, s: &Stand, eye: [f32; 3]) -> bool {
        let level = crate::viewer::vegfx::want();
        self.layers.get(s.0 as usize).and_then(|b| b.runs.get(s.1 as usize)).is_some_and(|r| {
            level >= r.low && level <= r.high && norm(std::array::from_fn(|k| r.center[k] - eye[k])) <= r.distance + r.radius
        })
    }
}
