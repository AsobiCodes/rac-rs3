//! Faces of the level that an added piece replaces, taken out one by one: `cut.bin` beside pieces.txt. A block of ground often holds
//! two things (a wall of plants and a piece of a building); `remove` can only take the whole block. Rows of 40 bytes: number of the
//! placement (u32; 4294967295 = whichever block has a face there), then the three corners in the world (9 f32). RAC_TUNE piece_cut=0 leaves them.
//! A `cut.bin` in the folder of one piece goes with that piece.
use super::backend::Data;
use std::{collections::HashMap,path::Path};
type P=[f32;3];
fn sub(a:P,b:P)->P {std::array::from_fn(|i|a[i]-b[i])}
fn dot(a:P,b:P)->f32 {(0..3).map(|i|a[i]*b[i]).sum()}
fn cross(a:P,b:P)->P {[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
fn unit(a:P)->Option<P> {let l=dot(a,a).sqrt();(l>1e-7).then(||a.map(|x|x/l))}
/// One face to take out, ready for the question "does this middle lie on it".
struct Face {a:P,n:P,edges:[(P,P);3]}
impl Face {
    fn new(v:[P;3])->Option<Self> {
        let n=unit(cross(sub(v[1],v[0]),sub(v[2],v[0])))?;
        let edges=[0,1,2].map(|i|{let e=sub(v[(i+1)%3],v[i]);(v[i],unit(cross(n,e)).unwrap_or([0.;3]))});
        Some(Self{a:v[0],n,edges})
    }
    fn holds(&self,middle:P,n:P)->bool {
        dot(n,self.n).abs()>0.94 && dot(sub(middle,self.a),self.n).abs()<0.07 && self.edges.iter().all(|&(p,m)|dot(sub(middle,p),m)> -0.03)
    }
}
fn faces(bytes:&[u8])->HashMap<usize,Vec<Face>> {
    let mut out:HashMap<usize,Vec<Face>>=HashMap::new();
    for row in bytes.chunks_exact(40) {
        let f=|k:usize|f32::from_le_bytes(row[4+4*k..8+4*k].try_into().unwrap());
        let v=[0,1,2].map(|i|[f(3*i),f(3*i+1),f(3*i+2)]);
        if let Some(face)=Face::new(v) {out.entry(u32::from_le_bytes(row[..4].try_into().unwrap()) as usize).or_default().push(face);}
    }
    out
}
pub(super) fn apply(dir:&Path,g:&mut Data) {
    if crate::devtune::f32("piece_cut",1.)<0.5 {return;}
    let Ok(bytes)=std::fs::read(dir.join("cut.bin")) else {return;};
    if bytes.len()%40!=0 || bytes.len()>16<<20 {eprintln!("winner: cut.bin of {} has a wrong size, nothing cut",dir.display());return;}
    let list=faces(&bytes);
    let rows:Vec<[f32;24]>=bytemuck::pod_collect_to_vec(&g["instances"][..g["instances"].len()/96*96]);
    let batches:Vec<[u32;4]>=bytemuck::pod_collect_to_vec(&g["batches"][..]);
    let mut users:HashMap<usize,usize>=HashMap::new();
    for r in &rows {*users.entry(r[15] as usize).or_default()+=1;}
    let mut spans=Vec::new();
    for (&id,cut) in &list {
        let Some(row)=rows.get(id) else {continue;};
        let first=row[15] as usize;
        if users.get(&first)!=Some(&1) {continue;}
        for b in batches.iter().skip(first).take((row[22] as usize).max(1)) {spans.push((b[0] as usize,(b[1]+b[2]) as usize,row,cut));}
    }
    if let Some(cut)=list.get(&(u32::MAX as usize)) {
        let (mut lo,mut hi)=([f32::MAX;3],[f32::MIN;3]);
        for p in cut.iter().flat_map(|f|f.edges.map(|e|e.0)) {for k in 0..3 {lo[k]=lo[k].min(p[k]);hi[k]=hi[k].max(p[k]);}}
        for row in rows.iter().filter(|r|r[23]>=0. && (0..3).all(|k|r[12+k]+r[16+k]>=lo[k]-0.1 && r[12+k]-r[16+k]<=hi[k]+0.1)) {
            let first=row[15] as usize;
            if users.get(&first)!=Some(&1) {continue;}
            for b in batches.iter().skip(first).take((row[22] as usize).max(1)) {spans.push((b[0] as usize,(b[1]+b[2]) as usize,row,cut));}
        }
    }
    let mut index:Vec<u32>=bytemuck::pod_collect_to_vec(&g["indices"][..]);
    let (mut seen,mut gone)=(0usize,0usize);
    {
        let vertex=&g["vertices"];
        let at=|i:u32,m:&[f32;24]|->Option<P> {
            let b=vertex.get(i as usize*32..i as usize*32+12)?;
            let p:P=std::array::from_fn(|k|f32::from_le_bytes(b[4*k..4*k+4].try_into().unwrap()));
            Some(std::array::from_fn(|k|dot([m[4*k],m[4*k+1],m[4*k+2]],p)+m[4*k+3]))
        };
        for (start,count,row,cut) in spans {
            let Some(part)=index.get_mut(start..start+count) else {continue;};
            for t in part.chunks_exact_mut(3) {
                let (Some(a),Some(b),Some(c))=(at(t[0],row),at(t[1],row),at(t[2],row)) else {continue;};
                let Some(n)=unit(cross(sub(b,a),sub(c,a))) else {continue;};
                seen+=1;
                let middle:P=std::array::from_fn(|k|(a[k]+b[k]+c[k])/3.);
                if cut.iter().any(|f|f.holds(middle,n)) {t[1]=t[0];t[2]=t[0];gone+=1;}
            }
        }
    }
    g.insert("indices".into(),bytemuck::cast_slice(&index).to_vec());
    eprintln!("winner: {gone} of {seen} faces of {} blocks cut out for new pieces",list.len());
}
