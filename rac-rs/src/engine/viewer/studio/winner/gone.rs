//! Whole bodies that an added piece replaces, named by their place: `gone.bin` in the piece's folder, rows of 24 bytes = middle and half
//! size of the old body's box in the world (6 f32), in the order of the piece's own placements. They come before the numbers of `remove`.
//! A number belongs to one base only, a place stays right with the next one. RAC_TUNE piece_gone=0 leaves the old bodies.
use super::backend::Data;
use std::{collections::HashSet,path::Path};

/// How badly two boxes fit; None: not the same body.
pub(super) fn off(row:&[f32;24],want:&[f32;6])->Option<f32> {
    let mut sum=0.;
    for k in 0..3 {
        let (middle,half)=((row[12+k]-want[k]).abs(),(row[16+k]-want[3+k]).abs());
        let room=0.12+0.22*want[3+k];
        if middle>room || half>room {return None;}
        sum+=(middle+half)/room;
    }
    Some(sum)
}
pub(super) fn find(dir:&Path,base:&Data,part:&mut Data) {
    if crate::devtune::f32("piece_gone",1.)<0.5 {return;}
    let Ok(bytes)=std::fs::read(dir.join("gone.bin")) else {return;};
    if bytes.len()%24!=0 || bytes.len()>1<<20 {eprintln!("winner: gone.bin of {} has a wrong size, nothing taken out",dir.display());return;}
    let rows:Vec<[f32;24]>=bytemuck::pod_collect_to_vec(&base["instances"][..base["instances"].len()/96*96]);
    let mut taken=HashSet::new();
    let mut ids:Vec<u8>=Vec::new();
    let want:Vec<[f32;6]>=bytemuck::pod_collect_to_vec(&bytes);
    for w in &want {
        let best=rows.iter().enumerate().filter(|(i,r)|r[23]>=0. && !taken.contains(i))
            .filter_map(|(i,r)|off(r,w).map(|o|(o,i))).min_by(|a,b|a.0.total_cmp(&b.0));
        match best {
            Some((_,i))=>{taken.insert(i);ids.extend_from_slice(&(i as u32).to_le_bytes());}
            None=>eprintln!("winner: {}: no old body at {:.2?}, half size {:.2?}",dir.display(),&w[..3],&w[3..]),
        }
    }
    eprintln!("winner: {} of {} old bodies found by their place",taken.len(),want.len());
    let old=part.entry("remove".into()).or_default();
    ids.extend_from_slice(old);
    *old=ids;
}
