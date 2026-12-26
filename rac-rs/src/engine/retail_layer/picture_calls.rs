//! A direct effect survives only when this picture contains the matching
//! producer submission. Compare actual GS fixed-point vertices before offset.
use crate::gsfull::gs::Vtx;
use std::sync::Mutex;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Submission {
    pub prim: u64,
    pub texture: u64,
    pub colour: [u8; 4],
    pub corners: [u16; 4],
}
#[derive(Default)]
struct List {
    field: u64,
    draws: Vec<Submission>,
}
const N: usize = 64;
static LISTS: [Mutex<Option<List>>; N] = [const { Mutex::new(None) }; N];

pub fn begin(field: u64) {
    let mut slot = LISTS[field as usize % N]
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let l = slot.get_or_insert_with(Default::default);
    l.field = field;
    l.draws.clear();
}
pub fn record(field: u64, draw: Submission) -> bool {
    let mut slot = LISTS[field as usize % N]
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let Some(l) = slot.as_mut().filter(|l| l.field == field) else {
        return false;
    };
    if l.draws.len() >= 1024 {
        return false;
    }
    l.draws.push(draw);
    true
}
pub(super) fn allowed(field: u64, at: u64, tex: u64, vs: &[Vtx; 3]) -> bool {
    if !matches!(at, 0x144 | 0x154) {
        return false;
    }
    let slot = LISTS[field as usize % N]
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let Some(l) = slot.as_ref().filter(|l| l.field == field) else {
        return false;
    };
    l.draws.iter().any(|d| {
        if at != d.prim || (at == 0x154 && (d.texture ^ tex) & 0x1fff_ffff_ffff_ffff != 0) {
            return false;
        }
        let [x, y, r, b] = d.corners;
        let mut mask = 0u8;
        for v in vs {
            if v.rgba != d.colour {
                return false;
            }
            let i = match (v.x as u16, v.y as u16) {
                p if p == (x, y) => 1,
                p if p == (r, y) => 2,
                p if p == (x, b) => 4,
                p if p == (r, b) => 8,
                _ => return false,
            };
            mask |= i;
        }
        mask == 7 || mask == 14
    })
}
