//! How far each coarser form of a mesh stands off its full form, measured on the triangles themselves once per map, and the distance
//! at which that is `step_px` pixels on a 2560 x 1440 picture. A packet's own switch distances only ever grow by this.
use super::sources::Packet;
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize,Ordering::Relaxed};
type V=[f32;3];
/// Pixels of one metre in one metre distance on 2560 x 1440 (bands.rs uses the same).
pub(super) const FOCAL:f32=1922.56;
/// Points of the full form of a plant that are measured.
const POINTS:usize=48;
/// Points of any other form, half of them spread by area, half by triangle (fine parts have many small ones).
const EXACT:usize=384;
/// With the one rule for all (`all`): more points, because small parts must not slip through between them.
const DENSE:usize=1024;
/// One rule for every scenery path and class: a coarser form only where no surface of either form lies further than step_px from the same
/// material of the other, seen from the same side. RAC_TUNE step_all=0: the older rules (locks by class, groups of originals by metres).
pub(in crate::viewer) fn all()->bool {crate::devtune::f32("step_all",1.)>0.5 && crate::devtune::f32("step_px",2.)>0.}

/// How strictly the coarser forms of a group are measured.
#[derive(Clone,Copy,PartialEq)]
pub(super) enum Rule {
    /// Every surface against the same material seen from the same side.
    Whole,
    /// Low ground cover: blades a few centimetres long, tens of thousands of them. Every point both ways, but a blade may be stood for by
    /// one that looks the other way. By `Whole` it would keep all its triangles to the horizon.
    Cover,
    /// Leaves: nine of ten points.
    Leaves,
}

fn sub(a:V,b:V)->V {std::array::from_fn(|i|a[i]-b[i])}
fn dot(a:V,b:V)->f32 {a[0]*b[0]+a[1]*b[1]+a[2]*b[2]}
/// Squared distance of a point to a segment that starts at `w` away from it.
fn edge(w:V,e:V)->f32 {
    let t=(dot(w,e)/dot(e,e).max(1e-20)).clamp(0.,1.);
    let d:V=std::array::from_fn(|i|w[i]-e[i]*t);
    dot(d,d)
}
fn to_face(p:V,[a,b,c]:[V;3])->f32 {
    let (ab,ac,ap)=(sub(b,a),sub(c,a),sub(p,a));
    let n=[ab[1]*ac[2]-ab[2]*ac[1],ab[2]*ac[0]-ab[0]*ac[2],ab[0]*ac[1]-ab[1]*ac[0]];
    let nn=dot(n,n);
    if nn>1e-20 {
        let (d00,d01,d11,d20,d21)=(dot(ab,ab),dot(ab,ac),dot(ac,ac),dot(ap,ab),dot(ap,ac));
        let (v,w)=((d11*d20-d01*d21)/nn,(d00*d21-d01*d20)/nn);
        if v>=0. && w>=0. && v+w<=1. {let h=dot(ap,n);return h*h/nn;}
    }
    edge(ap,ab).min(edge(ap,ac)).min(edge(sub(p,b),sub(c,b)))
}

struct Mesh<'a> {v:&'a [[f32;8]],ix:&'a [u32],batches:&'a [[u32;4]]}
impl Mesh<'_> {
    fn faces(&self,k:usize)->Option<&[u32]> {
        let [start,a,b,_]=*self.batches.get(k)?;
        self.ix.get(start as usize..start as usize+(a+b) as usize)
    }
    fn at(&self,i:u32)->V {self.v.get(i as usize).map_or([0.;3],|v|[v[0],v[1],v[2]])}
    /// Local units: nine of ten points of the full form lie closer than this to the form `k`.
    fn error(&self,full:usize,k:usize)->Option<f32> {
        let (near,far)=(self.faces(full)?,self.faces(k)?);
        if near.is_empty() || far.is_empty() {return None;}
        let n=POINTS.min(near.len());
        let mut off:Vec<f32>=(0..n).map(|s|{
            let p=self.at(near[s*near.len()/n]);
            far.chunks_exact(3).map(|t|to_face(p,[self.at(t[0]),self.at(t[1]),self.at(t[2])])).fold(f32::INFINITY,f32::min)
        }).collect();
        off.sort_unstable_by(f32::total_cmp);
        Some(off[(n*9/10).min(n-1)].sqrt())
    }
}

/// A mesh as triangles with the ball around each, to pass over most of them.
struct Skin(Vec<([V;3],V,f32)>);
fn cross(a:V,b:V)->V {[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
/// The same surface: the triangles of one material, and points of it with the side they are seen from.
type Seen=(V,V);
impl Skin {
    fn new(m:&Mesh,ix:&[u32])->Self {
        Self::of(ix.chunks_exact(3).map(|t|[m.at(t[0]),m.at(t[1]),m.at(t[2])]))
    }
    /// Points spread over the area and over the triangles, and the outermost corners, each with its triangle's direction.
    fn seen(&self,n:usize)->Vec<Seen> {
        let face=|t:&[V;3]|{let n=cross(sub(t[1],t[0]),sub(t[2],t[0]));let l=dot(n,n).sqrt();if l>1e-12 {n.map(|x|x/l)} else {[0.;3]}};
        let area:Vec<f32>=self.0.iter().scan(0.,|sum,(t,..)|{let c=cross(sub(t[1],t[0]),sub(t[2],t[0]));*sum+=dot(c,c).sqrt();Some(*sum)}).collect();
        let (len,whole)=(self.0.len(),area.last().copied().unwrap_or(0.));
        if len==0 {return Vec::new();}
        const AT:[V;4]=[[1.,0.,0.],[0.,1.,0.],[0.,0.,1.],[0.34,0.33,0.33]];
        let n=n.min(len*6).max(8);
        let mut out:Vec<Seen>=(0..n).map(|s|{
            let k=if s%2==0 {area.partition_point(|&a|a<whole*(s as f32+0.5)/n as f32).min(len-1)} else {s*len/n};
            let (t,w)=(&self.0[k].0,AT[s/2%4]);
            (std::array::from_fn(|i|(0..3).map(|k|w[k]*t[k][i]).sum()),face(t))
        }).collect();
        for i in 0..3 {for sign in [1f32,-1.] {
            let best=self.0.iter().flat_map(|(t,..)|t.iter().map(move|p|(p,t))).max_by(|a,b|(a.0[i]*sign).total_cmp(&(b.0[i]*sign)));
            if let Some((p,t))=best {out.push((*p,face(t)));}
        }}
        out
    }
    /// As `furthest`, but only surface that looks to the same side counts. More than `enough` is not measured further.
    fn apart(&self,points:&[Seen],enough:f32)->f32 {
        // Neighbours in blocks with a ball around each, so most triangles are passed over a block at a time.
        let (mut lo,mut hi)=([f32::INFINITY;3],[f32::NEG_INFINITY;3]);
        for (_,c,_) in &self.0 {for i in 0..3 {lo[i]=lo[i].min(c[i]);hi[i]=hi[i].max(c[i]);}}
        let place=|c:&V|{
            let q:[u32;3]=std::array::from_fn(|i|((c[i]-lo[i])/(hi[i]-lo[i]).max(1e-9)*31.) as u32&31);
            (0..5).fold(0u32,|k,b|k|(q[0]>>b&1)<<(3*b)|(q[1]>>b&1)<<(3*b+1)|(q[2]>>b&1)<<(3*b+2))
        };
        let mut order:Vec<usize>=(0..self.0.len()).collect();
        order.sort_by_cached_key(|&i|place(&self.0[i].1));
        let list:Vec<([V;3],V,f32,V)>=order.iter().map(|&i|{let (t,c,r)=self.0[i];(t,c,r,cross(sub(t[1],t[0]),sub(t[2],t[0])))}).collect();
        let blocks:Vec<(V,f32,&[([V;3],V,f32,V)])>=list.chunks(16).map(|b|{
            let c:V=std::array::from_fn(|i|b.iter().map(|t|t.1[i]).sum::<f32>()/b.len() as f32);
            (c,b.iter().map(|t|{let d=sub(t.1,c);dot(d,d).sqrt()+t.2}).fold(0.,f32::max),b)
        }).collect();
        let mut worst=0f32;
        for (p,n) in points {
            let mut best=f32::INFINITY;
            for (c,r,b) in &blocks {
                let d=sub(*p,*c);
                let reach=best+r;
                if dot(d,d)>=reach*reach {continue;}
                for (t,c,r,side) in *b {
                    if dot(*side,*n)<0. {continue;}
                    let d=sub(*p,*c);
                    let reach=best+r;
                    if dot(d,d)<reach*reach {best=best.min(to_face(*p,*t).sqrt());}
                }
                if best<=worst {break;}
            }
            worst=worst.max(best);
            if worst>enough {break;}
        }
        worst
    }
    fn of(list:impl Iterator<Item=[V;3]>)->Self {
        Self(list.map(|t|{
            let c:V=std::array::from_fn(|i|(t[0][i]+t[1][i]+t[2][i])/3.);
            (t,c,t.iter().map(|&p|{let d=sub(p,c);dot(d,d)}).fold(0.,f32::max).sqrt())
        }).collect())
    }
    fn points(&self)->Vec<V> {
        let area:Vec<f32>=self.0.iter().scan(0.,|sum,(t,..)|{
            let (a,b)=(sub(t[1],t[0]),sub(t[2],t[0]));
            *sum+=(dot(a,a)*dot(b,b)-dot(a,b).powi(2)).max(0.).sqrt();
            Some(*sum)
        }).collect();
        let (n,all)=(self.0.len(),area.last().copied().unwrap_or(0.));
        // Corners in turn, and places inside: a coarser form leaves its full one at both.
        const AT:[V;4]=[[1.,0.,0.],[0.,1.,0.],[0.,0.,1.],[0.34,0.33,0.33]];
        (0..EXACT).map(|s|{
            let t=if s%2==0 {area.partition_point(|&a|a<all*(s as f32+0.5)/EXACT as f32).min(n-1)} else {s*n/EXACT};
            let w=AT[s/2%4];
            std::array::from_fn(|i|(0..3).map(|k|w[k]*self.0[t].0[k][i]).sum())
        }).collect()
    }
    /// The distance of the point that is furthest from this mesh.
    fn furthest(&self,points:&[V])->f32 {
        let mut worst=0f32;
        for &p in points {
            let mut best=f32::INFINITY;
            for (t,c,r) in &self.0 {
                let d=sub(p,*c);
                let reach=best+r;
                if dot(d,d)<reach*reach {best=best.min(to_face(p,*t).sqrt());}
                if best<=worst {break;} // cannot be the worst any more
            }
            worst=worst.max(best);
        }
        worst
    }
}
/// A form as its materials: key and triangles.
type Parts=std::collections::BTreeMap<u32,Skin>;
/// Local units: how far any surface of one form lies from the same material of the other, seen from the same side. Infinite: a material
/// is missing. So nothing may move, vanish, stick out, open or change its picture by more.
fn between_parts(near:&Parts,far:&Parts)->Option<f32> {
    let whole=near.values().map(|s|s.0.len()).sum::<usize>();
    if whole==0 || far.values().all(|s|s.0.is_empty()) {return None;}
    let (mut lo,mut hi)=([f32::INFINITY;3],[f32::NEG_INFINITY;3]);
    for p in near.values().flat_map(|s|&s.0).flat_map(|t|t.0) {for i in 0..3 {lo[i]=lo[i].min(p[i]);hi[i]=hi[i].max(p[i]);}}
    let size=dot(sub(hi,lo),sub(hi,lo)).sqrt();
    let mut worst=0f32;
    for (key,a) in near {
        if a.0.is_empty() {continue;}
        let Some(b)=far.get(key).filter(|b|!b.0.is_empty()) else{return Some(f32::INFINITY)};
        let n=(DENSE*a.0.len()/whole).max(64);
        worst=worst.max(b.apart(&a.seen(n),size*0.5));
        if worst<size*0.5 {worst=worst.max(a.apart(&b.seen(n),size*0.5));}
        if worst>=size*0.5 {return Some(f32::INFINITY);}
    }
    Some(worst)
}
/// The same for a form of a scene layer: (material, its range in `ix`).
pub(in crate::viewer) fn layer(at:&dyn Fn(u32)->V,ix:&[u32],near:&[(usize,std::ops::Range<u32>)],far:&[(usize,std::ops::Range<u32>)])->Option<f32> {
    let parts=|list:&[(usize,std::ops::Range<u32>)]|list.iter().map(|(m,r)|(*m as u32,Skin::of(
        ix[r.start as usize..r.end as usize].chunks_exact(3).map(|t|[at(t[0]),at(t[1]),at(t[2])])))).collect::<Parts>();
    between_parts(&parts(near),&parts(far))
}
impl Mesh<'_> {
    fn parts(&self,k:usize)->Option<Parts> {
        let mut list:std::collections::BTreeMap<u32,Vec<[V;3]>>=Default::default();
        for t in self.faces(k)?.chunks_exact(3) {
            let page=self.v.get(t[0] as usize).map_or(0,|v|v[3].to_bits());
            list.entry(page).or_default().push([self.at(t[0]),self.at(t[1]),self.at(t[2])]);
        }
        Some(list.into_iter().map(|(k,l)|(k,Skin::of(l.into_iter()))).collect())
    }
    /// Local units: no point of either form lies further than this from the other. So no part, corner, edge or flat piece may move,
    /// vanish or stick out by more, not only the outline as a whole.
    fn largest(&self,full:usize,k:usize,rule:Rule)->Option<f32> {
        if all() && rule==Rule::Whole {return between_parts(&self.parts(full)?,&self.parts(k)?);}
        let (near,far)=(Skin::new(self,self.faces(full)?),Skin::new(self,self.faces(k)?));
        if near.0.is_empty() || far.0.is_empty() {return None;}
        Some(far.furthest(&near.points()).max(near.furthest(&far.points())))
    }
}

/// The error of a new form that shares the vertices of the full one.
pub(super) fn between(v:&[[f32;8]],full:&[u32],form:&[u32],rule:Rule)->Option<f32> {
    let ix=[full,form].concat();
    let n=full.len() as u32;
    let batches=[[0,n,0,0],[n,form.len() as u32,0,0]];
    let mesh=Mesh {v,ix:&ix,batches:&batches};
    if rule==Rule::Leaves {mesh.error(0,1)} else {mesh.largest(0,1,rule)}
}

/// For each group of forms (by its first batch) the error of its forms 1 and 2 in local units.
pub(super) fn measure(data:&scene_winner::Data,rule:&(dyn Fn(usize)->Rule+Sync))->Option<HashMap<usize,[f32;2]>> {
    let began=std::time::Instant::now();
    let mesh=Mesh {v:bytemuck::try_cast_slice(data.get("vertices")?).ok()?,ix:bytemuck::try_cast_slice(data.get("indices")?).ok()?,
        batches:bytemuck::try_cast_slice(data.get("batches")?).ok()?};
    let mut groups:HashMap<usize,usize>=HashMap::new();
    for row in data.get("instances")?.chunks_exact(96) {
        let row:[f32;24]=bytemuck::pod_read_unaligned(row);
        if row[22]>1. && row[23]>=0. {groups.insert(row[15] as usize,row[22] as usize);}
    }
    let list:Vec<(usize,usize)>=groups.into_iter().collect();
    let next=AtomicUsize::new(0);
    let threads=std::thread::available_parallelism().map_or(4,|n|n.get()/2).clamp(1,12);
    let out:HashMap<usize,[f32;2]>=std::thread::scope(|s|{
        let jobs:Vec<_>=(0..threads).map(|_|s.spawn(||{
            let mut mine=Vec::new();
            while let Some(&(first,n))=list.get(next.fetch_add(1,Relaxed)) {
                let e=|k:usize|if k<n {(match rule(first) {Rule::Leaves=>mesh.error(first,first+k),r=>mesh.largest(first,first+k,r)}).unwrap_or(f32::INFINITY)} else {0.};
                mine.push((first,[e(1),e(2)]));
            }
            mine
        })).collect();
        jobs.into_iter().flat_map(|j|j.join().unwrap_or_default()).collect()
    });
    eprintln!("winner: measured the coarser forms of {} meshes in {:.2} s",out.len(),began.elapsed().as_secs_f32());
    Some(out)
}

/// The depths from which the forms 1 and 2 may be drawn, for one placement.
/// The largest scale of a placement.
pub(super) fn scale(row:&[f32;24])->f32 {
    (0..3).map(|c|(0..3).map(|r|row[4*r+c]*row[4*r+c]).sum::<f32>()).fold(0.,f32::max).sqrt()
}
pub(super) fn depths(e:[f32;2],row:&[f32;24],px:f32)->[f32;2] {
    let scale=scale(row);
    e.map(|e|(e*scale*FOCAL/px).min(1e9))
}

/// One line per class: how many placements have several forms, their usual switch depths and the triangles of each form.
pub(super) fn table(p:&Packet,data:&scene_winner::Data,when:&str) {
    let Some(batches)=data.get("batches").and_then(|b|bytemuck::try_cast_slice::<u8,[u32;4]>(b).ok()) else{return};
    let class=classes(p);
    let mut rows:std::collections::BTreeMap<&str,(Vec<f32>,Vec<f32>,[u64;3])>=Default::default();
    for (id,row) in p.rows.iter().enumerate() {
        if row[22]<=1. || row[23]<0. {continue;}
        let e=rows.entry(&class[id]).or_default();
        e.0.push(row[20]);
        e.1.push(row[21]);
        for k in 0..3 {
            let b=batches.get(row[15] as usize+k.min(row[22] as usize-1)).copied().unwrap_or_default();
            e.2[k]+=u64::from(b[1]+b[2])/3;
        }
    }
    for (name,(mut a,mut b,t)) in rows {
        a.sort_unstable_by(f32::total_cmp);
        b.sort_unstable_by(f32::total_cmp);
        let n=a.len();
        let q=|v:&[f32]|[0.1,0.5,0.9].map(|x|v[(n as f32*x) as usize].min(99999.));
        eprintln!("winner: steps {when}: {name}: {n} placements, middle from {:.0?} m, far from {:.0?} m (a tenth, half, nine tenths), triangles each {:?}",
            q(&a),q(&b),t.map(|x|x/n as u64));
    }
}

/// The class of each placement; a stand-in has the class of what it stands for.
pub(in crate::viewer) fn classes(p:&Packet)->Vec<String> {
    let mut out=vec!["other".to_owned();p.rows.len()];
    for (name,m) in &p.layers {
        for &id in m.values() {
            out[id]=name.clone();
            if let Some(&to)=p.replaced.get(&id) {out[to]=format!("{name} stand-in");}
        }
    }
    out
}
