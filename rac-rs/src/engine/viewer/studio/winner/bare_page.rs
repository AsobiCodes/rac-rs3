//! A page that got a loose picture (page_pics.rs) loses what belonged to its old one: the material plate, which would be drawn over the new
//! picture with its own colour and relief, the small relief of its material, and the held edge on every side where the new picture repeats (held, it shows as a blurred
//! band along each joint). RAC_TUNE page_bare=1; 0 = both stay. A plate that carries lamps (two bits choose their colour) stays for their light
//! alone: host covering.rs draws neither its colour nor its relief on a page with a new picture. page_lamps=0: it goes like the others.
use super::backend::Data;
/// Plate, mirrored, repeated, depth, light: bits of the page's word in `style`.
const PLATE:u32=0x1fff_c000;
const NUMBER:u32=0xf<<14;
/// Trim with a finish of its own keeps two of these bits for it.
const TRIM:u32=1<<30;
/// The colour of the plate's lamps, 0 = none.
fn lamps(v:u32)->u32 {if v&NUMBER!=0 && v&TRIM==0 {(v>>27)&3} else {0}}

/// Whether the picture runs on from right to left and from bottom to top: the step across the joint against the steps inside.
fn repeats(rgba:&[u8],side:usize)->[bool;2] {
    let step=|across:bool,a:usize,b:usize|->f32 {
        (0..side).map(|i| {
            let at=|k:usize|if across {4*(i*side+k)} else {4*(k*side+i)};
            (0..3).map(|c|f32::from(rgba[at(a)+c].abs_diff(rgba[at(b)+c]))).sum::<f32>()
        }).sum::<f32>()/(3*side) as f32
    };
    [true,false].map(|across|{
        let inside=(1..32).map(|k|{let x=k*side/32;step(across,x-1,x)}).sum::<f32>()/31.;
        step(across,side-1,0)<=3.*inside+2.
    })
}
/// One line a level: its pages whose plate has lamps (page, colour).
pub(super) fn list(g:&Data) {
    let Some(style)=g.get("style").and_then(|s|s.get(192..)) else {return;};
    let n=g.get("pages").map_or(0,|p|p.len()/32);
    let found:Vec<_>=style.chunks_exact(4).take(n).enumerate().filter_map(|(page,w)| {
        let lamp=lamps(u32::from_le_bytes(w.try_into().unwrap()));
        (lamp!=0).then(||format!("{page}:{lamp}"))
    }).collect();
    eprintln!("winner: pages with lamps in their plate: {}",if found.is_empty() {"none".into()} else {found.join(" ")});
}
pub(super) fn strip(g:&mut Data,page:usize,rgba:&[u8],side:usize) {
    if crate::devtune::f32("page_bare",1.)<0.5 || rgba.len()<4*side*side {return;}
    // Without the mark below the plate would be drawn whole.
    let row=g.get("pages").and_then(|p|p.get(32*page+28..32*page+32)).map_or(-1.,|w|f32::from_le_bytes(w.try_into().unwrap()));
    let markable=row>=0. && (row.fract()==0. || row.fract()==0.125);
    let mut kept=false;
    if let Some(w)=g.get_mut("style").and_then(|s|s.get_mut(192+4*page..196+4*page)) {
        let v=u32::from_le_bytes((&*w).try_into().unwrap());
        if v&NUMBER!=0 && v&TRIM==0 {
            let (plate,lamp)=(((v&NUMBER)>>14)-1,lamps(v));
            if lamp!=0 && markable && crate::devtune::f32("page_lamps",1.)>0.5 {
                kept=true;
                eprintln!("winner: page {page} keeps only the lamps (colour {lamp}) of plate {plate} of its old picture");
            } else {
                w.copy_from_slice(&(v&!PLATE).to_le_bytes());
                eprintln!("winner: page {page} loses plate {plate} of its old picture, lamps {lamp}");
            }
        }
    }
    // One eighth in the row number: the small relief and the overlay of its material stay off it (host covering.rs), and the picture keeps
    // its own colour (host own_colour.rs), so also without a material.
    if let Some(w)=g.get_mut("pages").and_then(|p|p.get_mut(32*page+28..32*page+32)) {
        let v=f32::from_le_bytes((&*w).try_into().unwrap());
        if (v>=1. || kept || (v>=0. && crate::devtune::f32("own_colour",1.)>0.5)) && v.fract()==0. {w.copy_from_slice(&(v+0.125).to_le_bytes());}
    }
    let Some(w)=g.get_mut("pages").and_then(|p|p.get_mut(32*page+12..32*page+16)) else {return;};
    let v=f32::from_le_bytes((&*w).try_into().unwrap());
    if !(-98. ..=-96.).contains(&v) || v.fract()!=0. {return;}
    let held=(-95.-v) as u32;
    let on=repeats(rgba,side);
    let left=held&!(u32::from(on[0])|u32::from(on[1])<<1);
    w.copy_from_slice(&(if left==0 {0.} else {-95.-left as f32}).to_le_bytes());
    eprintln!("winner: page {page} was held at its edges ({held}), now {left}");
}
