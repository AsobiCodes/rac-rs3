//! Reuse validated equipment between palette changes. The allocator,
//! descriptor checks and motion reset all run for every replacement.
use super::{Entry, Live, resident::Resident};
use crate::viewer::profile;

// The packed joints are local indices. A longer palette always accepts
// those indices. For a shorter one require all active source influences
// to fit, even on unused corners. A failed proof takes the normal path.
pub(super) fn fits(a:&Live<'_>, old:usize, new:usize)->bool {
    new>=old || a.class.skin.iter().all(|s|
        (0..3).all(|k|s.weights[k]<=0.000001 || (s.joints[k] as usize)<new))
}

#[derive(Default)]
pub(super) struct Same {
    pub skin:bool,
    pub indices:Option<u64>,
}

// The caller checks that the original slot still owns this exact skin
// range after allocation. Compare final bytes including page, tint and
// palette base. The index stamp covers both raster and ray geometry.
pub(super) fn reuse(old:&Entry, bind:&Resident, indices:&[u32], hair:&[u32])->Same {
    let _span=profile::span("cast_warm_compare");
    let skin=bytemuck::cast_slice::<[f32;16],u8>(&old.bind[..])
        ==bytemuck::cast_slice::<[f32;16],u8>(&bind[..]);
    let same_indices=old.indices.as_slice()==indices && old.hair.as_slice()==hair;
    if skin {profile::span_add("cast_warm_skin_kb",bind.len() as f32/16.);}
    if same_indices {profile::span_add("cast_warm_indices",1.);}
    Same {skin, indices:same_indices.then_some(old.stamp)}
}
