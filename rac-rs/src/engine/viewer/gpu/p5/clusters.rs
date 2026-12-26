//! Visibility for a large mesh straddling a side plane. The file groups refer
//! to original face numbers. Check containment against the actual vertices,
//! then preserve the exact material and triangle order of the normal draw.
use super::{Bounds, Cursor, Matrix, Part, Path, Range, Vertex, tiers, visible::{Planes, outside}};
use std::collections::HashMap;
type Face = (usize, [u32;3]);
pub(super) type Map = HashMap<usize, Raw>;
pub(super) struct Raw { boxes: Vec<Bounds>, membership: Vec<usize> }
pub(super) struct Groups {
    boxes: Vec<Bounds>,
    spans: Vec<Vec<(usize,Range<u32>)>>,
}

pub(super) fn read(path:Option<&Path>, map:usize) -> Map {
    if crate::devtune::f32("scene_clip",0.)<0.5 {return Map::new();}
    path.and_then(|p| tiers::read(&p.with_extension("clip"))).and_then(|b| parse(&b,map)).unwrap_or_default()
}
fn parse(bytes:&[u8],map:usize) -> Option<Map> {
    let mut c=Cursor(bytes);
    if c.bytes(8)?!=b"P5CLIP01" || c.u()?!=map {return None;}
    let n=c.u()?;
    if n>32768 {return None;}
    c.bytes(32)?;
    let mut result=Map::new();
    for _ in 0..n {
        let (id,faces,groups)=(c.u()?,c.u()?,c.u()?);
        if faces==0 || faces>6_000_000 || groups==0 || groups>faces || faces*4+groups*28>c.0.len() {return None;}
        let mut membership=vec![usize::MAX;faces];
        let mut boxes=Vec::with_capacity(groups);
        for j in 0..groups {
            let (p,r)=(c.f::<3>()?,c.f::<3>()?);
            if r.iter().any(|x|*x<0.) {return None;}
            boxes.push(Bounds {lo:std::array::from_fn(|i|p[i]-r[i]),hi:std::array::from_fn(|i|p[i]+r[i])});
            let count=c.u()?;
            if count==0 || count>faces {return None;}
            for _ in 0..count {
                let slot=membership.get_mut(c.u()?)?;
                if *slot!=usize::MAX {return None;}
                *slot=j;
            }
        }
        if membership.contains(&usize::MAX) || result.insert(id,Raw {boxes,membership}).is_some(){return None;}
    }
    c.0.is_empty().then_some(result)
}
impl Raw {
    pub(super) fn remap(self,vs:&[Vertex],raw:&[Face],sorted:&[Face],part:&Part)->Option<Groups> {
        if raw.len()!=self.membership.len() {return None;}
        let mut map=HashMap::with_capacity(raw.len());
        for (&f,id) in raw.iter().zip(self.membership) {
            let b=self.boxes[id];
            for index in f.1 {
                let p=vs.get(index as usize)?.pos;
                if (0..3).any(|k| p[k]<b.lo[k] || p[k]>b.hi[k]) {return None;}
            }
            map.insert(f,id);
        }
        let mut at=0;
        let mut spans=Vec::with_capacity(part.spans.len());
        for (_,ix) in &part.spans {
            let mut list=Vec::<(usize,Range<u32>)>::new();
            for index in (ix.start..ix.end).step_by(3) {
                let group=*map.get(&sorted[at])?;
                at+=1;
                if let Some((_,r))=list.last_mut().filter(|(k,_)|*k==group) {r.end+=3;}
                else {list.push((group,index..index+3));}
            }
            spans.push(list);
        }
        Some(Groups {boxes:self.boxes,spans})
    }
}
impl Groups {
    pub(super) fn ranges(&self,ps:&Planes,t:Matrix,slot:usize,mut emit:impl FnMut(Range<u32>)) {
        let visible:Vec<_>=self.boxes.iter().map(|b| !outside(ps,b.transform(t))).collect();
        let mut run:Option<Range<u32>>=None;
        for (i,r) in &self.spans[slot] {
            if !visible[*i] {continue;}
            if let Some(tail)=run.as_mut().filter(|v|v.end==r.start) {tail.end=r.end;}
            else if let Some(completed)=run.replace(r.clone()) {emit(completed);}
        }
        if let Some(last)=run {emit(last);}
    }
}
