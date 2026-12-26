//! A closed glass body. Its parts carry pictures whose alpha is only the weight of the game's gloss layer: none of their texels is meant to
//! cover anything, and cut from each other they show rings, specks and flat facets. Such a batch is drawn as one shell: one material and one
//! colour for all its parts, round and smooth over the whole surface (round.rs).
use std::collections::HashMap;

/// One batch: its triangles and the vertices they name (index, 32 bytes of the packet).
pub(super) struct Body {pub(super) tris:Vec<[usize;3]>,vertices:Vec<(u32,[u8;32])>}
/// A plain place of a page's picture: where it is and how much surface asks for it.
#[derive(Clone,Copy,Debug)]
struct Plain {page:usize,uv:[f32;2],rgb:[u8;3]}

const GLASS:f32=-9.;
const LIMIT:usize=4_000;
fn word(b:&[u8],at:usize)->f32 {f32::from_le_bytes(b[at..at+4].try_into().unwrap())}
fn at(v:&[u8;32])->[f32;3] {[word(v,0),word(v,4),word(v,8)]}
pub(super) fn dot(a:[f32;3],b:[f32;3])->f32 {a[0]*b[0]+a[1]*b[1]+a[2]*b[2]}
fn snorm(v:&[u8;32])->[f32;3] {std::array::from_fn(|j|f32::from(v[28+j] as i8)/127.)}

impl Body {
    pub(super) fn read(data:&scene_winner::Data,b:&[u32;4])->Option<Self> {
        let n=(b[1]+b[2]) as usize;
        if n==0 || n>3*LIMIT {return None;}
        let (v,ix)=(&data["vertices"],&data["indices"]);
        let list=ix.get(b[0] as usize*4..(b[0] as usize+n)*4)?;
        let (mut of,mut vertices)=(HashMap::new(),Vec::new());
        let mut corners=Vec::with_capacity(n);
        for i in list.chunks_exact(4) {
            let i=u32::from_le_bytes(i.try_into().unwrap());
            let slot=match of.get(&i) {Some(&s)=>s,None=>{
                vertices.push((i,v.get(i as usize*32..i as usize*32+32)?.try_into().ok()?));
                of.insert(i,vertices.len()-1);vertices.len()-1
            }};
            corners.push(slot);
        }
        Some(Self{tris:corners.chunks_exact(3).map(|t|[t[0],t[1],t[2]]).collect(),vertices})
    }
    pub(super) fn cross(&self,t:&[usize;3])->[f32;3] {
        let [a,b,c]=t.map(|i|at(&self.vertices[i].1));
        let (u,w):([f32;3],[f32;3])=(std::array::from_fn(|j|b[j]-a[j]),std::array::from_fn(|j|c[j]-a[j]));
        [u[1]*w[2]-u[2]*w[1],u[2]*w[0]-u[0]*w[2],u[0]*w[1]-u[1]*w[0]]
    }
    /// The page most of the surface is made of.
    pub(super) fn main_page(&self)->usize {
        let mut area:HashMap<usize,f32>=HashMap::new();
        for t in &self.tris {*area.entry(word(&self.vertices[t[0]].1,12) as usize).or_default()+=dot(self.cross(t),self.cross(t)).sqrt();}
        area.into_iter().max_by(|a,b|a.1.total_cmp(&b.1).then(b.0.cmp(&a.0))).map_or(0,|p|p.0)
    }
    pub(super) fn places(&self)->Vec<[f32;3]> {self.vertices.iter().map(|(_,v)|at(v)).collect()}
    /// Smooth normals. The parts do not share their vertices and lie over each other with other triangles: a normal is the mean of all the
    /// surface around, not only of the faces that meet in the point. A real edge stays one: only faces that look about the same way are joined.
    pub(super) fn normals(&self)->Vec<[f32;3]> {
        let mut faces:Vec<([f32;3],[f32;3])>=Vec::with_capacity(self.tris.len());
        let (mut lo,mut hi)=([f32::INFINITY;3],[f32::NEG_INFINITY;3]);
        for t in &self.tris {
            let mut n=self.cross(t);
            // The side the packet's own normals look to.
            let own:[f32;3]=std::array::from_fn(|j|t.iter().map(|&i|snorm(&self.vertices[i].1)[j]).sum());
            if dot(n,own)<0. {n=n.map(|x|-x);}
            let p=t.map(|i|at(&self.vertices[i].1));
            faces.push((std::array::from_fn(|j|(p[0][j]+p[1][j]+p[2][j])/3.),n));
            for q in p {for j in 0..3 {lo[j]=lo[j].min(q[j]);hi[j]=hi[j].max(q[j]);}}
        }
        let reach=0.11*dot(std::array::from_fn(|j|hi[j]-lo[j]),std::array::from_fn(|j|hi[j]-lo[j])).max(1e-8);
        self.vertices.iter().map(|(_,v)|{
            let (here,own)=(at(v),snorm(v));
            let mut to=[0f32;3];
            for (middle,f) in &faces {
                let off:[f32;3]=std::array::from_fn(|j|middle[j]-here[j]);
                let near=(-6.*dot(off,off)/reach).exp();
                if near<0.002 {continue;}
                let len=dot(*f,*f).sqrt();
                if len>0. && dot(*f,own)>0.1*len*dot(own,own).sqrt() {for j in 0..3 {to[j]+=near*f[j];}}
            }
            let len=dot(to,to).sqrt();
            if len>0. {to.map(|x|x/len)} else {own}
        }).collect()
    }
    /// One tone: the light baked into the parts jumps from triangle to triangle.
    fn tone(&self)->[u8;4] {
        let mut sum=[0u32;4];
        for (_,v) in &self.vertices {for j in 0..4 {sum[j]+=u32::from(v[24+j]);}}
        sum.map(|s|(s/self.vertices.len().max(1) as u32) as u8)
    }
    /// The body's finer surface at the end of the packet; nothing is drawn from it until `closed.rs` points the batch to it.
    pub(super) fn round(&self,data:&mut scene_winner::Data)->Option<Round> {
        let (points,faces,forms)=super::round::surface(self);
        let vertex=(data["vertices"].len()/32) as u32;
        let start=(data["indices"].len()/4) as u32;
        let tone=self.tone();
        let page=(self.main_page() as f32).to_le_bytes();
        let mut across=Vec::with_capacity(points.len());
        let mut bytes=Vec::with_capacity(points.len()*32);
        for p in &points {
            for x in p.at {bytes.extend(x.to_le_bytes());}
            bytes.extend(page);
            bytes.extend([0u8;8]);
            bytes.extend(tone);
            bytes.extend(fine(p.normal));
            bytes.push(OWN_NORMAL as u8);
            across.push(p.across);
        }
        data.get_mut("vertices")?.extend_from_slice(&bytes);
        data.get_mut("indices")?.extend(faces.iter().flat_map(|i|(vertex+i).to_le_bytes()));
        Some(Round{vertex,start,count:faces.len() as u32,bytes,across,forms})
    }
}
/// The mark of a vertex whose normal is taken as it is, without the normal of its face (visibility.wgsl, finish -0.63).
const OWN_NORMAL:i8=-80;
/// A direction in three signed bytes, of the length that hits it best: the reader takes only the direction.
fn fine(n:[f32;3])->[u8;3] {
    let error=|k:&[f32;3]|{let (l,d)=(dot(*k,*k),dot(*k,n));1.-d/l.sqrt().max(1e-6)};
    let top=n.iter().fold(0f32,|a,x|a.max(x.abs())).max(1e-6);
    (0..48).map(|s|n.map(|x|(x/top*(127-s) as f32).round())).min_by(|a,b|error(a).total_cmp(&error(b))).unwrap().map(|x|x as i8 as u8)
}
/// Where the finer surface lies in the packet, and its vertices.
pub(super) struct Round {vertex:u32,pub(super) start:u32,pub(super) count:u32,bytes:Vec<u8>,across:Vec<[f32;2]>,pub(super) forms:[usize;2]}
impl Round {
    /// The vertices with the shell's material. A page of its own is read by its mean, so the texture place carries the place on the body.
    pub(super) fn dressed(&self,look:&Look,alone:bool)->(u64,Vec<u8>) {
        let mut out=self.bytes.clone();
        for (v,a) in out.chunks_exact_mut(32).zip(&self.across) {
            let uv=if alone {a.map(|x|0.5+0.49*x)} else {look.0.uv};
            v[12..16].copy_from_slice(&(look.0.page as f32).to_le_bytes());
            v[16..20].copy_from_slice(&uv[0].to_le_bytes());
            v[20..24].copy_from_slice(&uv[1].to_le_bytes());
        }
        (u64::from(self.vertex)*32,out)
    }
}
/// The one colour a body gets: the place of its picture that is nearest to the picture's mean.
#[derive(Clone,Debug)]
pub(super) struct Look(Plain,pub(super) [f32;8]);
impl Look {
    pub(super) fn page(&self)->usize {self.0.page}
    /// The page's row for a body of its own: glass (host26_40/src/glass_body.rs), its pigment as deep as the game shows it under the gloss.
    pub(super) fn glass(&self)->[f32;8] {
        let mut row=self.1;
        row[3]=GLASS;
        for (g,k) in row[4..7].iter_mut().zip([0.45,0.8,0.5]) {*g*=k;}
        row
    }
    pub(super) fn read(data:&scene_winner::Data,page:usize)->Option<Self> {
        let row:[f32;8]=bytemuck::pod_read_unaligned(data.get("pages")?.get(page*32..page*32+32)?);
        let (key,side)=match row[0] {0.=>("bank0",128usize),1.=>("bank1",512),2.=>("bank2",1280),_=>return None};
        if !(row[1]>=0.) || row[1].fract()!=0. {return None;}
        let layer:usize=(0..8).map(|k|4*(side>>k)*(side>>k)).sum();
        let px=data.get(key)?.get(row[1] as usize*layer..row[1] as usize*layer+4*side*side)?;
        let mut sum=[0u64;3];
        for p in px.chunks_exact(4) {for j in 0..3 {sum[j]+=u64::from(p[j]);}}
        let mean=sum.map(|s|(s/(side*side) as u64) as i32);
        let far=|p:&[u8]|(0..3).map(|j|(i32::from(p[j])-mean[j]).pow(2)).sum::<i32>();
        let (n,p)=px.chunks_exact(4).enumerate().min_by_key(|(_,p)|far(p))?;
        Some(Self(Plain{page,uv:[((n%side) as f32+0.5)/side as f32,((n/side) as f32+0.5)/side as f32],rgb:[p[0],p[1],p[2]]},row))
    }
}
