//! A flat picture laid on the ground (a trodden path with a soft edge) against the carpet of moss that our lawns wear. The game puts the
//! picture two centimetres over its flat lawn; the carpet has waves of its own, so along every crest it came out through the picture: thin
//! green strips across the path at even distances, seen only flat over the ground. Here the picture is lifted clear of the highest crest
//! under it when the map is read. Holds for every map. RAC_TUNE plate_clear=0: as it was; plate_log=1 names every such picture.
use super::V;
use scene_winner::Data;
use std::collections::HashMap;

/// Metres: how far the picture is put over the highest crest, and how far off a carpet may be and still belong to it.
const CLEAR:f32=0.004;
const NEAR:f32=0.03;
/// Half the height of a body that is only a picture on the ground, and the least half width.
const FLAT:f32=0.15;
const WIDE:f32=0.7;
/// Share of the carpet's points that have to lie under the picture: a carpet that lies over it as a whole is meant to.
const UNDER:f32=0.2;
/// Side of a cell of the search (metres).
const CELL:f32=1.;
/// The mark of the carpet's points (visibility.wgsl `herbarium`).
pub(super) const CARPET:u8=91;

pub(super) type Row=[f32;24];
pub(super) fn place(m:&Row,p:&[f32;8])->V {std::array::from_fn(|r|m[4*r]*p[0]+m[4*r+1]*p[1]+m[4*r+2]*p[2]+m[4*r+3])}
fn cell(x:f32)->i32 {(x/CELL).floor() as i32}
/// Height of a triangle over a place of the ground.
pub(super) fn height(t:&[V;3],x:f32,y:f32)->Option<f32> {
    let side=|a:&V,b:&V|(b[0]-a[0])*(y-a[1])-(b[1]-a[1])*(x-a[0]);
    let s=[side(&t[1],&t[2]),side(&t[2],&t[0]),side(&t[0],&t[1])];
    if !(s.iter().all(|&x|x>=0.) || s.iter().all(|&x|x<=0.)) {return None;}
    let sum=s[0]+s[1]+s[2];
    (sum.abs()>1e-6).then(||(s[0]*t[0][2]+s[1]*t[1][2]+s[2]*t[2][2])/sum)
}
pub(super) struct Read<'a> {pub(super) v:&'a [[f32;8]],ix:&'a [u32],pub(super) batches:Vec<[u32;4]>,pub(super) rows:Vec<Row>}
impl<'a> Read<'a> {
    pub(super) fn new(g:&'a Data)->Option<Self> {
        Some(Self{v:bytemuck::try_cast_slice(g.get("vertices")?).ok()?,ix:bytemuck::try_cast_slice(g.get("indices")?).ok()?,
            batches:g.get("batches")?.chunks_exact(16).map(bytemuck::pod_read_unaligned).collect(),
            rows:g.get("instances")?.chunks_exact(96).map(bytemuck::pod_read_unaligned).collect()})
    }
    pub(super) fn forms(&self,m:&Row)->std::ops::Range<usize> {let k=m[15] as usize;k..k+(m[22] as usize).max(1)}
    /// The points of the cut pictures of a batch, or of all of it.
    pub(super) fn points(&self,k:usize,all:bool)->&'a [u32] {
        let Some([start,solid,cut,_])=self.batches.get(k).map(|b|b.map(|x|x as usize)) else{return &[]};
        self.ix.get(if all {start} else {start+solid}..start+solid+cut).unwrap_or(&[])
    }
    pub(super) fn carpet(&self,k:usize)->bool {
        self.points(k,false).first().and_then(|&i|self.v.get(i as usize)).is_some_and(|c|c[7].to_le_bytes()[3]==CARPET)
    }
    pub(super) fn face(&self,m:&Row,t:&[u32])->Option<[V;3]> {
        let mut f=[[0.;3];3];
        for (f,&i) in f.iter_mut().zip(t) {*f=place(m,self.v.get(i as usize)?);}
        let n=super::cross(super::sub(f[1],f[0]),super::sub(f[2],f[0]));
        let len=super::dot(n,n).sqrt();
        (len>1e-3 && n[2].abs()>0.985*len).then_some(f)
    }
}
/// What the carpet does under one picture.
#[derive(Clone,Copy)]
struct Meet {top:f32,low:f32,points:u32,under:u32}

fn meets(r:&Read,plates:&[(usize,[V;3])],carpet:&[bool])->HashMap<usize,Meet> {
    let mut at:HashMap<[i32;2],Vec<u32>>=HashMap::new();
    for (n,(_,f)) in plates.iter().enumerate() {
        let span=|k:usize|{let (a,b)=f.iter().fold((f32::MAX,f32::MIN),|s,p|(s.0.min(p[k]),s.1.max(p[k])));cell(a)..=cell(b)};
        for x in span(0) {for y in span(1) {at.entry([x,y]).or_default().push(n as u32);}}
    }
    let mut out:HashMap<usize,Meet>=HashMap::new();
    for m in r.rows.iter().filter(|m|m[23]>=0.) {
        let forms=r.forms(m);
        if !forms.clone().any(|k|carpet.get(k).copied().unwrap_or(false)) {continue;}
        // Its box first: most of a lawn has no path near it.
        let span=|k:usize|cell(m[12+k]-m[16+k])..=cell(m[12+k]+m[16+k]);
        let (xs,ys)=(span(0),span(1));
        if !at.keys().any(|c|xs.contains(&c[0]) && ys.contains(&c[1])) {continue;}
        for k in forms.filter(|&k|carpet.get(k).copied().unwrap_or(false)) {
            let mut ix=r.points(k,false).to_vec();
            ix.sort_unstable();ix.dedup();
            for i in ix {
                let Some(c)=r.v.get(i as usize) else{continue};
                let p=place(m,c);
                for &n in at.get(&[cell(p[0]),cell(p[1])]).into_iter().flatten() {
                    let (row,f)=&plates[n as usize];
                    let Some(d)=height(f,p[0],p[1]).map(|z|p[2]-z).filter(|d|d.abs()<=NEAR) else{continue};
                    let e=out.entry(*row).or_insert(Meet{top:f32::MIN,low:f32::MAX,points:0,under:0});
                    e.top=e.top.max(d);e.low=e.low.min(d);e.points+=1;e.under+=u32::from(d<0.);
                }
            }
        }
    }
    out
}
/// The points that have to rise, with the way in the body's own measure; how many pictures; the largest way in metres.
fn moves(g:&Data,log:bool)->Option<(Vec<(u32,V)>,usize,f32)> {
    let r=Read::new(g)?;
    let carpet:Vec<bool>=(0..r.batches.len()).map(|k|r.carpet(k)).collect();
    if !carpet.contains(&true) {return None;}
    let mut plates=Vec::new();
    for (row,m) in r.rows.iter().enumerate().filter(|(_,m)|m[23]>=0. && m[18]<=FLAT && m[16]>=WIDE && m[17]>=WIDE) {
        let k=m[15] as usize;
        if carpet.get(k).copied().unwrap_or(true) {continue;}
        plates.extend(r.points(k,false).chunks_exact(3).filter_map(|t|r.face(m,t)).map(|f|(row,f)));
    }
    if plates.is_empty() {return None;}
    // By body: a picture that lies at several places rises everywhere by its worst place.
    let mut up:HashMap<usize,(f32,usize)>=HashMap::new();
    for (row,e) in meets(&r,&plates,&carpet) {
        let m=&r.rows[row];
        let lifts=e.top>-CLEAR && e.under as f32>=UNDER*e.points as f32;
        if log {eprintln!("PLATE placement {row} (batch {}) at {:.1?}: carpet {:.1} to {:.1} mm from it, {} of {} points under it, lifted {lifts}",m[15],&m[12..15],e.low*1000.,e.top*1000.,e.under,e.points);}
        if lifts {let old=up.entry(m[15] as usize).or_insert((0.,row));if e.top+CLEAR>old.0 {*old=(e.top+CLEAR,row);}}
    }
    let mut out=Vec::new();
    let mut far=0f32;
    for (d,row) in up.values() {
        let m=&r.rows[*row];
        let size=m[0]*m[0]+m[4]*m[4]+m[8]*m[8];
        if size<1e-12 {continue;}
        far=far.max(*d);
        let way:V=std::array::from_fn(|k|m[8+k]*d/size);
        let mut ix:Vec<u32>=r.forms(m).flat_map(|k|r.points(k,true)).copied().collect();
        ix.sort_unstable();ix.dedup();
        out.extend(ix.into_iter().map(|i|(i,way)));
    }
    out.sort_unstable_by_key(|m|m.0);
    Some((out,up.len(),far))
}
/// Before anything else reads the packet's bodies.
pub(super) fn clear(g:&mut Data) {
    if crate::devtune::f32("plate_clear",1.)<0.5 {return;}
    let began=std::time::Instant::now();
    let Some((list,bodies,far))=moves(g,crate::devtune::f32("plate_log",0.)>0.5) else{return};
    let Some(v)=g.get_mut("vertices") else{return};
    for (i,d) in &list {super::shift(v,*i,d);}
    eprintln!("winner: pictures on the ground that the carpet of moss came through: {bodies} lifted, up to {:.1} mm, {:.2} s",far*1000.,began.elapsed().as_secs_f32());
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A path of 4 x 4 m at height `z` on a carpet whose points stand at +-7 mm.
    fn ground(z:f32)->Data {
        let mut v:Vec<[f32;8]>=Vec::new();
        let mut ix:Vec<u32>=Vec::new();
        let mark=|w:u8|f32::from_le_bytes([0,0,127,w]);
        for (x,y) in [(-2.,-2.),(2.,-2.),(2.,2.),(-2.,2.)] {v.push([x,y,z,1.,0.,0.,0.,mark(0)]);}
        ix.extend([0,1,2,0,2,3]);
        for n in 0..100 {
            let (x,y)=((n%10) as f32*0.38-1.7,(n/10) as f32*0.38-1.7);
            v.push([x,y,if n%2==0 {0.007} else {-0.007},2.,0.,0.,0.,mark(CARPET)]);
        }
        for n in 4..102 {ix.extend([n,n+1,n+2]);}
        let row=|first:f32|->Row {let mut m=[0.;24];m[0]=1.;m[5]=1.;m[10]=1.;m[15]=first;m[16]=2.;m[17]=2.;m[18]=0.05;m[22]=1.;m};
        let batches=[[0u32,0,6,0],[6,0,294,0]];
        Data::from([("vertices".into(),bytemuck::cast_slice(&v).to_vec()),("indices".into(),bytemuck::cast_slice(&ix).to_vec()),
            ("batches".into(),bytemuck::cast_slice(&batches).to_vec()),("instances".into(),bytemuck::cast_slice(&[row(0.),row(1.)]).to_vec())])
    }
    #[test]
    fn a_path_lies_over_the_crests_of_its_carpet() {
        let (list,bodies,far)=moves(&ground(0.),false).unwrap();
        assert_eq!((list.len(),bodies),(4,1));
        assert!((far-0.011).abs()<1e-5 && (list[0].1[2]-0.011).abs()<1e-5);
        // Far enough over it already, or wholly under it: stays.
        assert!(moves(&ground(0.02),false).unwrap().0.is_empty());
        assert!(moves(&ground(-0.01),false).unwrap().0.is_empty());
    }
}
