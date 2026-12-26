//! A thin soft sheet of the disc (blown sand) with solid things on it (stones) came into the new scenery as a closed square plate with those
//! things. The bodies are named by `Looks::soft_plates`; here every page of such a body that is one level plate loses its faces, the rest
//! stays, and the older renderer draws the disc's sheet (`p5/own.rs` Sheets). RAC_TUNE soft_sheets, as there.
use super::backend::Data;
use std::collections::{BTreeMap,BTreeSet};
type V=[f32;3];

pub(super) fn apply(level:usize,g:&mut Data) {
    let named=(crate::looks::get().soft_plates)(level);
    if named.is_empty() || crate::devtune::f32("soft_sheets",1.)<0.5 {return;}
    match cut(named,g) {
        Some((bodies,faces,pages)) if faces>0=>eprintln!("soft sheet: {faces} faces of the closed plates taken out of {bodies} bodies, pages {pages:?}"),
        _=>eprintln!("soft sheet: map {level}: no closed plate found in {named:?}, the squares stay"),
    }
}
fn cut(named:&[(&str,usize)],g:&mut Data)->Option<(usize,usize,BTreeSet<usize>)> {
    let table=std::str::from_utf8(g.get("instances.tsv")?).ok()?;
    let rows:Vec<[f32;24]>=bytemuck::pod_collect_to_vec(&g["instances"][..g["instances"].len()/96*96]);
    let batches:Vec<[u32;4]>=bytemuck::pod_collect_to_vec(&g["batches"][..g["batches"].len()/16*16]);
    // One placement of every batch: its turn says what is level.
    let mut first:BTreeMap<usize,usize>=BTreeMap::new();
    let mut bodies=0;
    for (id,line) in table.lines().skip(1).enumerate() {
        let mut c=line.split_whitespace().skip(1);
        let (Some(asset),Some(mesh))=(c.next(),c.next().and_then(|m|m.parse::<usize>().ok())) else {continue;};
        if !named.contains(&(asset,mesh)) {continue;}
        let Some(row)=rows.get(id) else {continue;};
        bodies+=1;
        let k=row[15] as usize;
        for b in k..k+(row[22] as usize).max(1) {first.entry(b).or_insert(id);}
    }
    let mut index:Vec<u32>=bytemuck::pod_collect_to_vec(&g["indices"][..g["indices"].len()/4*4]);
    let vertex=&g["vertices"];
    let read=|i:u32,at:usize|vertex.get(i as usize*32+4*at..i as usize*32+4*at+4).map(|b|f32::from_le_bytes([b[0],b[1],b[2],b[3]]));
    let (mut gone,mut pages)=(0,BTreeSet::new());
    for (b,id) in first {
        let (Some(&[start,solid,holes,_]),row)=(batches.get(b),&rows[id]) else {continue;};
        let Some(part)=index.get_mut(start as usize..(start+solid+holes) as usize) else {continue;};
        let place=|i:u32|->Option<V> {
            let p=[read(i,0)?,read(i,1)?,read(i,2)?];
            Some(std::array::from_fn(|r|(0..3).map(|c|row[4*r+c]*p[c]).sum()))
        };
        // Per page: area, and the part of it that is seen from above.
        let mut sum:BTreeMap<usize,[f32;2]>=BTreeMap::new();
        for t in part.chunks_exact(3) {
            let (Some(p),Some(q),Some(r),Some(page))=(place(t[0]),place(t[1]),place(t[2]),read(t[0],3)) else {continue;};
            let n=crate::viewer::own_shape::cross(std::array::from_fn(|k|q[k]-p[k]),std::array::from_fn(|k|r[k]-p[k]));
            let e=sum.entry(page as usize).or_default();
            e[0]+=0.5*(n[0]*n[0]+n[1]*n[1]+n[2]*n[2]).sqrt();
            e[1]+=0.5*n[2].abs();
        }
        let ground=4.*row[16]*row[17];
        let plates:BTreeSet<usize>=sum.into_iter().filter(|(_,a)|a[1]>0.9*a[0] && a[0]>0.3*ground).map(|(p,_)|p).collect();
        for t in part.chunks_exact_mut(3) {
            if read(t[0],3).is_some_and(|p|plates.contains(&(p as usize))) {t[1]=t[0];t[2]=t[0];gone+=1;}
        }
        pages.extend(plates);
    }
    if gone>0 {g.insert("indices".into(),bytemuck::cast_slice(&index).to_vec());}
    Some((bodies,gone,pages))
}
