//! Lamps and walls that stand in one plane. `Glow`: which page gives light, and how bright it is, so that of two parts of the same size the
//! lit one lies on top. `pairs`: the same between two different bodies (a lamp of its own against a wall behind it): the lit faces come
//! out of the wall by a few millimetres.
use super::{CLEAR,Face,V,level,places};
use scene_winner::Data;
use std::collections::{HashMap,HashSet};
use std::sync::atomic::{AtomicUsize,Ordering::Relaxed};

/// How far behind the wall of another body a lit face may lie to be brought out (metres).
const HIDDEN:f32=0.01;
/// Side of a cell of the search (metres).
const CELL:f32=1.;
const SIDE:[usize;3]=[128,512,1280];

fn f(b:&[u8],i:usize)->f32 {b.get(4*i..4*i+4).map_or(0.,|v|f32::from_le_bytes(v.try_into().unwrap()))}
/// Per page: over 0 = gives light (its strength); and the brightness of its picture as it is drawn.
#[derive(Default)]
pub(super) struct Glow {lit:Vec<f32>,bright:Vec<f32>}
impl Glow {
    pub(super) fn read(g:&Data,room:&Data)->Self {
        let (Some(pages),Some(lights))=(g.get("pages"),room.get("lights.bin")) else{return Self::default()};
        let mut out=Self::default();
        for p in pages.chunks_exact(32) {
            let row=f(p,7) as usize&65535;
            // Third entry of its row in the table of materials: x = how strongly it shines.
            out.lit.push(if f(p,7)>=1. {f(lights,4*(1040+5*row+2))} else {0.});
            let (bank,layer)=(f(p,0) as usize,f(p,1) as usize);
            let side=SIDE[bank.min(2)];
            let all:usize=(0..8).map(|i|4*(side>>i).pow(2)).sum();
            let last=side>>7;
            let at=layer*all+all-4*last*last;
            let sum=g.get(&format!("bank{bank}")).and_then(|b|b.get(at..at+4*last*last)).map_or(0.,|b|b.chunks_exact(4).map(|c|
                [0.3,0.6,0.1].iter().enumerate().map(|(k,w)|w*(f32::from(c[k])/255.).powf(2.2)*f(p,4+k)).sum::<f32>()).sum::<f32>());
            out.bright.push(sum/(last*last) as f32);
        }
        out
    }
    pub(super) fn lit(&self,p:u32)->bool {self.lit.get(p as usize).is_some_and(|&x|x>0.)}
    /// Of two parts that cover each other alike, does `p` lie on `q`? `own`, `other`: how much of p lies on q and of q on p.
    pub(super) fn wins(&self,p:u32,q:u32,own:f32,other:f32)->bool {
        if self.lit(p)!=self.lit(q) {return self.lit(p);}
        // Hardly anything of either: not one picture on another, only parts that touch.
        if own.max(other)<0.5 {return false;}
        if own>1.25*other || other>1.25*own {return own>other;}
        let b=|p:u32|self.bright.get(p as usize).copied().unwrap_or(0.);
        let (x,y)=(b(p),b(q));
        if x>1.15*y || y>1.15*x {return x>y;}
        p<q
    }
}
fn cells(lo:&V,hi:&V)->impl Iterator<Item=[i32;3]>+use<> {
    let (a,b)=(lo.map(|x|((x-HIDDEN)/CELL).floor() as i32),hi.map(|x|((x+HIDDEN)/CELL).floor() as i32));
    (a[0]..=b[0]).flat_map(move |x|(a[1]..=b[1]).flat_map(move |y|(a[2]..=b[2]).map(move |z|[x,y,z])))
}
struct Lamp {face:Face,row:usize}
/// The points of lit faces that have to come out, with the way (in the body's own measure), and a line for the log.
pub(super) fn pairs(g:&Data,glow:&Glow,log:bool)->Option<Vec<(u32,V)>> {
    let v:&[[f32;8]]=bytemuck::try_cast_slice(g.get("vertices")?).ok()?;
    let ix:&[u32]=bytemuck::try_cast_slice(g.get("indices")?).ok()?;
    let batches:Vec<[u32;4]>=g.get("batches")?.chunks_exact(16).map(bytemuck::pod_read_unaligned).collect();
    let rows:Vec<[f32;24]>=g.get("instances")?.chunks_exact(96).map(bytemuck::pod_read_unaligned).collect();
    let solid=|k:usize|{let b=batches.get(k)?;ix.get(b[0] as usize..(b[0]+b[1]) as usize)};
    let place=|m:&[f32;24],p:[f32;3]|->V {std::array::from_fn(|r|m[4*r]*p[0]+m[4*r+1]*p[1]+m[4*r+2]*p[2]+m[4*r+3])};
    let world=|m:&[f32;24],t:&[u32]|->Option<Face> {
        let mut c=[v.get(t[0] as usize).copied()?,v.get(t[1] as usize).copied()?,v.get(t[2] as usize).copied()?];
        // The side the normals look to, turned with the body.
        let own:V=std::array::from_fn(|j|c.iter().map(|c|f32::from(c[7].to_le_bytes()[j] as i8)).sum());
        for c in &mut c {let p=place(m,[c[0],c[1],c[2]]);c[..3].copy_from_slice(&p);}
        let mut f=Face::read(&c,&[0,1,2])?;
        let own:V=std::array::from_fn(|r|(0..3).map(|k|m[4*r+k]*own[k]).sum());
        if own[0]*f.n[0]+own[1]*f.n[1]+own[2]*f.n[2]<0. {f.n=f.n.map(|x|-x);}
        f.ix=[t[0],t[1],t[2]];
        Some(f)
    };
    let mut lamps:Vec<Lamp>=Vec::new();
    let mut at:HashMap<[i32;3],Vec<u32>>=HashMap::new();
    let lit:Vec<bool>=(0..batches.len()).map(|k|solid(k).is_some_and(|t|t.chunks_exact(3).any(|t|v.get(t[0] as usize).is_some_and(|c|glow.lit(c[3] as u32))))).collect();
    for (row,m) in rows.iter().enumerate().filter(|(_,m)|m[23]==0.) {
        for k in m[15] as usize..m[15] as usize+(m[22] as usize).max(1) {
            if !lit.get(k).copied().unwrap_or(false) {continue;}
            for t in solid(k)?.chunks_exact(3).filter(|t|v.get(t[0] as usize).is_some_and(|c|glow.lit(c[3] as u32))) {
                let Some(face)=world(m,t) else{continue};
                // A face of the sky's size is no lamp.
                if (0..3).any(|i|face.hi[i]-face.lo[i]>60.) {continue;}
                for c in cells(&face.lo,&face.hi) {at.entry(c).or_default().push(lamps.len() as u32);}
                lamps.push(Lamp{face,row});
            }
        }
    }
    if lamps.is_empty() {return Some(Vec::new());}
    // Boxes of the bodies, so that only what stands at a lamp is read face by face.
    let spots=places();
    let next=AtomicUsize::new(0);
    let look=|row:usize,m:&[f32;24],out:&mut Vec<(u32,f32,u32)>|->Option<()> {
        let t=solid(m[15] as usize)?;
        let (mut lo,mut hi)=([f32::INFINITY;3],[f32::NEG_INFINITY;3]);
        for &i in t.iter() {let c=v.get(i as usize)?;for k in 0..3 {lo[k]=lo[k].min(c[k]);hi[k]=hi[k].max(c[k]);}}
        let corners:Vec<V>=(0..8).map(|n|place(m,std::array::from_fn(|k|if n>>k&1==0 {lo[k]} else {hi[k]}))).collect();
        let (a,b):(V,V)=(std::array::from_fn(|k|corners.iter().map(|c|c[k]).fold(f32::INFINITY,f32::min)),std::array::from_fn(|k|corners.iter().map(|c|c[k]).fold(f32::NEG_INFINITY,f32::max)));
        let (lo,hi)=(a.map(|x|(x/CELL).floor()),b.map(|x|(x/CELL).floor()));
        let room=(0..3).map(|k|f64::from(hi[k]-lo[k]+1.)).product::<f64>();
        let hit=if room<4096. {cells(&a,&b).any(|c|at.contains_key(&c))} else {at.keys().any(|c|(0..3).all(|k|c[k] as f32>=lo[k]-1. && c[k] as f32<=hi[k]+1.))};
        if !hit {return None;}
        for t in t.chunks_exact(3) {
            let Some(u)=world(m,t) else{continue};
            if glow.lit(u.page) || (0..3).any(|i|u.hi[i]-u.lo[i]>60.) {continue;}
            let mut seen:HashSet<u32>=HashSet::new();
            for c in cells(&u.lo,&u.hi) {for &n in at.get(&c).into_iter().flatten() {
                let l=&lamps[n as usize];
                if l.row==row || !seen.insert(n) {continue;}
                let t=&l.face;
                if (0..3).any(|i|t.lo[i]>u.hi[i]+HIDDEN || t.hi[i]<u.lo[i]-HIDDEN) || super::dot(t.n,u.n)<0.985 || !level(t,&u,HIDDEN) {continue;}
                let (mut hits,mut low)=(0,f32::INFINITY);
                for w in &spots {
                    let q:V=std::array::from_fn(|i|(0..3).map(|k|w[k]*t.p[k][i]).sum());
                    if let Some(s)=u.over(q).filter(|s|s.abs()<=HIDDEN) {hits+=1;low=low.min(s);}
                }
                if hits>0 && low<CLEAR {out.push((n,CLEAR-low,row as u32));}
            }}
        }
        Some(())
    };
    let threads=std::thread::available_parallelism().map_or(4,|n|n.get()/2).clamp(1,12);
    let mut found:Vec<(u32,f32,u32)>=std::thread::scope(|s|{
        let jobs:Vec<_>=(0..threads).map(|_|s.spawn(||{
            let mut mine=Vec::new();
            while let Some(row)=Some(next.fetch_add(1,Relaxed)).filter(|&r|r<rows.len()) {
                if rows[row][23]==0. {look(row,&rows[row],&mut mine);}
            }
            mine
        })).collect();
        jobs.into_iter().flat_map(|j|j.join().unwrap_or_default()).collect()
    });
    found.sort_by_key(|x|(x.0,x.2));
    let mut moves:HashMap<u32,(f32,V)>=HashMap::new();
    let mut said:HashMap<(usize,usize),(usize,f32,V)>=HashMap::new();
    for (n,up,other) in found {
        let l=&lamps[n as usize];
        let e=said.entry((l.row,other as usize)).or_insert((0,0.,l.face.p[0]));
        e.0+=1;e.1=e.1.max(up);
        // Back into the body's own measure: turned the other way round, and by its size.
        let m=&rows[l.row];
        let s2=m[0]*m[0]+m[4]*m[4]+m[8]*m[8];
        if s2<1e-12 {continue;}
        let own:V=std::array::from_fn(|k|(0..3).map(|r|m[4*r+k]*l.face.n[r]).sum::<f32>()*up/s2);
        for i in l.face.ix {let old=moves.entry(i).or_insert((0.,own));if up>old.0 {*old=(up,own);}}
    }
    if log {
        let mut list:Vec<_>=said.into_iter().collect();
        list.sort_by_key(|x|x.0);
        for ((a,b),(n,up,p)) in list {eprintln!("LAYERS lamp of placement {a} (batch {}) in the wall of placement {b} (batch {}): {n} faces, up to {:.1} mm, at {p:.1?}",rows[a][15],rows[b][15],up*1000.);}
    }
    let mut out:Vec<_>=moves.into_iter().map(|(i,(_,d))|(i,d)).collect();
    out.sort_unstable_by_key(|m|m.0);
    Some(out)
}
