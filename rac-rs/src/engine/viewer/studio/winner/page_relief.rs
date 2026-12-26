//! Relief partners of a loose picture (page_pics.rs): `NAME_normal.png`, `NAME_height.png`, `NAME_rough.png` beside `NAME.png`, and
//! `relief.txt` with `NAME depth_cm normal_strength`. They go to the card as BC5 (2.8 MB a picture; host page_relief.rs) and the faces that
//! wear them get round normals across flat bends, so that a coarse tube is lit as a tube. RAC_TUNE page_relief=0 leaves all of it.
use super::backend::{Data,page_relief::{LAYER,MIPS,PAINT,ROW,SIDE}};
use std::{collections::{HashMap,HashSet},path::{Path,PathBuf}};
type P=[f32;3];
/// Most pictures with relief on one map: 270 MB of the card.
const MOST:usize=96;
pub(super) const PARTS:[&str;3]=["_normal","_height","_rough"];

pub(super) fn on()->bool {crate::devtune::f32("page_relief",1.)>0.5}
/// A name that belongs to a picture and is none itself.
pub(super) fn partner(name:&str)->bool {PARTS.iter().any(|p|name.ends_with(p))}
/// One picture that found its page.
pub(super) struct Job {pub page:usize,pub name:String,pub file:PathBuf,pub holes:bool}

fn partner_of(file:&Path,tail:&str)->Option<Vec<[f32;4]>> {
    let name=format!("{}{tail}",file.file_stem()?.to_str()?);
    picture(&std::fs::read(file.with_file_name(format!("{name}.png"))).ok()?,&name)
}
/// A PNG at the size of the relief.
pub(super) fn picture(raw:&[u8],name:&str)->Option<Vec<[f32;4]>> {
    use rayon::prelude::*;
    let image=match crate::texpack::png::load(raw) {Ok(i)=>i,Err(e)=>{eprintln!("relief: {name} left out: {e}");return None;}};
    let (w,h)=(image.w as usize,image.h as usize);
    let rgba=image.levels.first()?;
    if w==0 || h==0 || rgba.len()!=w*h*4 {return None;}
    let across:Vec<_>=(0..SIDE).map(|i|super::page_pics::taps(w,SIDE,i)).collect();
    let mut out=vec![[0f32;4];SIDE*SIDE];
    out.par_chunks_mut(SIDE).enumerate().for_each(|(y,row)| {
        let down=super::page_pics::taps(h,SIDE,y);
        for (x,o) in row.iter_mut().enumerate() {
            let mut sum=[0f32;4];
            for &(j,a) in &down {for &(i,b) in &across[x] {
                let p=&rgba[4*(j*w+i)..4*(j*w+i)+3];
                for c in 0..3 {sum[c]+=f32::from(p[c])*a*b;}
                sum[3]+=a*b;
            }}
            *o=[sum[0]/sum[3]/255.,sum[1]/sum[3]/255.,sum[2]/sum[3]/255.,1.];
        }
    });
    Some(out)
}
/// One channel of a 4 x 4 block (BC4): the two ends and three bits for each point.
fn block(v:&[f32;16])->[u8;8] {
    let hi=v.iter().fold(0f32,|a,&b|a.max(b)).clamp(0.,1.);
    let lo=v.iter().fold(1f32,|a,&b|a.min(b)).clamp(0.,1.);
    let (a,b)=((hi*255.).round() as u8,(lo*255.).round() as u8);
    let mut bits=0u64;
    if a>b {
        for (i,&x) in v.iter().enumerate() {
            let q=((x*255.-f32::from(b))/f32::from(a-b)*7.).round().clamp(0.,7.) as u64;
            bits|=(match q {7=>0,0=>1,q=>8-q})<<(3*i);
        }
    }
    let k=bits.to_le_bytes();
    [a,b,k[0],k[1],k[2],k[3],k[4],k[5]]
}
/// Both layers with all their sizes.
pub(super) fn pack(first:Vec<[f32;4]>,height:Option<Vec<[f32;4]>>,rough:Option<Vec<[f32;4]>>)->Vec<u8> {
    use rayon::prelude::*;
    // x, y, z of the normal, height | roughness.
    let mut now:Vec<[f32;5]>=(0..SIDE*SIDE).map(|i| {
        let n=[0,1,2].map(|c|(first[i][c]*255.-128.)/127.);
        let z=(1.-n[0]*n[0]-n[1]*n[1]).max(0.0025).sqrt();
        [n[0],n[1],z,height.as_ref().map_or(1.,|h|h[i][0]),rough.as_ref().map_or(1.,|r|r[i][0].min(0.98))]
    }).collect();
    let own=rough.is_none();
    let (mut a,mut b)=(Vec::with_capacity(LAYER),Vec::with_capacity(LAYER));
    for mip in 0..MIPS {
        let side=SIDE>>mip;
        let rows:Vec<[Vec<u8>;2]>=(0..side/4).into_par_iter().map(|y| {
            let mut out=[Vec::with_capacity(side*4),Vec::with_capacity(side*4)];
            for x in 0..side/4 {
                let mut v=[[0f32;16];4];
                for i in 0..16 {
                    let p=&now[(4*y+i/4)*side+4*x+i%4];
                    // Bumps that a smaller size swallows make the surface rougher instead: far walls do not sparkle.
                    let len=(p[0]*p[0]+p[1]*p[1]+p[2]*p[2]).sqrt().clamp(0.3,1.);
                    let wide=if own {1.} else {(p[4].powi(4)+(2.*(1.-len)/len).min(0.3)).powf(0.25).min(0.98)};
                    let t=[(p[0]*127.+128.)/255.,(p[1]*127.+128.)/255.,p[3],wide];
                    for c in 0..4 {v[c][i]=t[c];}
                }
                for c in 0..4 {out[c/2].extend_from_slice(&block(&v[c]));}
            }
            out
        }).collect();
        for [p,q] in rows {a.extend(p);b.extend(q);}
        if mip+1<MIPS {
            let m=side/2;
            now=(0..m*m).into_par_iter().map(|i| {
                let (x,y)=(2*(i%m),2*(i/m));
                std::array::from_fn(|c|(now[y*side+x][c]+now[y*side+x+1][c]+now[(y+1)*side+x][c]+now[(y+1)*side+x+1][c])/4.)
            }).collect();
        }
    }
    a.extend(b);
    a
}
/// Depth in metres and strength of the normal, by name.
fn list(dir:&Path)->HashMap<String,(f32,f32)> {
    let text:String=super::page_pics::folders(dir).iter().filter_map(|f|std::fs::read_to_string(f.join("relief.txt")).ok()).map(|t|t+"\n").collect();
    text.lines().filter_map(|l| {
        let mut w=l.split('#').next()?.split_whitespace();
        let name=w.next()?.to_owned();
        let mut num=|d:f32|w.next().and_then(|t|t.parse::<f32>().ok()).filter(|v|v.is_finite()).unwrap_or(d);
        let (depth,strength)=(num(2.),num(1.));
        Some((name,(depth.clamp(0.,6.)/100.,strength.clamp(0.,3.))))
    }).collect()
}
/// Puts the partners of these pictures into `g`; pages count from the start of `g`.
pub(super) fn add(d:&wgpu::Device,dir:&Path,g:&mut Data,jobs:Vec<Job>) {
    use rayon::prelude::*;
    if !on() || jobs.is_empty() {return;}
    if !d.features().contains(wgpu::Features::TEXTURE_COMPRESSION_BC) {eprintln!("relief: this card has no BC pictures, left out");return;}
    let values=list(dir);
    let done:Vec<_>=jobs.into_par_iter().filter_map(|j| {
        let normal=partner_of(&j.file,PARTS[0])?;
        let height=partner_of(&j.file,PARTS[1]);
        let rough=partner_of(&j.file,PARTS[2]);
        let (mut depth,strength)=values.get(&j.name).copied().unwrap_or((0.02,1.));
        // A shifted picture would move its holes.
        if height.is_none() || j.holes {depth=0.;}
        Some((j.page,depth,strength,pack(normal,height,rough),j.name))
    }).collect();
    let most=MOST.min(d.limits().max_texture_array_layers as usize/2);
    for (page,depth,strength,bytes,name) in done {
        let have=g.get("relief").map_or(0,|r|r.len()/(2*LAYER));
        if have>=most {eprintln!("relief: {name} left out, {most} pictures a map are the most");continue;}
        push(g.entry("relief_rows".into()).or_default(),page,depth,strength,have);
        g.entry("relief".into()).or_default().extend(bytes);
        eprintln!("relief: {name} on page {page}, {:.1} cm deep, normal x {strength}, {} MB on this map",depth*100.,(have+1)*2*LAYER/1_000_000);
    }
}
fn push(rows:&mut Vec<u8>,page:usize,depth:f32,strength:f32,layer:usize) {
    for w in [(page as u32).to_le_bytes(),depth.to_le_bytes(),strength.to_le_bytes(),(layer as u32).to_le_bytes()] {rows.extend_from_slice(&w);}
}
/// The places of the pictures from the packs, taken out of the packet while they are filled. A picture that several pages wear lies there once.
pub(super) struct Slots {paint:Vec<u8>,relief:Vec<u8>,rows:Vec<u8>,files:HashMap<PathBuf,usize>,have:usize,most:usize,values:HashMap<String,(f32,f32)>}
impl Slots {
    pub fn take(d:&wgpu::Device,dir:&Path,g:&mut Data)->Self {
        let mut get=|k:&str|g.remove(k).unwrap_or_default();
        let (paint,relief,rows,names)=(get("paint"),get("relief"),get("relief_rows"),get("relief_files"));
        let card=on() && d.features().contains(wgpu::Features::TEXTURE_COMPRESSION_BC);
        let files=String::from_utf8_lossy(&names).lines().enumerate().map(|(i,l)|(PathBuf::from(l),i)).collect();
        Self{have:relief.len()/(2*LAYER),paint,relief,rows,files,most:if card {MOST.min(d.limits().max_texture_array_layers as usize/2)} else {0},values:list(dir)}
    }
    /// The layer of a picture, and whether it is a new one.
    pub fn of(&mut self,file:&Path,name:&str)->Option<(usize,bool)> {
        if self.most==0 {return None;}
        if let Some(&i)=self.files.get(file) {return Some((i,false));}
        let i=self.files.len();
        if i>=self.most {eprintln!("relief: {name} left out, {} pictures a map are the most",self.most);return None;}
        self.files.insert(file.to_path_buf(),i);
        Some((i,true))
    }
    /// Room for the new ones, in the order they were asked for.
    pub fn rooms(&mut self,new:&[bool])->Vec<Option<(&mut [u8],&mut [u8])>> {
        let all=self.files.len();
        // Fresh memory comes zeroed from the system: page by page in the threads that fill it.
        let grow=|v:&mut Vec<u8>,n:usize|if v.is_empty() {*v=vec![0;n];} else {v.resize(n,0);};
        grow(&mut self.paint,all*PAINT);grow(&mut self.relief,all*2*LAYER);
        let mut rooms=self.paint.chunks_exact_mut(PAINT).zip(self.relief.chunks_exact_mut(2*LAYER)).skip(self.have);
        new.iter().map(|n|if *n {rooms.next()} else {None}).collect()
    }
    pub fn row(&mut self,name:&str,page:usize,layer:usize,flat:bool) {
        let (depth,strength)=self.values.get(name).copied().unwrap_or((0.02,1.));
        // A shifted picture would move its holes.
        let depth=if flat {0.} else {depth};
        push(&mut self.rows,page,depth,strength,layer);
        eprintln!("relief: {name} on page {page}, {:.1} cm deep, normal x {strength}, picture {}",depth*100.,layer+1);
    }
    pub fn give(self,g:&mut Data) {
        if self.files.is_empty() {return;}
        let mut names:Vec<_>=self.files.into_iter().map(|(f,i)|(i,f)).collect();
        names.sort();
        eprintln!("relief: {} pictures, {} MB on this map",names.len(),(self.paint.len()+self.relief.len())/1_000_000);
        let text:String=names.iter().map(|(_,f)|format!("{}\n",f.display())).collect();
        for (k,v) in [("paint",self.paint),("relief",self.relief),("relief_rows",self.rows),("relief_files",text.into_bytes())] {g.insert(k.into(),v);}
    }
}
/// What an added piece brought, before its other tables are joined to the level's (`append_piece`).
pub(super) fn join(base:&mut Data,part:&mut Data) {
    let (Some(rows),Some(bytes))=(part.remove("relief_rows"),part.remove("relief")) else {return;};
    let (paint,files)=(part.remove("paint").unwrap_or_default(),part.remove("relief_files").unwrap_or_default());
    let first=(base["pages"].len()/32) as u32;
    let have=base.get("relief").map_or(0,|r|r.len()/(2*LAYER));
    let n=(bytes.len()/(2*LAYER)).min(MOST.saturating_sub(have));
    let to=base.entry("relief_rows".into()).or_default();
    for row in rows.chunks_exact(ROW) {
        let word=|k:usize|u32::from_le_bytes(row[4*k..4*k+4].try_into().unwrap());
        if word(3) as usize>=n {continue;}
        to.extend_from_slice(&(word(0)+first).to_le_bytes());
        to.extend_from_slice(&row[4..12]);
        to.extend_from_slice(&(word(3)+have as u32).to_le_bytes());
    }
    base.entry("relief".into()).or_default().extend_from_slice(&bytes[..n*2*LAYER]);
    if !paint.is_empty() {base.entry("paint".into()).or_default().extend_from_slice(&paint[..n*PAINT]);}
    base.entry("relief_files".into()).or_default().extend(files.split_inclusive(|&c|c==b'\n').take(n).flatten());
}

fn sub(a:P,b:P)->P {std::array::from_fn(|i|a[i]-b[i])}
fn dot(a:P,b:P)->f32 {(0..3).map(|i|a[i]*b[i]).sum()}
fn cross(a:P,b:P)->P {[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
/// A list of faces and where it stands; `group` = who may meet whom.
struct Span {start:usize,count:usize,m:[f32;12],group:usize}
const STILL:[f32;12]=[1.,0.,0.,0.,0.,1.,0.,0.,0.,0.,1.,0.];
/// The byte that tells the picture's first pass to take the point normal as it is (visibility.wgsl, `finish`).
const ROUND:u8=(-80i8) as u8;

struct Mesh<'a> {vertex:&'a [u8]}
impl Mesh<'_> {
    fn page(&self,i:u32)->usize {self.vertex.get(i as usize*32+12..i as usize*32+16).map_or(usize::MAX,|b|f32::from_le_bytes(b.try_into().unwrap()) as usize)}
    fn at(&self,i:u32,m:&[f32;12])->Option<P> {
        let b=self.vertex.get(i as usize*32..i as usize*32+12)?;
        let p:P=std::array::from_fn(|k|f32::from_le_bytes(b[4*k..4*k+4].try_into().unwrap()));
        Some(std::array::from_fn(|k|dot([m[4*k],m[4*k+1],m[4*k+2]],p)+m[4*k+3]))
    }
    /// The three corners and the face's normal, as long as twice its area, on the side the points' own normals look to.
    fn face(&self,t:&[u32],m:&[f32;12])->Option<([P;3],P)> {
        let v=[self.at(t[0],m)?,self.at(t[1],m)?,self.at(t[2],m)?];
        let mut n=cross(sub(v[1],v[0]),sub(v[2],v[0]));
        if dot(n,n)<1e-14 {return None;}
        let row=|k:usize|[m[4*k],m[4*k+1],m[4*k+2]];
        let cof=[cross(row(1),row(2)),cross(row(2),row(0)),cross(row(0),row(1))];
        let side=if dot(row(0),cof[0])<0. {-1.} else {1.};
        let mut own=[0f32;3];
        for &i in t {
            let b=&self.vertex[i as usize*32+28..i as usize*32+31];
            let q=[b[0] as i8 as f32,b[1] as i8 as f32,b[2] as i8 as f32];
            for k in 0..3 {own[k]+=side*dot(q,cof[k]);}
        }
        if dot(own,n)<0. {n=n.map(|x|-x);}
        Some((v,n))
    }
}
fn key(group:usize,p:P)->(usize,[i32;3]) {(group,p.map(|x|(x*400.).round() as i32))}

/// A quick hash for small numbers: a map has some 100 000 points here, and it opens faster.
#[derive(Default)]
struct Hash(u64);
impl std::hash::Hasher for Hash {
    fn finish(&self)->u64 {self.0^(self.0>>32)}
    fn write(&mut self,b:&[u8]) {for c in b.chunks(8) {let mut w=[0;8];w[..c.len()].copy_from_slice(c);self.write_u64(u64::from_le_bytes(w));}}
    fn write_u64(&mut self,v:u64) {self.0=(self.0.rotate_left(26)^v).wrapping_mul(0x9e37_79b9_7f4a_7c15);}
    fn write_u32(&mut self,v:u32) {self.write_u64(v.into());}
    fn write_i32(&mut self,v:i32) {self.write_u64(v as u32 as u64);}
    fn write_usize(&mut self,v:usize) {self.write_u64(v as u64);}
}
type Quick=std::hash::BuildHasherDefault<Hash>;
/// For every corner of the faces that wear a page of `own`: its place in `index` and its round normal (None: the point stays as it is).
fn turned(mesh:&Mesh,spans:&[Span],index:&[u32],own:&HashSet<usize>,limit:f32)->Vec<Vec<(usize,Option<[u8;3]>)>> {
    use rayon::prelude::*;
    let bits:Vec<bool>=(0..=own.iter().copied().max().unwrap_or(0)).map(|p|own.contains(&p)).collect();
    let wears=|t:&[u32]|bits.get(mesh.page(t[0])).copied().unwrap_or(false);
    // Long lists in parts, so that one large body does not hold up the rest.
    let parts:Vec<(&Span,usize,usize)>=spans.iter().flat_map(|s|(0..s.count).step_by(3*4096).map(move|a|(s,s.start+a,s.start+(a+3*4096).min(s.count)))).collect();
    let points:Vec<Vec<(usize,[i32;3])>>=parts.par_iter().map(|&(s,a,b)|index[a..b].chunks_exact(3).filter(|t|wears(t)).filter_map(|t|mesh.face(t,&s.m)).flat_map(|(v,_)|v.map(|p|key(s.group,p))).collect()).collect();
    let mut number:HashMap<(usize,[i32;3]),u32,Quick>=HashMap::default();
    for k in points.into_iter().flatten() {let n=number.len() as u32;number.entry(k).or_insert(n);}
    let groups:HashSet<usize>=number.keys().map(|k|k.0).collect();
    // Which faces meet in each of these points, in the order of the lists.
    let meet:Vec<Vec<(u32,P)>>=parts.par_iter().filter(|p|groups.contains(&p.0.group)).map(|&(s,a,b)|index[a..b].chunks_exact(3).filter_map(|t|mesh.face(t,&s.m)).flat_map(|(v,n)|v.map(|p|(number.get(&key(s.group,p)).copied(),n))).filter_map(|(k,n)|Some((k?,n))).collect()).collect();
    let mut first=vec![0u32;number.len()+1];
    for (k,_) in meet.iter().flatten() {first[*k as usize+1]+=1;}
    for i in 1..first.len() {first[i]+=first[i-1];}
    let (mut next,mut all)=(first.clone(),vec![[0f32;3];first[first.len()-1] as usize]);
    for (k,n) in meet.into_iter().flatten() {let at=&mut next[k as usize];all[*at as usize]=n;*at+=1;}
    parts.par_iter().map(|&(s,a,b)| {
        let mut out=Vec::new();
        for (i,t) in index[a..b].chunks_exact(3).enumerate().filter(|(_,t)|wears(t)) {
            let Some((v,n))=mesh.face(t,&s.m) else {continue;};
            let long=dot(n,n).sqrt();
            for (c,p) in v.into_iter().enumerate() {
                // Marks of other surfaces in this byte stay what they are.
                let free=matches!(mesh.vertex[t[c] as usize*32+31],0|ROUND);
                let k=number[&key(s.group,p)] as usize;
                out.push((a+3*i+c,if free {round(&all[first[k] as usize..first[k+1] as usize],n,long,limit,&s.m)} else {None}));
            }
        }
        out
    }).collect()
}
/// The mean of the faces that bend by less than the limit, in the body's own directions.
fn round(meet:&[P],n:P,long:f32,limit:f32,m:&[f32;12])->Option<[u8;3]> {
    let mut sum=[0f32;3];
    for q in meet {
        // The disc winds neighbours either way; the light turns a normal to the eye.
        let c=dot(*q,n);
        if c.abs()>=limit*long*dot(*q,*q).sqrt() {for k in 0..3 {sum[k]+=q[k]*c.signum();}}
    }
    let local:P=std::array::from_fn(|k|m[k]*sum[0]+m[4+k]*sum[1]+m[8+k]*sum[2]);
    let l=dot(local,local).sqrt();
    (l>=1e-12).then(||local.map(|x|(x/l*127.).round() as i8 as u8))
}

/// Round normals for the faces that wear a picture with relief: the mean of the faces that meet in a point and bend by less than
/// `page_smooth` degrees (47: a tube of eight sides is round, the corner of a box stays hard), larger faces count more.
pub(super) fn smooth(g:&mut Data) {
    let Some(rows)=g.get("relief_rows") else {return;};
    let limit=crate::devtune::f32("page_smooth",47.);
    let began=std::time::Instant::now();
    if limit<=0. {return;}
    let limit=limit.min(89.).to_radians().cos();
    let own:HashSet<usize>=rows.chunks_exact(ROW).map(|r|u32::from_le_bytes(r[..4].try_into().unwrap()) as usize).collect();
    let items:Vec<[f32;24]>=bytemuck::pod_collect_to_vec(&g["instances"][..g["instances"].len()/96*96]);
    let batches:Vec<[u32;4]>=bytemuck::pod_collect_to_vec(&g["batches"][..]);
    let mut index:Vec<u32>=bytemuck::pod_collect_to_vec(&g["indices"][..]);
    let mut users:HashMap<usize,usize>=HashMap::new();
    for r in items.iter().filter(|r|r[23]>=0.) {*users.entry(r[15] as usize).or_default()+=1;}
    let mut spans=Vec::new();
    let mut seen=HashSet::new();
    for r in items.iter().filter(|r|r[23]>=0.) {
        let first=r[15] as usize;
        if !seen.insert(first) {continue;}
        // Blocks that stand once meet their neighbours in the world; a body placed many times only itself.
        let once=users.get(&first)==Some(&1);
        for tier in 0..(r[22] as usize).max(1) {
            let Some(b)=batches.get(first+tier) else {continue;};
            let (start,count)=(b[0] as usize,(b[1]+b[2]) as usize/3*3);
            if start+count>index.len() {continue;}
            spans.push(Span{start,count,m:if once {r[..12].try_into().unwrap()} else {STILL},group:if once {tier} else {16+first+tier}});
        }
    }
    let mut vertex=std::mem::take(g.get_mut("vertices").unwrap());
    let old=(vertex.len()/32) as u32;
    let done=turned(&Mesh{vertex:&vertex},&spans,&index,&own,limit);
    let mut made:HashMap<(u32,[u8;3]),u32,Quick>=HashMap::default();
    let mut extra:Vec<u8>=Vec::new();
    let faces=done.iter().map(|l|l.len()/3).sum::<usize>();
    for (at,code) in done.into_iter().flatten() {
        // Two bodies on one list of faces: the first has turned it.
        let Some(code)=code.filter(|_|index[at]<old) else {continue;};
        let from=index[at] as usize*32;
        let count=old+(extra.len()/32) as u32;
        index[at]=*made.entry((index[at],code)).or_insert_with(|| {
            extra.extend_from_slice(&vertex[from..from+28]);
            extra.extend_from_slice(&[code[0],code[1],code[2],ROUND]);
            count
        });
    }
    eprintln!("relief: round normals on {faces} faces, {} points added, {:.2} s",extra.len()/32,began.elapsed().as_secs_f32());
    vertex.extend(extra);
    g.insert("vertices".into(),vertex);
    g.insert("indices".into(),bytemuck::cast_slice(&index).to_vec());
}
