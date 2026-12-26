//! Some annular light fixtures use two lens pages with no emissive response.
//! Their light comes from the original vertex and material layers. Keep the
//! entire ring together, subject to the same placement check as a recess.
use super::backend::SceneInputs;

pub(super) fn passive_pair(input: &SceneInputs, indices: &[u8]) -> bool {
    let vertices = &input.geometry["vertices"];
    let pages = &input.geometry["pages"];
    let room = &input.room["lights.bin"];
    let scalar = |p: &[u8]| f32::from_le_bytes(p[..4].try_into().unwrap());
    let mut first = None;
    let mut paired = false;
    for ix in indices.chunks_exact(4) {
        let v = u32::from_le_bytes(ix.try_into().unwrap()) as usize;
        let Some(id) = vertices.get(v*32+12..v*32+16) else {return false};
        let slot = scalar(id) as usize;
        let Some(page) = pages.chunks_exact(32).nth(slot) else {return false};
        if scalar(&page[8..]) != 7. {return false;}
        let row = scalar(&page[28..]) as u32 & 65535;
        if row != 0 {
            let at = (1040 + row as usize * 5 + 2) * 16;
            if room.get(at..at+4).map(scalar) != Some(0.) {return false;}
        }
        paired |= *first.get_or_insert(slot) != slot;
    }
    paired
}

pub(super) fn thin_disc(mut extent: [f32; 3]) -> bool {
    extent.sort_unstable_by(f32::total_cmp);
    extent[0] < extent[1] * 0.05 && extent[1] >= extent[2] * 0.98
}
