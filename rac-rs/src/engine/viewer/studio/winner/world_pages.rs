//! A page number only has meaning together with its original room and
//! ordered page list. Look up before appending scenery layers. The first
//! 48 words of the style block precede the per-page material bitfields.
use std::collections::HashMap;
use std::path::PathBuf;
use super::backend::Data;

pub(super) fn read(level:usize,geometry:&Data,dir:Option<&std::path::Path>)->Option<HashMap<u32,u32>> {
    if crate::devtune::f32("winner_world_pages",0.)<0.5 {return None;}
    let path=dir.map(PathBuf::from).or_else(||std::env::var_os("RAC_STUDIO_RESPONSE").map(PathBuf::from))?.join("page_slots.tsv");
    if path.metadata().ok()?.len()>2<<20 {return None;}
    let table=std::fs::read_to_string(path).ok()?;
    let pages=geometry.get("pages")?;
    let style=geometry.get("style")?;
    let crc=crc32fast::hash(pages);
    let mut keys=HashMap::new();
    let mut prev=None;
    for line in table.lines().skip(1) {
        let mut v=line.split('\t');
        if v.next()?.parse::<usize>().ok()?!=level {continue;}
        if u32::from_str_radix(v.next()?,16).ok()?!=crc {return None;}
        let key=u32::from_str_radix(v.next()?,16).ok()?;
        let index=v.next()?.parse::<usize>().ok()?;
        let mask=v.next()?.parse::<u32>().ok()?;
        if index>=pages.len()/32 || index!=keys.len() || index>=2048 || mask&128!=0 ||
            key>=0x200000 || prev.is_some_and(|p|key<=p) {return None;}
        let off=(48+index)*4;
        let actual=u32::from_le_bytes(style.get(off..off+4)?.try_into().ok()?);
        if actual&mask!=mask || actual&128!=0 {return None;}
        keys.insert(key,index as u32);
        prev=Some(key);
    }
    (!keys.is_empty()).then_some(keys)
}
