//! Opt-in for the nine held rooms. No selection or packet writes.
use super::backend::{SceneInputs,WorldFinish};

pub(super) fn uses_world(level:usize) -> bool {
    matches!(level,7|9|11|12|14|17|21|22|26)
}

pub(super) fn configure(level:usize,input:&mut SceneInputs) -> Option<u32> {
    if !uses_world(level) {return None;}
    input.enable_world_response();
    eprintln!("winner: link35 world response map {level}");
    if level!=11 {return None;}
    // HOST35 materials, including the batch 12 deck repaint. Top mip SHA-256 prefixes verified during staging. Check the
    // actual imported texels too. Mips are layer-major, eight per page.
    let mut recess=None;
    for (slot,role,crc) in [
        (360,WorldFinish::SmoothPaint,0x84de31c2), // 11-B_kit-3
        (478,WorldFinish::Recess,0x03272889),      // 11-B_props-27
        (476,WorldFinish::Edge,0x941bb8ad),        // matching bevel
    ] {
        if top_crc(input,slot)==Some(crc) && input.set_world_finish(slot,role) {
            if matches!(role,WorldFinish::Recess) {recess=Some(slot);}
            eprintln!("winner: verified finish {slot} {role:?}");
        }
    }
    if crate::devtune::f32("winner_panel_packet",0.)>0.5
        && let Some(slot)=recess && input.slat_chart(slot) {
        eprintln!("winner: resident slat chart {slot}");
        return None;
    }
    recess
}

fn top_crc(input:&SceneInputs,slot:u32)->Option<u32>{
    let p=input.geometry.get("pages")?.chunks_exact(32).nth(slot as usize)?;
    let bank=f32::from_le_bytes(p[..4].try_into().ok()?) as usize;
    let layer=f32::from_le_bytes(p[4..8].try_into().ok()?) as usize;
    let width=*[128usize,512,1280].get(bank)?;
    let stride:usize=(0..8).map(|i|4*(width>>i).pow(2)).sum();
    let offset=layer.checked_mul(stride)?;
    let bank=input.geometry.get(&format!("bank{bank}"))?;
    Some(crc32fast::hash(bank.get(offset..offset.checked_add(4*width*width)?)?))
}
