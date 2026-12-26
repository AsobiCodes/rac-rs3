//! Static material attachments for the private landscape pack. The common
//! surface atlas is mip-major. Insert the finishing layers just before the
//! geology tail so all original relief indices and geological offsets survive.
use super::backend::Data;
use std::path::Path;
const STRIDE:usize=1_398_100;
const BLOCK:usize=4*STRIDE;
const MARK:usize=8_738_000;

fn word(b:&[u8],i:usize)->Option<usize>{
    Some(u32::from_le_bytes(b.get(i..i+4)?.try_into().ok()?) as usize)
}
fn add_layers(lib:&mut Vec<u8>,images:&[u8],limit:usize)->Option<()> {
    let n=word(lib,8)?;
    if n<=4 || n+4>limit || images.len()!=BLOCK || 16+STRIDE*n!=lib.len() ||
        word(lib,0)?!=512 || word(lib,4)?!=512 || word(lib,12)?!=10 {return None;}
    let mut read=lib.len();
    let mut ink=BLOCK;
    lib.try_reserve_exact(ink).ok()?;
    lib.resize(read+ink,0);
    for mip in (0..10).rev() {
        let step=4*(512usize>>mip).pow(2);
        read-=n*step;
        ink-=4*step;
        let at=read+ink;
        let keep=(n-4)*step;
        lib.copy_within(read+keep..read+step*n,at+step*n);
        lib.copy_within(read..read+keep,at);
        lib[at+keep..at+step*n].copy_from_slice(&images[ink..ink+step*4]);
    }
    lib[8..12].copy_from_slice(&((n+4) as u32).to_le_bytes());
    Some(())
}
pub(super) fn apply(dir:&Path,lib:&mut Vec<u8>,g:&mut Data,limit:usize)->Option<()>{
    let path=dir.join("masonry.bin");
    if !crate::slim::is_file(&path) {return Some(());}
    if crate::slim::size(&path).ok()?>(BLOCK+MARK+16412) as u64{return None;}
    let b=crate::slim::read(path).ok()?;
    let count=word(&b,12)?;
    let mark=word(&b,20)?;
    if b.get(..8)?!=b"MASON080" || count>2048 || word(&b,16)?!=BLOCK ||
        (mark!=0 && mark!=MARK) || b.len()!=28+8*count+BLOCK+mark ||
        word(&b,24)?!=crc32fast::hash(&b[28..]) as usize ||
        word(&b,8)?!=crc32fast::hash(g.get("pages")?) as usize {return None;}
    let (keys,tail)=b[28..].split_at(8*count);
    let (layers,art)=tail.split_at(BLOCK);
    let mut impact=None;
    let mut last=None;
    for key in keys.chunks_exact(8){
        let k=word(key,0)?;let role=word(key,4)?;
        if k>=2048 || last.is_some_and(|j|j>=k){return None;}
        last=Some(k);
        let pg=g.get_mut("pages")?.get_mut(k*32..k*32+32)?;
        let material=f32::from_le_bytes(pg[12..16].try_into().ok()?);
        if role==87 && material== -79. {
            // Same stone, with an independent plant density in the spare
            // blue bake lane. The panel-style bits still belong to emitters.
            pg[12..16].copy_from_slice(&(-78f32).to_le_bytes());
            continue;
        }
        if !(81..=85).contains(&role) || material!=0. {return None;}
        if role==85 {
            if mark!=MARK || impact.is_some() || pg[0..4]!=2f32.to_le_bytes(){return None;}
            impact=Some(f32::from_le_bytes(pg[4..8].try_into().ok()?) as usize);
        }
        pg[12..16].copy_from_slice(&(-(role as f32)).to_le_bytes());
    }
    if let Some(i)=impact{
        let at=i.checked_mul(MARK)?;
        g.get_mut("bank2")?.get_mut(at..at.checked_add(MARK)?)?.copy_from_slice(art);
    }
    add_layers(lib,layers,limit)?;
    eprintln!("studio: {} architectural material pages in {}",count,dir.display());
    Some(())
}
