//! `--shape-scan`: how far our bodies leave the shape of the disc's pieces they stand for, without a window or a game. A line a piece: what the disc
//! calls it, our bodies there, middle and size, the distance that counts (5 % of the piece, 5 to 60 cm), share of the disc's surface with nothing of
//! ours within it, share of ours with nothing of the disc's within it, floor (m2, middle and highest part of our height over it, share over 3 cm,
//! share without any floor of ours), share of our surface where two layers cut through each other at a flat angle, faces.
use super::{backend::Data,skins};
use crate::viewer::own_shape::{cross,dot,sub};
use std::collections::{HashMap,HashSet};
pub(super) mod limit;
pub(super) mod plain;
type V=[f32;3];
type Tri=[V;3];
/// A piece of the disc: class, its closed faces, which way is up there.
/// `wear`: picture and places on it, a face each.
pub struct Piece {pub name:String,pub tris:Vec<Tri>,pub up:V,pub wear:Vec<(u32,[[f32;2];3])>}
/// Points looked at on a surface.
const POINTS:usize=1500;
/// Above and below the disc's floor ours is looked for (metres).
const NEAR:f32=0.8;

fn add(a:V,b:V,t:f32)->V {std::array::from_fn(|k|a[k]+b[k]*t)}
fn long(v:V)->f32 {dot(v,v).sqrt()}
fn wide(t:&Tri)->V {cross(sub(t[1],t[0]),sub(t[2],t[0]))}
fn flat(t:&Tri)->V {let n=wide(t);let l=long(n).max(1e-12);n.map(|v|v/l)}
fn hull(t:&[Tri])->[V;2] {
    let mut b=[[f32::MAX;3],[f32::MIN;3]];
    for p in t.iter().flatten() {for k in 0..3 {b[0][k]=b[0][k].min(p[k]);b[1][k]=b[1][k].max(p[k]);}}
    b
}
/// Square of the distance from a point to a face.
fn far2(p:V,t:&Tri)->f32 {
    let (ab,ac,ap)=(sub(t[1],t[0]),sub(t[2],t[0]),sub(p,t[0]));
    let n=cross(ab,ac);let nn=dot(n,n);
    if nn>1e-14 {
        let (v,w)=(dot(cross(ap,ac),n)/nn,dot(cross(ab,ap),n)/nn);
        if v>=0. && w>=0. && v+w<=1. {let d=dot(ap,n);return d*d/nn;}
    }
    (0..3).map(|k| {
        let (a,b)=(t[k],t[(k+1)%3]);let e=sub(b,a);
        let s=(dot(sub(p,a),e)/dot(e,e).max(1e-14)).clamp(0.,1.);
        let d=sub(p,add(a,e,s));dot(d,d)
    }).fold(f32::MAX,f32::min)
}
/// Where the way p + s d goes through a face, and how far from its rim (0 to 1/3).
fn through(p:V,d:V,t:&Tri)->Option<(f32,f32)> {
    let (e,f)=(sub(t[1],t[0]),sub(t[2],t[0]));
    let h=cross(d,f);let det=dot(e,h);
    if det.abs()<1e-10 {return None;}
    let s=sub(p,t[0]);let u=dot(s,h)/det;let q=cross(s,e);let v=dot(d,q)/det;
    let rim=u.min(v).min(1.-u-v);
    (rim>=-1e-4).then(||(dot(f,q)/det,rim))
}
/// Faces by the cubes they go through.
struct Grid<'a> {side:f32,cubes:HashMap<[i32;3],Vec<u32>>,tris:&'a [Tri]}
impl<'a> Grid<'a> {
    fn new(tris:&'a [Tri],side:f32)->Self {
        let mut cubes:HashMap<[i32;3],Vec<u32>>=HashMap::new();
        for (i,t) in tris.iter().enumerate() {
            let n=flat(t);
            let c=(0..3).max_by(|&a,&b|n[a].abs().total_cmp(&n[b].abs())).unwrap_or(2);
            if n[c].abs()<0.5 {continue;}
            let (a,b)=((c+1)%3,(c+2)%3);
            let h=hull(std::slice::from_ref(t));
            let cube=|v:f32|(v/side).floor() as i32;
            for x in cube(h[0][a])..=cube(h[1][a]) {for y in cube(h[0][b])..=cube(h[1][b]) {
                let mid=[(x as f32+0.5)*side,(y as f32+0.5)*side];
                let z=t[0][c]-((mid[0]-t[0][a])*n[a]+(mid[1]-t[0][b])*n[b])/n[c];
                let r=0.5*side*(n[a].abs()+n[b].abs())/n[c].abs();
                for w in cube((z-r).max(h[0][c]))..=cube((z+r).min(h[1][c])) {
                    let mut k=[0;3];k[a]=x;k[b]=y;k[c]=w;
                    cubes.entry(k).or_default().push(i as u32);
                }
            }}
        }
        Self{side,cubes,tris}
    }
    fn at(&self,p:V)->[i32;3] {p.map(|v|(v/self.side).floor() as i32)}
    /// The first face within `r` (at most a cube's side) that `ok` takes.
    fn near(&self,p:V,r:f32,ok:&dyn Fn(&Tri)->bool)->bool {
        let c=self.at(p);
        (0..27).any(|i|self.cubes.get(&[c[0]+i%3-1,c[1]+i/3%3-1,c[2]+i/9-1]).is_some_and(|l|l.iter().any(|&i| {
            let t=&self.tris[i as usize];far2(p,t)<=r*r && ok(t)
        })))
    }
    /// Highest face over p between `lo` and `hi` along `up`.
    fn over(&self,p:V,up:V,lo:f32,hi:f32)->Option<f32> {
        let mut seen=HashSet::new();
        let (mut best,mut s)=(None::<f32>,lo);
        loop {
            // The way may cross a corner between two steps: small steps are enough for a count of points.
            if seen.insert(self.at(add(p,up,s))) {
                for &i in self.cubes.get(&self.at(add(p,up,s))).map_or(&[][..],|v|v) {
                    if let Some((h,_))=through(p,up,&self.tris[i as usize]).filter(|h|h.0>=lo && h.0<=hi) {best=Some(best.map_or(h,|b|b.max(h)));}
                }
            }
            if s>=hi {return best;}
            s=(s+0.2*self.side).min(hi);
        }
    }
}
/// Points spread evenly over a surface, with the face they lie on.
fn points(tris:&[Tri])->(f32,Vec<(V,usize)>) {
    let all:f32=tris.iter().map(|t|0.5*long(wide(t))).sum();
    let step=all/POINTS as f32;
    let (mut left,mut out)=(0.5*step,Vec::with_capacity(POINTS));
    if !(step>0.) {return (0.,out);}
    for (i,t) in tris.iter().enumerate() {
        left-=0.5*long(wide(t));
        while left<0. {
            left+=step;
            let k=out.len() as f32;
            let (mut u,mut v)=((0.5+k*0.754_877_7).fract(),(0.5+k*0.569_840_3).fract());
            if u+v>1. {u=1.-u;v=1.-v;}
            out.push((add(add(t[0],sub(t[1],t[0]),u),sub(t[2],t[0]),v),i));
        }
    }
    (all,out)
}
/// Share of a body's surface whose faces go through another face that lies nearly the same way (2 to 25 degrees): two layers in one place.
fn cuts(tris:&[Tri],side:f32)->f32 {
    if tris.len()>80_000 {return -1.;}
    let g=Grid::new(tris,side);
    let n:Vec<V>=tris.iter().map(flat).collect();
    let mut bad=vec![false;tris.len()];
    let mut seen=HashSet::new();
    for l in g.cubes.values() {
        for (k,&i) in l.iter().enumerate() {for &j in &l[k+1..] {
            let (a,b)=(i as usize,j as usize);
            let c=dot(n[a],n[b]).abs();
            if bad[a]&&bad[b] || !(0.906..0.9994).contains(&c) || !seen.insert((i.min(j),i.max(j))) {continue;}
            let (s,t)=(&tris[a],&tris[b]);
            if s.iter().any(|p|t.iter().any(|q|{let d=sub(*p,*q);dot(d,d)<1e-6})) {continue;}
            let cut=|s:&Tri,t:&Tri|(0..3).any(|k|through(s[k],sub(s[(k+1)%3],s[k]),t).is_some_and(|(h,rim)|(0.03..0.97).contains(&h) && rim>0.02));
            if cut(s,t)||cut(t,s) {bad[a]=true;bad[b]=true;}
        }}
    }
    let (mut all,mut sum)=(1e-9,0.);
    for (t,b) in tris.iter().zip(bad) {let a=long(wide(t));all+=a;if b {sum+=a;}}
    sum/all
}
/// Middle and 90 % value.
fn parts(mut v:Vec<f32>)->[f32;2] {
    v.sort_by(f32::total_cmp);
    let at=|k:f32|v.get(((v.len() as f32*k) as usize).min(v.len().saturating_sub(1))).copied().unwrap_or(0.);
    [at(0.5),at(0.9)]
}
fn line(piece:usize,d:&Piece,name:&str,ours:&[Tri],all:&[Tri],floor:&Grid,cut:bool)->Option<String> {
    let b=hull(&d.tris);
    let size=sub(b[1],b[0]);
    let mut s=size;s.sort_by(f32::total_cmp);
    let far=(0.05*s[1]).clamp(0.05,0.6);
    let (mine,disc,both)=(Grid::new(ours,far),Grid::new(&d.tris,far),Grid::new(all,far));
    let (area,p)=points(&d.tris);
    if p.is_empty() {return None;}
    let miss=p.iter().filter(|(p,_)|!mine.near(*p,far,&|_|true)).count() as f32/p.len() as f32;
    let (skin,q)=points(ours);
    let out=q.iter().filter(|(p,_)|!both.near(*p,far,&|_|true)).count() as f32/q.len().max(1) as f32;
    let (mut high,mut hole,mut over)=(Vec::new(),0,0);
    for (p,i) in &p {
        let n=flat(&d.tris[*i]);
        if dot(n,d.up).abs()<0.8 || !floor.near(*p,0.08,&|t|dot(flat(t),n).abs()>0.97) || disc.over(*p,d.up,0.05,1.6).is_some() {continue;}
        match mine.over(*p,d.up,-NEAR,NEAR) {None=>hole+=1,Some(h)=>{high.push(h);if h.abs()>0.03 {over+=1;}}}
    }
    let walk=high.len()+hole;
    let share=|n:usize|n as f32/walk.max(1) as f32;
    let [mid,most]=parts(high.clone());
    let abs=parts(high.iter().map(|h|h.abs()).collect())[1];
    let c:V=std::array::from_fn(|k|0.5*(b[0][k]+b[1][k]));
    Some(format!("{}\t{piece}\t{name}\t{:.3} {:.3} {:.3}\t{:.1} {:.1} {:.1}\t{far:.2}\t{miss:.3}\t{out:.3}\t{:.2}\t{mid:.3}\t{most:.3}\t{abs:.3}\t{:.3}\t{:.3}\t{:.3}\t{}\t{}\t{area:.1}\t{skin:.1}",
        d.name,c[0],c[1],c[2],size[0],size[1],size[2],area*walk as f32/p.len() as f32,share(over),share(hole),
        if cut {cuts(ours,(0.02*s[2]).clamp(0.05,0.5))} else {-1.},ours.len(),d.tris.len()))
}
pub(super) fn scan(g:&Data,disc:&(dyn Fn(usize)->Option<Piece>+Sync),floor:&[Tri])->Vec<String> {
    use rayon::prelude::*;
    let rows:Vec<[f32;24]>=bytemuck::pod_collect_to_vec(&g["instances"][..g["instances"].len()/96*96]);
    let swaps:Vec<[u32;2]>=g.get("source_replacements").map(|b|bytemuck::pod_collect_to_vec(&b[..b.len()/8*8])).unwrap_or_default();
    let gone:HashSet<usize>=swaps.iter().map(|p|p[0] as usize).collect();
    let mut to:HashMap<usize,Vec<usize>>=HashMap::new();
    for p in &swaps {to.entry(p[0] as usize).or_default().push(p[1] as usize);}
    // Bodies of every piece, and the other way round.
    let (mut worn,mut names):(HashMap<usize,HashSet<usize>>,HashMap<usize,String>)=Default::default();
    for (id,l) in g.get("instances.tsv").and_then(|t|std::str::from_utf8(t).ok()).unwrap_or("").lines().skip(1).enumerate() {
        let w:Vec<&str>=l.split_whitespace().collect();
        let Some(p)=w.get(4).and_then(|p|p.parse().ok()) else {continue;};
        let new=to.get(&id);
        // The disc's own body is no body of ours.
        if w[1]=="PAL" && new.is_none() {continue;}
        let e=worn.entry(p).or_default();
        if !gone.contains(&id) {e.insert(id);}
        e.extend(new.into_iter().flatten().copied());
        let n=names.entry(p).or_default();
        if !n.is_empty() {n.push('+');}
        n.push_str(&format!("{}{}:{}",if new.is_some() {"new_"} else {""},w[1],w[2]));
    }
    let mut stands:HashMap<usize,Vec<usize>>=HashMap::new();
    for (p,l) in &worn {for id in l {stands.entry(*id).or_default().push(*p);}}
    let solid=Grid::new(floor,0.5);
    let mut list:Vec<(usize,Piece)>=worn.keys().filter_map(|&p|Some((p,disc(p)?))).collect();
    list.sort_by_key(|p|p.0);
    let mut known=HashSet::new();
    let first:Vec<bool>=list.iter().map(|p|known.insert(p.1.name.clone())).collect();
    list.par_iter().zip(first).filter_map(|((p,d),cut)| {
        let ids:Vec<usize>=worn[p].iter().copied().filter(|&id|rows.get(id).is_some_and(|r|r[23]==0.)).collect();
        let ours:Vec<Tri>=ids.iter().filter_map(|&id|skins::faces(g,&rows[id])).flatten().map(|f|f.1).filter(|t|t.iter().flatten().all(|v|v.is_finite())).collect();
        if ours.is_empty() || d.tris.is_empty() {return None;}
        // A body of ours may stand for several pieces: what is beside this one is no fault then.
        let others:HashSet<usize>=ids.iter().filter_map(|id|stands.get(id)).flatten().copied().filter(|o|o!=p).collect();
        let mut all=d.tris.clone();
        for o in others {all.extend(disc(o).into_iter().flat_map(|d|d.tris));}
        let mut name=names[p].clone();name.truncate(60);
        line(*p,d,&name,&ours,&all,&solid,cut)
    }).collect()
}
