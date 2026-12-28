//! The saved original array is made once. For a live slot past that
//! table, bindless::array_group repeats element zero through TEX_CAP.
//! Treat its alpha exactly like that of a direct draw using entry zero.
//! The live pack's texture for that same index may be entirely different.
use super::{Scene, propcut};
use crate::viewer::bindless;

pub(super) fn minimum(scene: &Scene, d: &super::Draw, slot: usize) -> Option<u8> {
    if slot == d.texture && slot < bindless::TEX_CAP as usize
        && crate::devtune::f32("shadow_plain", 0.) > 0.5
        && scene.shadow_original_len().is_some_and(|n| n <= slot && n != 0) {
        return scene.sun_alpha.first().copied();
    }
    scene.sun_alpha.get(d.texture).copied()
}

pub(super) fn split(
    scene: &Scene,
    list: &[(u32, u32, u32)],
    cut: bool,
    plain: bool,
    cut_l: &mut Vec<(u32, u32, u32)>,
    plain_l: &mut Vec<(u32, u32, u32)>,
) {
    let report = crate::devtune::f32("shadow_list", 0.) > 0.5;
    let active = cut && plain && crate::devtune::f32("shadow_plain", 0.) > 0.5;
    if !report && !active {
        return propcut::split(&scene.props.draws, &scene.sun_alpha, list, cut, plain, cut_l, plain_l);
    }
    let source_len = scene.shadow_original_len();
    let mut missing = 0u64;
    let mut known = 0u64;
    let mut common = 0u64;
    let mut first: Option<(u32, usize, u8, u8, Option<u8>, bool)> = None;
    cut_l.clear();
    plain_l.clear();
    for &(start, count, di) in list {
        let Some(d) = scene.props.draws.get(di as usize) else { continue };
        let fi = bindless::first_instance(d);
        let slot = (fi & 0xffff) as usize;
        let mut min = scene.sun_alpha.get(d.texture).copied();
        if slot == d.texture && slot < bindless::TEX_CAP as usize {
            if source_len.is_some_and(|n| n <= slot && n != 0) {
                missing += u64::from(count);
                if active { min = scene.sun_alpha.first().copied(); }
            }
            if report {
                let (lo, hi) = scene.tie_alpha.bound(slot);
                if lo == 255 { known += u64::from(count); }
                if scene.shadow_same(slot) { common += u64::from(count); }
                if first.is_none_or(|(size, ..)| count > size) {
                    first = Some((count,slot,lo,hi,min,scene.shadow_same(slot)));
                }
            }
        }
        if propcut::alpha_tested(cut, plain, min) {
            cut_l.push((start, count, fi));
        } else {
            plain_l.push((start, count, 0));
        }
    }
    if report {
        eprintln!("shadow alpha: {:?} {:?} {} {} {} {:?}", source_len, scene.sun_alpha.first(),
            missing / 3, known / 3, common / 3, first);
    }
}
