//! Expand sparse view masks once per mesh, sharing index spans across instances.
//! Fall back to the paired non-directional middle if any record is incomplete.
use super::{Cursor, Part, Path, Range, tiers};
use std::collections::HashMap;
type Face = (usize, [u32;3]);
const N: usize=98;
pub(super) type Masks=HashMap<usize, Mask>;
pub(super) struct Mask { faces: usize, kept: usize, bits: Vec<u8> }
pub(super) fn read(path:Option<&Path>, map:usize, paired:bool) -> Masks {
    if !paired || crate::devtune::f32("scene_sectors",0.)<0.5 {return Masks::new();}
    path.and_then(|p|tiers::read(&p.with_extension("views")))
        .and_then(|b| parse(&b,map)).unwrap_or_default()
}
fn parse(bytes:&[u8],map:usize) -> Option<Masks> {
    let mut c=Cursor(bytes);
    if c.bytes(8)?!=b"P5VIEW01" || c.u()?!=map {return None;}
    let n=c.u()?;
    if n>32768 || c.u()?!=N {return None;}
    c.bytes(32)?; // paired and SHA-256 verified by the staging manifest
    let mut result=Masks::new();
    let mut added=0usize;
    for _ in 0..n {
        let (id,faces,kept)=(c.u()?,c.u()?,c.u()?);
        if faces==0 || kept==0 || kept>faces || faces>6_000_000 {return None;}
        added=added.checked_add(kept*N*12)?;
        if added>64<<20 {return None;}
        let bits=c.bytes(faces.div_ceil(8)*N)?.to_vec();
        if result.insert(id,Mask {faces,kept,bits}).is_some(){return None;}
    }
    c.0.is_empty().then_some(result)
}
impl Mask {
    pub(super) fn expand(&self,p:&mut Part,raw:&[Face],sorted:&[Face],indices:&mut Vec<u32>)->bool {
        if raw.len()!=self.faces || p.light.is_empty() || p.spans.is_empty() {return false;}
        let first=p.spans[0].1.start as usize;
        let mut lookup=HashMap::new();
        for ((m,f),ix) in sorted.iter().zip(indices[first..].chunks_exact(3)) {
            for j in 0..3 {lookup.insert((*m,f[j]),ix[j]);}
        }
        let slots:HashMap<_,_>=p.spans.iter().enumerate().map(|(i,(m,_))|(*m,i)).collect();
        let mut faces=Vec::with_capacity(self.faces);
        for &(mat,tri) in raw {
            let Some(&j)=slots.get(&mat) else {return false};
            let mut mapped=[0;3];
            for v in 0..3 {
                let Some(&k)=lookup.get(&(mat,tri[v])) else {return false};
                mapped[v]=k;
            }
            faces.push((j,mapped));
        }
        let mut packed=Vec::with_capacity(self.kept*N*3);
        let mut spans: Vec<Vec<Range<u32>>>=Vec::with_capacity(N);
        let mut groups=vec![Vec::<u32>::new();p.spans.len()];
        for mask in self.bits.chunks_exact(self.faces.div_ceil(8)) {
            let before=packed.len();
            for (f,(j,tri)) in faces.iter().enumerate() {
                if mask[f/8]&(1<<(f%8))!=0 {groups[*j].extend_from_slice(tri);}
            }
            let mut row=Vec::with_capacity(groups.len());
            for group in &mut groups {
                let begin=(indices.len()+packed.len()) as u32;
                packed.append(group);
                row.push(begin..(indices.len()+packed.len()) as u32);
            }
            if packed.len()-before!=self.kept*3 {return false;}
            spans.push(row);
        }
        indices.extend(packed);
        p.sectors=spans;
        true
    }
}
pub(super) fn nearest(d:[f32;3])->u8 {
    // Surface of a 5x5x5 cube. Iteration order is part of the file format.
    let mut best=(-2.,0);
    let mut k=0;
    for x in -2i32..=2 {for y in -2i32..=2 {for z in -2i32..=2 {
        if x.abs().max(y.abs()).max(z.abs())!=2 {continue;}
        let v=[x as f32,y as f32,z as f32];
        let score=(v[0]*d[0]+v[1]*d[1]+v[2]*d[2])/super::norm(v);
        if score>best.0 {best=(score,k);}
        k+=1;
    }}}
    best.1
}
