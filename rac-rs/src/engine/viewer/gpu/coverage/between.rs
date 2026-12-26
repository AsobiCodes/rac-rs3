//! Forms of our own below the full mesh, made from it when a map is read. The packet's middle form of a plant has a twentieth of its
//! triangles: far too coarse near by, while the full one is far too heavy fifty metres away. The new forms keep vertices of the full one
//! (edge collapse by plane distance), so only triangle lists are added. Each waits for its own measured error (error.rs); one that has no
//! more triangles than a form of the packet and stands off no further takes that form's place (RAC_TUNE step_forms=0: at most two, never that).
use std::cmp::Reverse;
use std::collections::{BinaryHeap,HashMap};
use std::sync::atomic::{AtomicUsize,Ordering::Relaxed};
type D=[f64;3];
/// Below this the full form is cheap enough at any distance.
const HEAVY:usize=800;
/// The new forms as shares of the full one, and the fewest triangles of one.
const PARTS:[f32;5]=[0.4,0.2,0.1,0.05,0.025];
const LEAST:usize=60;
/// Of the packet's forms only the shape is measured, not how their picture sits: one of ours may be this much further off and still goes before.
const UNSEEN:f32=2.;
const HEAVY_OLD:usize=2500;
const PARTS_OLD:[f32;2]=[0.33,0.1];
/// RAC_TUNE step_px: the most a coarser form may be off, in pixels of a 2560 x 1440 picture (`Packet::pace` turns them into those on the screen).
pub(in crate::viewer) fn limit()->f32 {crate::devtune::f32("step_px",2.)}
/// RAC_TUNE step_far: beyond 30 m a plant may be this many times the limit off (1 = the same limit at any distance).
pub(super) fn loosen(depth:f32)->f32 {
    let k=crate::devtune::f32("step_far",1.).max(1.);
    if depth<1e9 {depth.min((depth/k).max(30.))} else {depth}
}
pub(super) fn many()->bool {crate::devtune::f32("step_forms",0.)>0.5}

fn sub(a:D,b:D)->D {std::array::from_fn(|i|a[i]-b[i])}
fn dot(a:D,b:D)->f64 {a[0]*b[0]+a[1]*b[1]+a[2]*b[2]}
fn cross(a:D,b:D)->D {[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}

/// Squared distance of a point to a triangle, and the weights of its corners at the nearest place.
fn near(p:D,[a,b,c]:[D;3])->(f64,D) {
    let (ab,ac,ap)=(sub(b,a),sub(c,a),sub(p,a));
    let n=cross(ab,ac);
    let nn=dot(n,n);
    if nn>1e-24 {
        let (v,w)=(dot(cross(ap,ac),n)/nn,dot(cross(ab,ap),n)/nn);
        if v>=0. && w>=0. && v+w<=1. {return (dot(ap,n).powi(2)/nn,[1.-v-w,v,w]);}
    }
    let side=|a:D,b:D,i:usize,j:usize|{
        let e=sub(b,a);
        let w=sub(p,a);
        let t=(dot(w,e)/dot(e,e).max(1e-30)).clamp(0.,1.);
        let d:D=std::array::from_fn(|i|w[i]-e[i]*t);
        let mut at=[0.;3];
        at[i]=1.-t;
        at[j]=t;
        (dot(d,d),at)
    };
    [side(a,b,0,1),side(b,c,1,2),side(c,a,2,0)].into_iter().min_by(|x,y|x.0.total_cmp(&y.0)).unwrap_or((f64::MAX,[1.,0.,0.]))
}
/// A change of baked colour or of the shading below this share is not seen, one of `SHADE.1` more counts as if the place were not there.
const SHADE:(f64,f64)=(0.06,0.33);
/// The picture may slide by twice what an edge may move.
const SLIDE:f64=0.5;
/// Colour (1 = neutral) and direction of a vertex.
fn skin(v:&[f32;8])->[f64;6] {
    let (c,n)=(v[6].to_bits().to_le_bytes(),v[7].to_bits().to_le_bytes());
    std::array::from_fn(|k|if k<3 {f64::from(c[k])/128.} else {f64::from(n[k-3] as i8)/127.})
}
/// The sum of squared distances to planes, each weighted: symmetric 4 x 4.
#[derive(Clone,Copy,Default)]
struct Planes([f64;10],f64);
impl Planes {
    fn add(&mut self,n:D,d:f64,w:f64) {
        let v=[n[0],n[1],n[2],d];
        let mut k=0;
        for i in 0..4 {for j in i..4 {self.0[k]+=v[i]*v[j]*w;k+=1;}}
        self.1+=w;
    }
    fn join(&mut self,o:&Planes) {for (a,b) in self.0.iter_mut().zip(o.0) {*a+=b;} self.1+=o.1;}
    fn at(&self,p:D)->f64 {
        let v=[p[0],p[1],p[2],1.];
        let (mut k,mut s)=(0,0.);
        for i in 0..4 {for j in i..4 {s+=self.0[k]*v[i]*v[j]*if i==j {1.} else {2.};k+=1;}}
        s.max(0.)
    }
}

/// Corners are the packet's vertices, counted from 0 in the order they come (`own`: their number in the packet); places are the points
/// they stand on (several vertices may share one).
struct Net {
    v:Vec<[f32;8]>,own:Vec<u32>,
    place:Vec<usize>,at:Vec<D>,cost:Vec<Planes>,open:Vec<bool>,
    tris:Vec<[u32;3]>,gone:Vec<bool>,round:Vec<Vec<usize>>,stamp:Vec<u32>,left:usize,
    /// How far what was given up at a place may lie from the mesh by now, and whether the price counts it.
    lost:Vec<f64>,even:bool,
    /// Metres that one unit of the picture covers at a vertex, across and up, and the place that each place has gone over to.
    grain:Vec<[f64;2]>,heir:Vec<usize>,
}
impl Net {
    /// `even`: by distance alone, so that a small leaf is not given up before a large one; else by area.
    fn new(v:&[[f32;8]],ix:&[u32],even:bool)->Option<Self> {
        let mut n=Net {v:Vec::new(),own:Vec::new(),place:Vec::new(),at:Vec::new(),cost:Vec::new(),open:Vec::new(),
            tris:Vec::new(),gone:Vec::new(),round:Vec::new(),stamp:Vec::new(),left:0,lost:Vec::new(),even,grain:Vec::new(),heir:Vec::new()};
        let mut points:HashMap<[u32;3],usize>=HashMap::new();
        let mut known:HashMap<u32,u32>=HashMap::new();
        let mut flat:Vec<u32>=Vec::with_capacity(ix.len());
        for &i in ix {
            if let Some(&k)=known.get(&i) {flat.push(k);continue;}
            let p=*v.get(i as usize)?;
            let at=*points.entry([p[0],p[1],p[2]].map(|x|(x+0.).to_bits())).or_insert_with(||{
                n.at.push([p[0],p[1],p[2]].map(f64::from));
                n.at.len()-1
            });
            let k=n.v.len() as u32;
            known.insert(i,k);
            flat.push(k);
            n.v.push(p);
            n.own.push(i);
            n.place.push(at);
        }
        n.tris=flat.chunks_exact(3).map(|t|[t[0],t[1],t[2]]).collect();
        n.left=n.tris.len();
        n.gone=vec![false;n.tris.len()];
        n.cost=vec![Planes::default();n.at.len()];
        n.open=vec![false;n.at.len()];
        n.round=vec![Vec::new();n.at.len()];
        n.stamp=vec![0;n.at.len()];
        n.lost=vec![0.;n.at.len()];
        n.heir=(0..n.at.len()).collect();
        n.grain=vec![[0.;2];n.v.len()];
        let mut share=vec![0f64;n.v.len()];
        for t in &n.tris {
            let p=t.map(|i|n.at[n.place[i as usize]]);
            let u=t.map(|i|n.v[i as usize]);
            let (e,f)=(sub(p[1],p[0]),sub(p[2],p[0]));
            let [du,dv,eu,ev]=[u[1][4]-u[0][4],u[1][5]-u[0][5],u[2][4]-u[0][4],u[2][5]-u[0][5]].map(f64::from);
            let flat=du*ev-dv*eu;
            if flat.abs()<1e-12 {continue;}
            let long=|a:f64,b:f64|{let d:D=std::array::from_fn(|k|(e[k]*a-f[k]*b)/flat);dot(d,d).sqrt()};
            let (g,c)=([long(ev,dv),long(eu,du)],cross(e,f));
            let wide=dot(c,c).sqrt();
            for i in t {let i=*i as usize;share[i]+=wide;for k in 0..2 {n.grain[i][k]+=g[k]*wide;}}
        }
        for (g,s) in n.grain.iter_mut().zip(share) {for x in g {*x/=s.max(1e-20);}}
        let mut sides:HashMap<[usize;2],(u32,usize)>=HashMap::new();
        for t in 0..n.tris.len() {
            let p=n.places(t);
            for k in 0..3 {
                if !n.round[p[k]].contains(&t) {n.round[p[k]].push(t);}
                let (a,b)=(p[k],p[(k+1)%3]);
                sides.entry([a.min(b),a.max(b)]).or_insert((0,t)).0+=1;
            }
            let c=n.normal(p);
            let len=dot(c,c).sqrt();
            if len<1e-14 {continue;}
            let u=c.map(|x|x/len);
            for i in p {let d=-dot(u,n.at[i]);n.cost[i].add(u,d,len/3.);}
        }
        // An open rim is the outline of a leaf: a plane upright on its triangle holds it in place.
        for ([a,b],(count,t)) in sides {
            if count!=1 || a==b {continue;}
            n.open[a]=true;
            n.open[b]=true;
            let e=sub(n.at[b],n.at[a]);
            let m=cross(e,n.normal(n.places(t)));
            let len=dot(m,m).sqrt();
            if len<1e-14 {continue;}
            let u=m.map(|x|x/len);
            for i in [a,b] {let d=-dot(u,n.at[i]);n.cost[i].add(u,d,2.*dot(e,e));}
        }
        Some(n)
    }
    fn places(&self,t:usize)->[usize;3] {self.tris[t].map(|i|self.place[i as usize])}
    fn normal(&self,p:[usize;3])->D {cross(sub(self.at[p[1]],self.at[p[0]]),sub(self.at[p[2]],self.at[p[0]]))}
    fn price(&self,from:usize,to:usize)->f64 {
        let e=sub(self.at[to],self.at[from]);
        let planes=self.cost[from].at(self.at[to])+1e-9*dot(e,e);
        if self.even {planes.max((self.miss(from,to)+self.lost[from]).powi(2))} else {planes}
    }
    /// How far the point `from` lies from what stands there when it has moved onto `to`: the tip of a thin leaf slides along two rims that are
    /// nearly one line, which costs nothing by the planes and takes the leaf away. The same for a corner that loses its last triangle.
    fn miss(&self,from:usize,to:usize)->f64 {
        let e=sub(self.at[to],self.at[from]);
        let (mut best,mut bare)=(dot(e,e),0f64);
        let wide=best.sqrt();
        let mut lies:Option<(usize,D)>=None;
        for &t in &self.round[from] {
            if self.gone[t] {continue;}
            let p=self.places(t);
            if p.contains(&to) {
                let Some(o)=p.into_iter().find(|&i|i!=from && i!=to) else{continue};
                if self.round[o].iter().all(|&u|self.gone[u] || {let q=self.places(u);q.contains(&from) && q.contains(&to)}) {
                    let w=sub(self.at[to],self.at[o]);
                    bare=bare.max(dot(w,w));
                }
                continue;
            }
            let (d,w)=near(self.at[from],p.map(|i|self.at[if i==from {to} else {i}]));
            if d<best || lies.is_none() {
                best=best.min(d);
                lies=Some((t,w));
            }
        }
        // What the corner that moves takes on: the vertex that goes on for it is found by the triangle they share.
        let worn=lies.map_or(0.,|(t,w)|{
            let Some(k)=(0..3).find(|&k|self.place[self.tris[t][k] as usize]==from) else{return 0.};
            let i=self.tris[t][k];
            let next=self.round[from].iter().filter(|&&u|!self.gone[u]).flat_map(|&u|self.tris[u])
                .find(|&j|self.place[j as usize]==to && self.page(j)==self.page(i));
            let Some(next)=next else{return 0.};
            let mut tri=self.tris[t];
            tri[k]=next;
            self.worn(i as usize,tri,w,wide)
        });
        best.max(bare).sqrt().max(worn)
    }
    /// By how many metres the picture has slid at vertex `i` where the triangle `t` stands for it now; a change of colour or shading counts as
    /// a part of `wide`, the size of what was given up.
    fn worn(&self,i:usize,t:[u32;3],w:D,wide:f64)->f64 {
        let own=self.v[i];
        let mix=|f:&dyn Fn(&[f32;8])->f64|(0..3).map(|k|w[k]*f(&self.v[t[k] as usize])).sum::<f64>();
        let g=self.grain[i];
        let slid=((mix(&|v|f64::from(v[4]))-f64::from(own[4]))*g[0]).hypot((mix(&|v|f64::from(v[5]))-f64::from(own[5]))*g[1])*SLIDE;
        let (mine,s)=(skin(&own),t.map(|k|skin(&self.v[k as usize])));
        let diff=|k:usize|(0..3).map(|j|w[j]*s[j][k]).sum::<f64>()-mine[k];
        let colour=(0..3).map(|k|diff(k).abs()).fold(0.,f64::max);
        let turn=(3..6).map(|k|diff(k).powi(2)).sum::<f64>().sqrt()*0.5;
        slid.max(wide*((colour.max(turn)-SHADE.0)/SHADE.1).clamp(0.,1.))
    }
    /// The same for all that was given up so far: metres that 98 of 100 vertices stay under.
    fn wear(&self)->f32 {
        let mut list:Vec<f64>=Vec::new();
        for i in 0..self.v.len() {
            let from=self.place[i];
            let mut to=from;
            while self.heir[to]!=to {to=self.heir[to];}
            if to==from {continue;}
            let page=self.page(i as u32);
            let mut best:Option<(f64,usize,D)>=None;
            let mut look=|t:usize|{
                if self.gone[t] || self.page(self.tris[t][0])!=page {return;}
                let (d,w)=near(self.at[from],self.places(t).map(|p|self.at[p]));
                if best.is_none_or(|b|d<b.0) {best=Some((d,t,w));}
            };
            for &t in &self.round[to] {
                if self.gone[t] {continue;}
                look(t);
                for p in self.places(t) {if p!=to {self.round[p].iter().for_each(|&t|look(t));}}
            }
            let e=sub(self.at[to],self.at[from]);
            let wide=dot(e,e).sqrt();
            list.push(best.map_or(wide,|(_,t,w)|self.worn(i,self.tris[t],w,wide)));
        }
        list.sort_unstable_by(f64::total_cmp);
        list.get((list.len()*98/100).min(list.len().saturating_sub(1))).map_or(0.,|&v|v as f32)
    }
    fn page(&self,i:u32)->u32 {self.v[i as usize][3].to_bits()}
    /// Moves everything at `from` onto `to`, unless that folds a triangle over, opens an outline or leaves a material without a vertex there.
    fn collapse(&mut self,from:usize,to:usize)->bool {
        let around:Vec<usize>=self.round[from].iter().copied().filter(|&t|!self.gone[t]).collect();
        let shared:Vec<usize>=around.iter().copied().filter(|&t|self.places(t).contains(&to)).collect();
        if shared.is_empty() || (self.open[from] && (!self.open[to] || shared.len()!=1)) {return false;}
        // Which vertex at `to` goes on for each vertex at `from`.
        let mut next:Vec<(u32,u32)>=Vec::new();
        for &t in &shared {
            let ends=|p:usize|self.tris[t].into_iter().find(|i|self.place[*i as usize]==p);
            if let (Some(a),Some(b))=(ends(from),ends(to)) {if !next.iter().any(|n|n.0==a) {next.push((a,b));}}
        }
        for &t in &around {
            if shared.contains(&t) {continue;}
            let p=self.places(t);
            let moved=p.map(|i|if i==from {to} else {i});
            if moved[0]==moved[1] || moved[1]==moved[2] || moved[0]==moved[2] {return false;}
            let (old,new)=(self.normal(p),self.normal(moved));
            if dot(old,new)<=0.25*(dot(old,old)*dot(new,new)).sqrt() {return false;}
            for i in self.tris[t] {
                if self.place[i as usize]!=from || next.iter().any(|n|n.0==i) {continue;}
                // A second vertex on the same point (a hard edge or a cut in the picture): only the same cut may go on.
                let (me,page)=(self.v[i as usize],self.page(i));
                let Some(&(_,b))=next.iter().find(|(a,b)|self.page(*a)==page && self.page(*b)==page
                    && (4..6).all(|k|(self.v[*a as usize][k]-me[k]).abs()<1e-4)) else{return false};
                next.push((i,b));
            }
        }
        if self.even {self.lost[to]=self.lost[to].max(self.miss(from,to)+self.lost[from]);}
        self.heir[from]=to;
        for &t in &shared {self.gone[t]=true;}
        self.left-=shared.len();
        for &t in &around {
            if self.gone[t] {continue;}
            for k in 0..3 {if let Some(&(_,b))=next.iter().find(|n|n.0==self.tris[t][k]) {self.tris[t][k]=b;}}
            if !self.round[to].contains(&t) {self.round[to].push(t);}
        }
        self.round[from].clear();
        let c=self.cost[from];
        self.cost[to].join(&c);
        self.stamp[from]+=1;
        self.stamp[to]+=1;
        true
    }
    fn reduce(&mut self,goal:usize) {
        let key=|c:f64|c.to_bits(); // never negative, so the bits sort like the numbers
        let mut pairs:Vec<(usize,usize)>=(0..self.tris.len()).filter(|&t|!self.gone[t]).flat_map(|t|{
            let p=self.places(t);
            [(0,1),(1,2),(2,0),(1,0),(2,1),(0,2)].map(|(a,b)|(p[a],p[b]))
        }).collect();
        pairs.sort_unstable();
        pairs.dedup();
        let mut heap:BinaryHeap<_>=pairs.into_iter().map(|(a,b)|Reverse((key(self.price(a,b)),a,b,self.stamp[a],self.stamp[b]))).collect();
        while self.left>goal {
            let Some(Reverse((_,a,b,x,y)))=heap.pop() else{break};
            if a==b || self.stamp[a]!=x || self.stamp[b]!=y || self.round[a].is_empty() || !self.collapse(a,b) {continue;}
            let mut next:Vec<usize>=Vec::new();
            self.round[b].retain(|&t|!self.gone[t]);
            for &t in &self.round[b] {next.extend(self.places(t));}
            next.sort_unstable();
            next.dedup();
            next.retain(|&o|o!=b);
            for o in next {
                for (f,t) in [(b,o),(o,b)] {heap.push(Reverse((key(self.price(f,t)),f,t,self.stamp[f],self.stamp[t])));}
            }
        }
    }
}

type Form=[Vec<u32>;2];
/// The new forms of one group, the finer first, each with its error (error.rs). `lacks`: triangles and error of the packet's own coarser ones.
fn made(v:&[[f32;8]],ix:&[u32],full:[u32;4],lacks:[(usize,f32);2],rule:super::error::Rule)->Vec<(Form,f32)> {
    let [start,solid,leaves,_]=full;
    let Some(all)=ix.get(start as usize..(start+solid+leaves) as usize) else{return Vec::new()};
    let more=many();
    let Some(mut n)=Net::new(v,all,more) else{return Vec::new()};
    let first=solid as usize/3;
    let total=n.tris.len();
    let mut last=total;
    let mut out:Vec<(Form,f32)>=Vec::new();
    for &part in if more {&PARTS[..]} else {&PARTS_OLD[..]} {
        let goal=(total as f32*part) as usize;
        if if more {goal<LEAST} else {goal*2<lacks[0].0*3} {break;}
        n.reduce(goal);
        let mut form=[Vec::new(),Vec::new()];
        for (t,tri) in n.tris.iter().enumerate() {
            if !n.gone[t] {form[usize::from(t>=first)].extend(tri.map(|i|n.own[i as usize]));}
        }
        // The renderer sorts the two kinds: neither may vanish, and little gain is no gain.
        if (solid==0)!=form[0].is_empty() || (leaves==0)!=form[1].is_empty() || n.left*10>last*7 {continue;}
        let flat=form.concat();
        let mut off=super::error::between(v,all,&flat,rule).unwrap_or(f32::MAX);
        if more {off=off.max(n.wear());}
        if more {
            // From here on every coarser one is worse still.
            if !(off<1e8) {break;}
            // A form of the packet with fewer triangles that is no further off: this one would never be the better choice.
            if lacks.iter().any(|&(n,e)|n>0 && n<=flat.len()/3 && e*UNSEEN<=off) {break;}
            // As good with fewer triangles: the finer one is not needed.
            if out.last().is_some_and(|l|off<=l.1*1.05) {out.pop();}
        }
        last=n.left;
        out.push((form,off));
    }
    out
}

/// The groups that got new forms: the old first batch, then the new first batch and how many forms there are now.
pub(super) type Moved=HashMap<usize,(usize,usize)>;

/// Gives every heavy group for which `fit` holds up to two more forms. The group moves to the end of the batch table: its forms from the
/// finest to the coarsest, then for each new form a line without triangles whose first word is the depth from which it may be
/// drawn at a scale of 1 (visibility.wgsl `cull`). The last line of the table is the factor of the whole picture (`Packet::pace`).
/// `plant`: the groups that `loosen` holds for. `errors`: what the packet's middle and far form lack, per group.
pub(super) fn insert(data:&mut scene_winner::Data,px:f32,fit:&dyn Fn(usize,usize)->bool,rule:&(dyn Fn(usize)->super::error::Rule+Sync),plant:&dyn Fn(usize)->bool,errors:&HashMap<usize,[f32;2]>)->Option<Moved> {
    let began=std::time::Instant::now();
    let v:&[[f32;8]]=bytemuck::try_cast_slice(data.get("vertices")?).ok()?;
    let ix:&[u32]=bytemuck::try_cast_slice(data.get("indices")?).ok()?;
    let mut batches:Vec<[u32;4]>=data.get("batches")?.chunks_exact(16).map(bytemuck::pod_read_unaligned).collect();
    let mut groups:HashMap<usize,usize>=HashMap::new();
    for row in data.get("instances")?.chunks_exact(96) {
        let row:[f32;24]=bytemuck::pod_read_unaligned(row);
        let n=groups.entry(row[15] as usize).or_default();
        *n=(*n).max(row[22] as usize);
    }
    let size=|k:usize|batches.get(k).map_or(0,|b|(b[1]+b[2]) as usize/3);
    let mut list:Vec<usize>=groups.iter().filter(|&(&first,&n)|n==3 && if many() {size(first)>HEAVY} else {size(first)>HEAVY_OLD && size(first+1)*3<size(first)} && fit(first,n)).map(|g|*g.0).collect();
    list.sort_unstable();
    let next=AtomicUsize::new(0);
    let threads=std::thread::available_parallelism().map_or(4,|n|n.get()/2).clamp(1,12);
    let mut done:Vec<(usize,Vec<(Form,f32)>)>=std::thread::scope(|s|{
        let jobs:Vec<_>=(0..threads).map(|_|s.spawn(||{
            let mut mine=Vec::new();
            while let Some(&first)=list.get(next.fetch_add(1,Relaxed)) {
                let e=errors.get(&first).copied().unwrap_or([f32::INFINITY;2]);
                let forms=made(v,ix,batches[first],[(size(first+1),e[0]),(size(first+2),e[1])],rule(first));
                if !forms.is_empty() {mine.push((first,forms));}
            }
            mine
        })).collect();
        jobs.into_iter().flat_map(|j|j.join().unwrap_or_default()).collect()
    });
    done.sort_unstable_by_key(|d|d.0);
    let mut moved=Moved::new();
    let mut count=(0,[0usize;PARTS.len()]);
    // Groups whose middle, or middle and far form is never better than one of ours.
    let mut never:HashMap<usize,usize>=HashMap::new();
    let ix=data.get_mut("indices")?;
    for (first,forms) in &done {
        count.0+=(batches[*first][1]+batches[*first][2]) as usize/3;
        if many() {
            let e=errors.get(first).copied().unwrap_or([f32::INFINITY;2]);
            let beaten=|k:usize|{
                let n=batches[first+k][1]+batches[first+k][2];
                forms.iter().any(|([a,b],off)|(a.len()+b.len()) as u32<=n && *off<=e[k-1]*UNSEEN)
            };
            if beaten(1) {never.insert(batches.len(),if beaten(2) {2} else {1});}
        }
        moved.insert(*first,(batches.len(),forms.len()+3));
        batches.push(batches[*first]);
        for (i,([solid,leaves],_)) in forms.iter().enumerate() {
            batches.push([(ix.len()/4) as u32,solid.len() as u32,leaves.len() as u32,0]);
            ix.extend_from_slice(bytemuck::cast_slice(solid));
            ix.extend_from_slice(bytemuck::cast_slice(leaves));
            count.1[i]+=(solid.len()+leaves.len())/3;
        }
        batches.extend([batches[first+1],batches[first+2]]);
        let leafy=plant(*first);
        batches.extend(forms.iter().map(|f|{
            let d=(f.1*super::error::FOCAL/px).min(1e9);
            [(if leafy {loosen(d)} else {d}).to_bits(),0,0,0]
        }));
    }
    batches.push([1f32.to_bits(),u32::from(crate::devtune::f32("form_turn",1.)<0.5),0,0]);
    let mut uses=vec![0u32;batches.len()];
    for row in data.get_mut("instances")?.chunks_exact_mut(96) {
        let row:&mut [f32;24]=bytemuck::try_from_bytes_mut(row).ok()?;
        if let Some(&(to,n))=moved.get(&(row[15] as usize)) {
            if row[22]==3. {
                row[15]=to as f32;row[22]=n as f32;
                if let Some(&k)=never.get(&to) {
                    if k==2 {row[21]=f32::MAX;}
                    row[20]=row[21];
                }
            }
        }
        for u in &mut uses[row[15] as usize..][..row[22] as usize] {*u+=1;}
    }
    let mut at=0;
    for (b,n) in batches.iter_mut().zip(uses) {b[3]=at;at+=n;}
    let counts=data.get_mut("counts")?;
    counts[4..8].copy_from_slice(&(batches.len() as u32).to_le_bytes());
    counts[8..12].copy_from_slice(&at.to_le_bytes());
    *data.get_mut("batches")?=batches.iter().flatten().flat_map(|x|x.to_le_bytes()).collect();
    eprintln!("winner: forms in between for {} of {} heavy meshes in {:.2} s: {:?} triangles from {}; the packet's middle form not used for {}, its far one for {}",done.len(),list.len(),
        began.elapsed().as_secs_f32(),count.1,count.0,never.len(),never.values().filter(|k|**k==2).count());
    Some(moved)
}
