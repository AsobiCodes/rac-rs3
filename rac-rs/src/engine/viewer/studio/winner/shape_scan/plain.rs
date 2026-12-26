//! `--plain-scan`: where our scenery is a smooth plate and the disc's surface has a drawing, stands over it, or leaves it out, without a window or a
//! game. A line for every piece of the disc and each of its three kinds of surface (`F` = what the player can stand on by the map's collision, `U` = other faces that look up: he may stand there on something that moves; `W` = all else): how much
//! of it is there, share with nothing drawn near it, share where ours lies more than 5 cm over it, contrast of both pictures over 60 cm (spread of
//! the brightness by its mean), relief of ours there (cm), the page of ours most of it wears with its key, and of the
//! whole piece the share of its foot (lowest fifth, at most 1 m, of what is over 1.5 m high) with nothing drawn within 25 cm: a pillar that ends in the air.
use super::*;
use std::collections::BTreeMap;
use crate::viewer::own_shape::page_key;
/// Points looked at on a piece, and the square of points round each that its contrast is taken from.
const LOOKS:usize=400;
const ACROSS:i32=2;
const STEP:f32=0.15;
/// How far along the normal the drawn surface is looked for (metres).
const DEEP:f32=0.6;
type Uv=[[f32;2];3];
/// Faces with what they wear.
#[derive(Default)]
struct Dressed {tris:Vec<Tri>,wear:Vec<(usize,Uv)>}
/// Brightness of a picture with the size it is looked at.
struct Dim {w:usize,h:usize,v:Vec<f32>}
fn grey(p:&[u8])->f32 {0.3*f32::from(p[0])+0.59*f32::from(p[1])+0.11*f32::from(p[2])}
impl Dim {
    fn at(&self,uv:[f32;2])->f32 {
        let k=|v:f32,n:usize|((v.rem_euclid(1.)*n as f32) as usize).min(n-1);
        self.v[k(uv[1],self.h)*self.w+k(uv[0],self.w)]
    }
}
/// Every page of the packet at 128 to 160 points a side.
fn pages(g:&Data)->Vec<Option<Dim>> {
    use rayon::prelude::*;
    let rows:Vec<[f32;8]>=bytemuck::pod_collect_to_vec(&g["pages"][..g["pages"].len()/32*32]);
    rows.par_iter().map(|p| {
        let (bank,layer)=(p[0] as usize,p[1] as usize);
        let side=*super::super::page_pics::SIDE.get(bank)?;
        let whole:usize=(0..8).map(|l|4*(side>>l)*(side>>l)).sum();
        let level=[0,2,3][bank];
        let skip:usize=(0..level).map(|l|4*(side>>l)*(side>>l)).sum();
        let n=side>>level;
        let b=g.get(&format!("bank{bank}"))?.get(layer*whole+skip..layer*whole+skip+4*n*n)?;
        Some(Dim{w:n,h:n,v:b.chunks_exact(4).map(grey).collect()})
    }).collect()
}
struct Hit {h:f32,face:usize,uv:[f32;2]}
/// The face over p that lies nearest to it along n, within DEEP both ways.
fn meet(g:&Grid,wear:&[(usize,Uv)],p:V,n:V)->Option<Hit> {
    let mut best:Option<Hit>=None;
    let mut last=None;
    let mut s=-DEEP;
    while s<=DEEP {
        let c=g.at(add(p,n,s));
        if last!=Some(c) {
            last=Some(c);
            for &i in g.cubes.get(&c).map_or(&[][..],|v|v) {
                let t=&g.tris[i as usize];
                let Some((h,_))=through(p,n,t).filter(|h|h.0.abs()<=DEEP) else {continue;};
                if best.as_ref().is_some_and(|b|b.h.abs()<=h.abs()) {continue;}
                let q=add(p,n,h);
                let w=wide(t);let l=dot(w,w).max(1e-20);
                let (a,b)=(dot(cross(sub(q,t[0]),sub(t[2],t[0])),w)/l,dot(cross(sub(t[1],t[0]),sub(q,t[0])),w)/l);
                let u=&wear[i as usize].1;
                best=Some(Hit{h,face:i as usize,uv:std::array::from_fn(|k|u[0][k]+a*(u[1][k]-u[0][k])+b*(u[2][k]-u[0][k]))});
            }
        }
        s+=0.25*g.side;
    }
    best
}
/// Contrast of what is drawn round p, its relief, and the hit in the middle.
fn around(g:&Grid,d:&Dressed,look:&dyn Fn(usize,[f32;2])->Option<f32>,p:V,n:V)->Option<(f32,f32,Hit)> {
    let mid=meet(g,&d.wear,p,n)?;
    let side=if n[2].abs()<0.9 {[0.,0.,1.]} else {[1.,0.,0.]};
    let a=cross(side,n);let l=long(a).max(1e-9);let a=a.map(|v|v/l);
    let b=cross(n,a);
    let (mut v,mut h)=(Vec::new(),Vec::new());
    for x in -ACROSS..=ACROSS {for y in -ACROSS..=ACROSS {
        let q=add(add(p,a,x as f32*STEP),b,y as f32*STEP);
        let Some(k)=meet(g,&d.wear,q,n) else {continue;};
        if (k.h-mid.h).abs()>0.25 {continue;}
        if let Some(c)=look(d.wear[k.face].0,k.uv) {v.push(c);h.push(k.h);}
    }}
    if v.len()<8 {return None;}
    let spread=|v:&[f32]| {let m=v.iter().sum::<f32>()/v.len() as f32;(m,(v.iter().map(|x|(x-m)*(x-m)).sum::<f32>()/v.len() as f32).sqrt())};
    let (m,s)=spread(&v);
    Some((s/m.max(8.),100.*spread(&h).1,mid))
}
#[derive(Default)]
struct Sum {n:usize,bare:usize,over:usize,disc:Vec<f32>,ours:Vec<f32>,relief:Vec<f32>,wear:BTreeMap<usize,usize>}
fn mean(v:&[f32])->f32 {v.iter().sum::<f32>()/v.len().max(1) as f32}
type Pictures=HashMap<u32,rac_formats::level::Texture>;

/// The bodies of a map: their rows, and which of them are drawn (row, box). Faces are made only for the ones beside a piece and dropped after it.
struct Bodies<'a> {g:&'a Data,rows:&'a [[f32;24]],drawn:Vec<(usize,[V;2])>}
/// Side of the cubes round the points looked at.
const CUBE:f32=0.8;
/// More faces than this beside one piece are not kept.
const MOST:usize=1_000_000;
impl Bodies<'_> {
    /// All faces within reach of these points.
    fn near(&self,p:&Piece,at:&[V])->Dressed {
        let cube=|v:V|v.map(|x|(x/CUBE).floor() as i32);
        let mut take=HashSet::new();
        for c in at.iter().map(|q|cube(*q)).collect::<HashSet<_>>() {
            for i in 0..27 {take.insert([c[0]+i%3-1,c[1]+i/3%3-1,c[2]+i/9-1]);}
        }
        let b=hull(&p.tris);
        let (lo,hi)=(b[0].map(|v|v-1.),b[1].map(|v|v+1.));
        let mut out=Dressed::default();
        for (id,_) in self.drawn.iter().filter(|(_,h)|(0..3).all(|k|h[0][k]<=hi[k] && h[1][k]>=lo[k])) {
            for (page,t,uv,_) in skins::faces(self.g,&self.rows[*id]).into_iter().flatten() {
                if !t.iter().flatten().all(|v|v.is_finite()) {continue;}
                let h=hull(std::slice::from_ref(&t));
                if !(0..3).all(|k|h[0][k]<=hi[k] && h[1][k]>=lo[k]) {continue;}
                let (a,b)=(cube(h[0]),cube(h[1]));
                let n:i64=(0..3).map(|k|i64::from(b[k]-a[k])+1).product();
                let here=n>512 || (a[0]..=b[0]).any(|x|(a[1]..=b[1]).any(|y|(a[2]..=b[2]).any(|z|take.contains(&[x,y,z]))));
                if here {out.tris.push(t);out.wear.push((page,uv));}
            }
            if out.tris.len()>MOST {break;}
        }
        out
    }
}
/// One piece of the disc against everything that is drawn round it.
fn piece(p:&Piece,bodies:&Bodies,dims:&[Option<Dim>],pictures:&Pictures,floor:&Grid)->([Sum;3],f32) {
    let (_,all)=points(&p.tris);
    let looks:Vec<(V,usize)>=all.iter().step_by((all.len()/LOOKS).max(1)).copied().collect();
    let low=low(p,&all);
    let near=bodies.near(p,&looks.iter().map(|q|q.0).chain(low.iter().copied()).collect::<Vec<_>>());
    let disc=Dressed{tris:p.tris.clone(),wear:p.wear.iter().map(|(k,u)|(page_key(*k) as usize,*u)).collect()};
    let (ours,theirs)=(Grid::new(&near.tris,0.4),Grid::new(&disc.tris,0.4));
    let see=|k:usize,uv:[f32;2]| {
        let t=pictures.get(&(k as u32))?;
        let q=|v:f32,n:usize|((v.rem_euclid(1.)*n as f32) as usize).min(n-1);
        t.rgba.get(q(uv[1],t.h)*t.w+q(uv[0],t.w)).map(|p|grey(p))
    };
    let mine=|k:usize,uv:[f32;2]|dims.get(k)?.as_ref().map(|d|d.at(uv));
    let mut out:[Sum;3]=Default::default();
    for (q,i) in &looks {
        let mut n=flat(&p.tris[*i]);
        let up=dot(n,p.up).abs()>0.8;
        if up && dot(n,p.up)<0. {n=n.map(|v|-v);}
        let stands=up && floor.near(*q,0.12,&|t|dot(flat(t),n).abs()>0.95);
        let s=&mut out[if stands {0} else if up {1} else {2}];
        s.n+=1;
        if !ours.near(*q,0.39,&|_|true) {s.bare+=1;continue;}
        let Some(d)=around(&theirs,&disc,&see,*q,n) else {continue;};
        let Some(m)=around(&ours,&near,&mine,*q,n) else {continue;};
        if m.2.h>0.05 {s.over+=1;}
        s.disc.push(d.0);s.ours.push(m.0);s.relief.push(m.1);
        *s.wear.entry(near.wear[m.2.face].0).or_default()+=1;
    }
    let gone=low.iter().filter(|q|!ours.near(**q,0.25,&|_|true)).count();
    (out,gone as f32/low.len().max(1) as f32)
}
/// Points on the foot of a piece; none on one that is low.
fn low(p:&Piece,all:&[(V,usize)])->Vec<V> {
    let b=hull(&p.tris);
    let high=b[1][2]-b[0][2];
    let top=b[0][2]+(0.2*high).min(1.);
    let low:Vec<V>=all.iter().map(|q|q.0).filter(|q|high>=1.5 && q[2]<top).collect();
    if low.len()<6 {Vec::new()} else {low}
}
pub(in super::super) fn scan(mut g:Data,disc:&(dyn Fn(usize)->Option<Piece>+Sync),count:usize,pictures:&Pictures,floor:&[Tri])->Vec<String> {
    use rayon::prelude::*;
    let rows:Vec<[f32;24]>=bytemuck::pod_collect_to_vec(&g["instances"][..g["instances"].len()/96*96]);
    let swaps:Vec<[u32;2]>=g.get("source_replacements").map(|b|bytemuck::pod_collect_to_vec(&b[..b.len()/8*8])).unwrap_or_default();
    let gone:HashSet<usize>=swaps.iter().map(|p|p[0] as usize).collect();
    let mut names:HashMap<usize,Vec<(usize,String)>>=HashMap::new();
    for (id,l) in g.get("instances.tsv").and_then(|t|std::str::from_utf8(t).ok()).unwrap_or("").lines().skip(1).enumerate() {
        let w:Vec<&str>=l.split_whitespace().collect();
        if let Some(p)=w.get(4).and_then(|p|p.parse().ok()) {names.entry(p).or_default().push((id,format!("{}{}:{}",if gone.contains(&id) {"new_"} else {""},w[1],w[2])));}
    }
    let keys:Vec<String>=g.get("catalog.tsv").and_then(|t|std::str::from_utf8(t).ok()).unwrap_or("").lines().map(|l|l.split_whitespace().next().unwrap_or("-").to_owned()).collect();
    let dims=pages(&g);
    // Pictures, reliefs and the room for the rays are several GB and not asked any more.
    g.retain(|k,_|matches!(k.as_str(),"vertices"|"indices"|"batches"));
    let g=&g;
    super::limit::read();
    // Small things hide no floor and no wall.
    let drawn=rows.iter().enumerate().filter(|(id,r)|r[23]>=0. && !gone.contains(id) && r[16].max(r[17]).max(r[18])>0.3)
        .map(|(id,r)|(id,[[r[12]-r[16],r[13]-r[17],r[14]-r[18]],[r[12]+r[16],r[13]+r[17],r[14]+r[18]]])).collect();
    let bodies=Bodies{g,rows:&rows,drawn};
    let solid=Grid::new(floor,0.5);
    let Ok(pool)=rayon::ThreadPoolBuilder::new().num_threads(4).build() else {return Vec::new();};
    pool.install(||(0..count).into_par_iter().filter_map(|p| {
        let d=disc(p)?;
        let b=hull(&d.tris);
        let size=sub(b[1],b[0]);
        if long(size)<1.5 || d.tris.is_empty() {return None;}
        let (s,foot)=piece(&d,&bodies,&dims,pictures,&solid);
        let area:f32=d.tris.iter().map(|t|0.5*long(wide(t))).sum();
        let all=s.iter().map(|s|s.n).sum::<usize>().max(1) as f32;
        let who=names.get(&p).map_or_else(||"-".to_owned(),|l|l.iter().map(|x|x.1.as_str()).collect::<Vec<_>>().join("+")).chars().take(60).collect::<String>();
        let lines:Vec<String>=s.iter().zip(["F","U","W"]).filter(|(s,_)|s.n>0).map(|(s,k)| {
            let page=s.wear.iter().max_by_key(|p|p.1).map(|p|*p.0);
            let share=|n:usize|n as f32/s.n as f32;
            format!("{k}\t{}\t{p}\t{who}\t{:.3} {:.3} {:.3}\t{:.1} {:.1} {:.1}\t{:.1}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{:.2}\t{}\t{}\t{foot:.2}",d.name,
                0.5*(b[0][0]+b[1][0]),0.5*(b[0][1]+b[1][1]),0.5*(b[0][2]+b[1][2]),size[0],size[1],size[2],area*s.n as f32/all,share(s.bare),share(s.over),
                mean(&s.disc),mean(&s.ours),mean(&s.relief),page.map_or(-1,|p|p as i64),page.and_then(|p|keys.get(p)).map_or("-",String::as_str))
        }).collect();
        Some(lines.join("\n"))
    }).collect())
}
