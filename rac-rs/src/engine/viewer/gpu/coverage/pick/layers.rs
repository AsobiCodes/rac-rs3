//! Opt-in CPU probe for the exact affine last submitted for each tie.
//! Intersect the reference triangles. Report the expected batch separately:
//! GPU hysteresis, alpha, occlusion and inserted LOD geometry are not read back.
use super::{Kept, Packet, V, cross, dot, hit, sub};
use std::collections::HashMap;

pub(super) type Writes=HashMap<usize,(Option<usize>,[f32;19])>;

impl Kept {
    pub(in crate::viewer::gpu::coverage) fn note(&mut self,id:u32,tie:Option<usize>,row:[f32;19]){
        if let Some(writes)=&mut self.layers {writes.insert(id as usize,(tie,row));}
    }
}

fn batch(packet:&Packet,id:usize,m:&[f32;24],eye:V)->(usize,usize){
    let source=&packet.rows[id];
    let (base,n)=if source[22]==3. {packet.moved.get(&(source[15] as usize)).copied()}else{None}
        .unwrap_or((source[15] as usize,source[22] as usize));
    let live=m[15] as usize;
    if n<2 || live!=base {return (base,live);}
    let h=[m[16],m[17],m[18]];
    if m[19]==300. && h.into_iter().fold(0.,f32::max)>=m[21] && packet.cuts.line(base)[2]>0 {
        return (base,base);
    }
    let off:V=std::array::from_fn(|k|((m[12+k]-eye[k]).abs()-h[k]).max(0.));
    let d=dot(off,off).sqrt()*if packet.paces>0. {packet.paces}else{1.};
    let mut limits=[m[20],m[21]];
    if packet.leaf_pace>0. && let Some((_,depths))=packet.leaves.iter().find(|p|p.0==id) {
        limits=depths.map(|v|if v<1e9 {v*packet.leaf_pace}else{v});
    }
    let step=if n<4 {
        (usize::from(d>=limits[0])+usize::from(d>=limits[1])).min(n-1)
    }else if d>=limits[1] {n-1}
    else if d>=limits[0] {n-2}
    else {
        let scale=super::super::error::scale(m);
        (1..n-2).rev().find(|&t|d>=scale*f32::from_bits(packet.cuts.line(base+n+t-1)[0])).unwrap_or(0)
    };
    (base,base+step)
}

pub(super) fn report(p:&Packet,writes:&Writes,eye:V,ray:V,at:[f32;2],class:&[String]){
    let g=&p.kept;
    let mut found=Vec::new();
    let mut rows=0;
    for (id,source) in p.rows.iter().enumerate(){
        let mut m=*source;
        let mut owner=None;
        if let Some(&(tie,row))=writes.get(&id){
            m[..19].copy_from_slice(&row);
            owner=tie;
        }else if m[22]==3. && let Some(&(base,_))=p.moved.get(&(m[15] as usize)){
            m[15]=base as f32;
        }
        let c=sub([m[12],m[13],m[14]],eye);
        let radius=dot([m[16],m[17],m[18]],[m[16],m[17],m[18]]).sqrt()+0.1;
        let off=cross(c,ray);
        if dot(off,off)>radius*radius*dot(ray,ray){continue;}
        let Some(&[start,solid,cut,_])=g.batches.get(source[15] as usize) else {continue};
        let Some(ix)=g.ix.get(start as usize..start as usize+solid as usize+cut as usize) else {continue};
        let place=|v:&[f32;8]|->V {
            std::array::from_fn(|r|m[4*r]*v[0]+m[4*r+1]*v[1]+m[4*r+2]*v[2]+m[4*r+3])
        };
        let mut any=false;
        for (face,t) in ix.chunks_exact(3).enumerate(){
            let (Some(a),Some(b),Some(c))=(g.v.get(t[0] as usize),g.v.get(t[1] as usize),g.v.get(t[2] as usize)) else {continue};
            let corners=[a,b,c];
            let Some((z,_))=hit(eye,ray,corners.map(place)) else {continue};
            if !z.is_finite(){continue;}
            if !any {rows+=1; any=true;}
            let n=found.partition_point(|other:&(f32,_,_,_,_,_,_)|other.0<=z);
            if n>=10 {continue;}
            let uv=corners.map(|v|[v[4],v[5]]);
            found.insert(n,(z,id,owner,m,face,face*3>=solid as usize,(a[3] as usize,uv)));
            found.truncate(10);
        }
    }
    eprintln!("PICK_LAYERS {at:?} {rows} placements, reference faces with live transforms, estimated LOD");
    for (z,id,tie,m,face,cut,(page,uv)) in found {
        let point:V=std::array::from_fn(|i|eye[i]+ray[i]*z);
        let (base,estimate)=batch(p,id,&m,eye);
        let current=m[15] as usize;
        let key=p.keys.iter().filter(|(_,index)|**index==page).map(|(&k,_)|k).min();
        let texture=g.pages.get(page);
        let active=p.picked(id);
        let swaps=p.replaced.get(&id);
        let name=class.get(id).map_or("?",String::as_str);
        eprintln!("PICK_LAYERS z={z:.5} at={point:.3?} id={id} {name} tie={tie:?} route_active={active} replacement={swaps:?} batch={current} expected={base} estimate={estimate} face={face} cut={cut} page={page} key={key:x?} material={texture:.3?} uv={uv:.4?}");
    }
}
