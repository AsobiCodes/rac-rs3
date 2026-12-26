//! Pages made for the disc's own pieces (own.rs) that no loose picture dresses: they show the disc's picture under the disc's corner colours, so
//! the rooms' hand-made tints, set for our own pictures, must stay off them (grey brown walls in the teal sewers of R&C3's Aquatos, save 0080),
//! and the picture is the one of the active texture packs where they have it: the older renderer, which drew such a piece a second time over
//! ours, used that one. RAC_TUNE disc_pages=0 = the bare picture of the disc under the rooms' tints.
use crate::viewer::own_shape::{Own,Picture};
use std::{collections::HashMap,path::Path};

fn on()->bool {crate::devtune::f32("disc_pages",1.)>0.5}
/// The row number of such a page: one eighth = the picture keeps its own colour (bare_page.rs, host own_colour.rs).
pub(super) fn row(plain:f32)->f32 {
    if on() && plain>=0. && plain.fract()==0. && crate::devtune::f32("own_colour",1.)>0.5 {plain+0.125} else {plain}
}
/// Finer pictures for the pages `made`. Those with a loose picture get it later (page_pics.rs `own`).
pub(super) fn pictures(dir:&Path,level:usize,own:&Own,made:&[u32])->HashMap<u32,Picture> {
    if made.is_empty() {return HashMap::new();}
    let drawn=super::page_pics::keys(dir);
    let bare:Vec<u32>=made.iter().copied().filter(|k|!drawn.contains(k)).collect();
    let found=if on() {crate::texpack::prepared::world_pictures(level,&bare)} else {Vec::new()};
    // Several hundred points are enough on pieces that share one bank with the rest of the map: the middle one.
    let side=super::page_pics::SIDE[1];
    let out:HashMap<u32,Picture>=found.into_iter().filter_map(|(k,t)| {
        let old=own.pictures.get(&k)?;
        if t.w.min(t.h)<=old.w.min(old.h) || t.rgba.len()!=t.w*t.h {return None;}
        let mut t=if t.w.min(t.h)>side {crate::texpack::extra_grass::box_to(&t,side,side)} else {t};
        // Closed on the disc stays closed.
        if old.rgba.iter().all(|p|p[3]==255) {for p in &mut t.rgba {p[3]=255;}}
        Some((k,Picture{w:t.w,h:t.h,rgba:t.rgba}))
    }).collect();
    eprintln!("original shape: map {level}: {} pictures of the disc's pieces: {} drawn anew, {} from the texture packs, {} as on the disc {:x?}",
        made.len(),made.len()-bare.len(),out.len(),bare.len()-out.len(),bare.iter().filter(|k|!out.contains_key(k)).take(12).collect::<Vec<_>>());
    out
}
