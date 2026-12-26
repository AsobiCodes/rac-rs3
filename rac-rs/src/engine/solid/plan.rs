//! Which parts of the new scenery stand in the way of the player, and which of them may be walls (`super`).
//!
//! The game's floors are cut into columns of 10 cm. A place on a floor is free for the player's middle when nothing between ankle and
//! head is nearer than his radius. Places that are free by the game's own collision but not with the new bodies are "taken". They become
//! walls unless that would shut a way, a pocket with something in it, or a whole ledge: there the bodies are opened as wide as he needs.
use super::grid::{Columns,H,Mix,Tiles,cell,columns_in,key,sorted,tile};
use super::{Face,Soup,V3};
use std::sync::atomic::{AtomicU8,Ordering::Relaxed};

/// Between these heights over his feet a body is in his way: low steps and what hangs over his head are not.
pub const ANKLE:f32=0.45;
pub const HEAD:f32=1.5;
/// The radius the game itself uses for him, and the one the ways are planned with.
pub const RADIUS:f32=0.45;
pub const WIDE:f32=0.52;
/// How deep a body has to stand in his room somewhere, metres.
pub const DEEP:f32=0.2;
/// Floors nearer to each other than this are one, and he walks from one to the other.
const STEP:f32=0.45;
/// A corner cut off by the bodies of at most this many places (3 square metres), with nothing in it, is filled.
const POCKET:usize=300;
/// Floor with nothing but the bodies all round it is the inside of one: at most this many places.
const INNER:usize=20000;

/// A filled column.
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct Post {pub lo:f32,pub hi:f32,pub body:u32,
    /// The part of it that was opened.
    pub hole:[f32;2]}
impl Post {
    pub fn new(lo:f32,hi:f32,body:u32)->Self {Self{lo,hi,body,hole:[f32::MAX;2]}}
    /// Whether some of it stands between two heights.
    pub fn stands(&self,a:f32,b:f32)->bool {
        // Below the hole and above it, as far as something is left there.
        let (under,over)=(self.hi.min(self.hole[0]),self.lo.max(self.hole[1]));
        self.lo<b && under>a && under>=self.lo || over<b && self.hi>a && over<=self.hi
    }
    fn open(&mut self,a:f32,b:f32) {
        self.hole=if self.hole[0]==f32::MAX {[a,b]} else {[self.hole[0].min(a),self.hole[1].max(b)]};
    }
}
/// One entry for a column and body where its triangles touch each other.
pub fn joined(raw:&mut Vec<([i32;2],Post)>) {
    sorted(raw,|a,b|(key(&a.0),a.1.body).cmp(&(key(&b.0),b.1.body)).then(a.1.lo.total_cmp(&b.1.lo)));
    touching(raw);
}
/// The same for a list on its way, on the thread that has it.
pub fn join_here(raw:&mut Vec<([i32;2],Post)>) {
    raw.sort_unstable_by(|a,b|(key(&a.0),a.1.body).cmp(&(key(&b.0),b.1.body)).then(a.1.lo.total_cmp(&b.1.lo)));
    touching(raw);
}
fn touching(raw:&mut Vec<([i32;2],Post)>) {
    raw.dedup_by(|b,a|{let same=a.0==b.0 && a.1.body==b.1.body && b.1.lo<=a.1.hi+0.1;if same {a.1.hi=a.1.hi.max(b.1.hi);}same});
}
/// Where to go from a taken place.
#[derive(Clone,Copy,Debug,PartialEq)]
pub struct Exit {pub z:f32,pub hi:f32,pub to:[i16;2],pub body:u32}

#[derive(Default)]
pub struct Plan {pub posts:Columns<Post>,pub exits:Columns<Exit>,pub report:Report}
/// One place where a body stands in his room.
#[derive(Clone,Debug,Default)]
pub struct Place {pub at:V3,pub bodies:Vec<(u32,u32)>,pub area:f32,pub depth:f32,pub made:&'static str,
    /// For the notes: its floor.
    pub floor:Vec<V3>}
#[derive(Default)]
pub struct Report {pub places:Vec<Place>,pub opened:Vec<(V3,&'static str,Vec<u32>)>,pub floors:usize,pub posts:usize,
    /// For pictures: every floor place with 0 free, 1 taken, 2 filled pocket, 3 opened, 4 the game's own wall, 5 too shallow.
    pub map:Vec<(V3,u8)>}

const NONE:u32=u32::MAX;
struct Floors {c:Columns<f32>}
impl Floors {
    /// The floor of a column nearest to a height.
    fn near(&self,x:i32,y:i32,z:f32,tol:f32)->Option<u32> {
        self.pick(self.c.range(x,y),z,tol)
    }
    fn pick(&self,r:std::ops::Range<usize>,z:f32,tol:f32)->Option<u32> {
        let mut best=None;let mut d=tol;
        for i in r {let e=(self.c.all[i]-z).abs();if e<=d {d=e;best=Some(i as u32);}}
        best
    }
    fn around(&self,i:u32,mut f:impl FnMut(u32,bool)) {
        let ([x,y],z)=(self.c.at[i as usize],self.c.all[i as usize]);
        let mut l=self.c.look();
        for (dx,dy) in [(1,0),(-1,0),(0,1),(0,-1),(1,1),(1,-1),(-1,1),(-1,-1)] {
            if let Some(n)=self.pick(l.range(x+dx,y+dy),z,STEP) {f(n,dx!=0 && dy!=0);}
        }
    }
}
/// Of a triangle, square metres.
pub fn area(t:&[V3;3])->f32 {
    let (a,b):(V3,V3)=(std::array::from_fn(|j|t[1][j]-t[0][j]),std::array::from_fn(|j|t[2][j]-t[0][j]));
    0.5*(a[1]*b[2]-a[2]*b[1]).hypot(a[2]*b[0]-a[0]*b[2]).hypot(a[0]*b[1]-a[1]*b[0])
}
fn normal(t:&[V3;3])->V3 {
    let (a,b):(V3,V3)=(std::array::from_fn(|j|t[1][j]-t[0][j]),std::array::from_fn(|j|t[2][j]-t[0][j]));
    let n=[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]];
    let l=(n[0]*n[0]+n[1]*n[1]+n[2]*n[2]).sqrt().max(1e-12);
    n.map(|v|v/l)
}
fn span(t:&[V3;3],ax:usize)->(f32,f32) {let v=t.map(|p|p[ax]);(v[0].min(v[1]).min(v[2]),v[0].max(v[1]).max(v[2]))}

/// Kinds of ground nobody walks on: water, lava, deadly mud.
fn deadly(kind:u8)->bool {matches!(kind&0x1f,0|1|11)}
const COARSE:f32=2.;
/// Heights of the walkable floors by squares of 2 m.
pub struct Ways(Tiles<Vec<[f32;2]>>);
impl Ways {
    pub fn new<'a>(coll:impl Iterator<Item=&'a Face>)->Self {
        let mut m:Tiles<Vec<[f32;2]>>=Tiles::default();
        for (t,k) in coll {
            if normal(t)[2]<0.6 || deadly(*k) {continue;}
            let g=|v:f32|(v/COARSE).floor() as i32;
            let (x,y,z)=(span(t,0),span(t,1),span(t,2));
            for i in g(x.0-0.6)..=g(x.1+0.6) {for j in g(y.0-0.6)..=g(y.1+0.6) {
                let v=m.entry((i,j)).or_default();
                if let Some(o)=v.iter_mut().find(|o|z.0<=o[1]+0.3 && z.1>=o[0]-0.3) {o[0]=o[0].min(z.0);o[1]=o[1].max(z.1);} else {v.push([z.0,z.1]);}
            }}
        }
        Self(m)
    }
    /// Whether a box reaches between ankle and head over some floor.
    pub fn meets(&self,b:&[V3;2])->bool {
        let g=|v:f32|(v/COARSE).floor() as i32;
        (g(b[0][0])..=g(b[1][0])).any(|i|(g(b[0][1])..=g(b[1][1])).any(|j|self.0.get(&(i,j)).is_some_and(|v|v.iter().any(|f|b[1][2]>f[0]+ANKLE && b[0][2]<f[1]+HEAD))))
    }
    /// Only what can stand between ankle and head over some floor, and is no floor or ceiling itself.
    pub fn matters(&self,t:&[V3;3])->bool {
        let g=|v:f32|(v/COARSE).floor() as i32;
        let (x,y,z)=(span(t,0),span(t,1),span(t,2));
        (g(x.0)..=g(x.1)).any(|i|(g(y.0)..=g(y.1)).any(|j|self.0.get(&(i,j)).is_some_and(|v|v.iter().any(|f|z.1>f[0]+ANKLE && z.0<f[1]+HEAD))))
            && normal(t)[2].abs()<=0.92
    }
}
/// Offsets of the columns whose nearest edge is within `r` of the middle of a column.
fn disc(r:f32)->Vec<[i32;2]> {
    let n=(r/H).ceil() as i32+1;
    let e=|d:i32|((d.abs() as f32-0.5)*H).max(0.);
    let mut v:Vec<[i32;2]>=(-n..=n).flat_map(|x|(-n..=n).map(move |y|[x,y])).filter(|p|e(p[0]).hypot(e(p[1]))<r).collect();
    v.sort_by_key(|p|p[0]*p[0]+p[1]*p[1]);
    v
}
/// The game's collision in strips two tiles wide along x: the columns of a whole map at once took gigabytes.
struct Strips<'a> {coll:&'a [Face],want:&'a Tiles<()>,first:i32,of:Vec<Vec<u32>>}
impl<'a> Strips<'a> {
    const W:i32=2*super::grid::T;
    fn new(coll:&'a [Face],want:&'a Tiles<()>)->Self {
        let g=|v:f32|cell(v).div_euclid(super::grid::T);
        let first=want.keys().map(|k|k.0).min().unwrap_or(0).div_euclid(2);
        let last=want.keys().map(|k|k.0).max().unwrap_or(-1).div_euclid(2);
        let mut of=vec![Vec::new();(last-first+1).max(0) as usize];
        for (i,(t,k)) in coll.iter().enumerate() {
            let up=normal(t)[2];
            if !(up>=0.6 && !deadly(*k)) && up.abs()>=0.92 {continue;}
            // Large faces mostly lie where no body is: tile by tile first.
            let (x,y)=(span(t,0),span(t,1));
            for s in g(x.0).div_euclid(2).max(first)..=g(x.1).div_euclid(2).min(last) {
                if (2*s..2*s+2).any(|i|i>=g(x.0) && i<=g(x.1) && (g(y.0)..=g(y.1)).any(|j|want.contains_key(&(i,j)))) {of[(s-first) as usize].push(i as u32);}
            }
        }
        Self{coll,want,first,of}
    }
    /// Its floors with their height in the middle of a column, or its other faces with the lowest and highest point there.
    fn cut(&self,k:usize,floors:bool,mut put:impl FnMut([i32;2],[f32;2])) {
        let from=(self.first+k as i32)*Self::W;
        for &i in &self.of[k] {
            let (t,kind)=&self.coll[i as usize];
            let n=normal(t);
            if (n[2]>=0.6 && !deadly(*kind))!=floors {continue;}
            let d=n[0]*t[0][0]+n[1]*t[0][1]+n[2]*t[0][2];
            let mut last=((i32::MIN,0),false);
            columns_in(t,[from,from+Self::W-1],|x,y,lo,hi|{
                let at=tile(x,y).0;
                if at!=last.0 {last=(at,self.want.contains_key(&at));}
                if !last.1 {return;}
                put([x,y],if floors {[((d-n[0]*(x as f32+0.5)*H-n[1]*(y as f32+0.5)*H)/n[2]).clamp(lo,hi);2]}else{[lo,hi]});
            });
        }
    }
    /// Strip after strip on several threads, the results in order.
    fn each<R:Send>(&self,job:impl Fn(usize)->R+Sync)->Vec<R> {
        let next=std::sync::atomic::AtomicUsize::new(0);
        let mut all:Vec<(usize,R)>=std::thread::scope(|s|{
            let jobs:Vec<_>=(0..super::hands()).map(|_|s.spawn(||{
                let mut mine=Vec::new();
                loop {
                    let k=next.fetch_add(1,Relaxed);
                    if k>=self.of.len() {return mine;}
                    mine.push((k,job(k)));
                }
            })).collect();
            jobs.into_iter().flat_map(|j|j.join().unwrap_or_default()).collect()
        });
        all.sort_by_key(|p|p.0);
        all.into_iter().map(|p|p.1).collect()
    }
}
/// The free floor places round one post become `what`.
#[allow(clippy::too_many_arguments)]
fn stamp(f:&Floors,l:&mut super::grid::Look<'_,f32>,post:&Post,at:[i32;2],d:&[[i32;2]],band:[f32;2],all:&[AtomicU8],what:u8) {
    for o in d {
        for i in l.range(at[0]+o[0],at[1]+o[1]) {
            let z=f.c.all[i];
            if post.stands(z+band[0],z+band[1]) && all[i].load(Relaxed)==FREE {all[i].store(what,Relaxed);}
        }
    }
}
/// Every free floor place whose middle has one of the posts within the disc becomes `what`.
fn mark(f:&Floors,p:&[Post],places:&[[i32;2]],d:&[[i32;2]],band:[f32;2],state:&mut [u8],what:u8) {
    let all:Vec<AtomicU8>=state.iter().map(|&s|AtomicU8::new(s)).collect();
    // Column by column within the disc: neighbours lie in one tile.
    let mut d=d.to_vec();d.sort();
    let step=p.len().div_ceil(super::hands()).max(1);
    std::thread::scope(|s|for from in (0..p.len()).step_by(step) {
        let (all,d)=(&all,&d);
        s.spawn(move||{
            let mut l=f.c.look();
            for k in from..(from+step).min(p.len()) {
                stamp(f,&mut l,&p[k],places[k],d,band,all,what);
            }
        });
    });
    for (s,a) in state.iter_mut().zip(all) {*s=a.into_inner();}
}
/// Connected parts of the places that `keep` lets through.
fn parts(f:&Floors,keep:impl Fn(usize)->bool)->(Vec<u32>,Vec<u32>) {
    let mut of=vec![NONE;f.c.all.len()];
    let (mut size,mut todo)=(Vec::new(),Vec::new());
    for s in 0..of.len() {
        if of[s]!=NONE || !keep(s) {continue;}
        let k=size.len() as u32;
        size.push(0);of[s]=k;todo.push(s as u32);
        while let Some(i)=todo.pop() {
            size[k as usize]+=1;
            f.around(i,|n,_|if of[n as usize]==NONE && keep(n as usize) {of[n as usize]=k;todo.push(n);});
        }
    }
    (of,size)
}

const FREE:u8=0;const TAKEN:u8=1;const FILLED:u8=2;const OPEN:u8=3;const WALL:u8=4;const THIN:u8=5;
struct Work<'a> {f:Floors,new:Columns<Post>,fresh:Vec<bool>,state:Vec<u8>,wide:Vec<[i32;2]>,broad:f32,deep:f32,soup:&'a Soup,report:Report}
impl Work<'_> {
    fn at(&self,i:usize)->V3 {let [x,y]=self.f.c.at[i];[(x as f32+0.5)*H,(y as f32+0.5)*H,self.f.c.all[i]]}
    /// Which places the posts that count take.
    fn take(&mut self) {
        for s in &mut self.state {if *s!=WALL {*s=FREE;}}
        mark(&self.f,&self.new.all,&self.new.at,&self.wide,[ANKLE,HEAD],&mut self.state,TAKEN);
    }
    /// The places round the posts that were opened, looked at anew.
    fn again(&mut self) {
        let mut near=vec![false;self.state.len()];
        let mut l=self.f.c.look();
        for (k,_) in self.fresh.iter().enumerate().filter(|k|*k.1) {
            let at=self.new.at[k];
            for o in &self.wide {near[l.range(at[0]+o[0],at[1]+o[1])].fill(true);}
        }
        self.fresh.fill(false);
        for i in 0..near.len() {
            if !near[i] || self.state[i]==WALL {continue;}
            let mut hit=false;
            self.near(i,self.broad,|_|hit=true);
            self.state[i]=if hit {TAKEN}else{FREE};
        }
    }
    /// The bodies whose posts are within `r` of a place, in his height; `f` is called with the post's number.
    fn near(&self,i:usize,r:f32,mut f:impl FnMut(usize)) {
        let ([x,y],z)=(self.f.c.at[i],self.f.c.all[i]);
        let own;
        let d=if r==self.broad {&self.wide} else {own=disc(r);&own};
        let mut l=self.new.look();
        for o in d {for k in l.range(x+o[0],y+o[1]) {
            let p=self.new.all[k];
            if p.stands(z+ANKLE,z+HEAD) {f(k);}
        }}
    }
    /// How far each taken place is from the next free one, in metres, and that free one.
    fn depth(&self)->(Vec<f32>,Vec<u32>) {
        let n=self.state.len();
        let (mut d,mut from)=(vec![f32::MAX;n],vec![NONE;n]);
        let mut ring:Vec<Vec<u32>>=vec![Vec::new();64];
        let mut head:Vec<u32>=Vec::new();
        for i in 0..n {
            if self.state[i]!=TAKEN {continue;}
            self.f.around(i as u32,|k,_|if self.state[k as usize]==FREE && from[k as usize]==NONE {d[k as usize]=0.;from[k as usize]=k;head.push(k);});
        }
        head.sort_unstable();
        // Steps of 5 and 7 twentieths of a column's diagonal: a small bucket queue.
        ring[0]=head;
        let (mut now,mut empty)=(0usize,0);
        let mut cost=vec![u32::MAX;n];
        for &i in &ring[0] {cost[i as usize]=0;}
        while empty<64 {
            let list=std::mem::take(&mut ring[now%64]);
            if list.is_empty() {empty+=1;now+=1;continue;}
            empty=0;
            for i in list {
                if cost[i as usize]!=now as u32 {continue;}
                let src=from[i as usize];
                self.f.around(i,|k,slant|{
                    let k=k as usize;let c=now as u32+if slant {7}else{5};
                    if self.state[k]==TAKEN && c<cost[k] {cost[k]=c;from[k]=src;ring[c as usize%64].push(k as u32);}
                });
            }
            now+=1;
        }
        for i in 0..n {if self.state[i]==TAKEN && cost[i]!=u32::MAX {
            let (a,b)=(self.f.c.at[i],self.f.c.at[from[i] as usize]);
            d[i]=((a[0]-b[0]) as f32).hypot((a[1]-b[1]) as f32)*H;
        }}
        (d,from)
    }
    /// Takes the bodies away around a way through taken places.
    fn open(&mut self,way:&[u32],why:&'static str) {
        let mut ids=Vec::new();
        for &i in way {
            let mut list=Vec::new();
            self.near(i as usize,self.broad+0.12,|k|list.push(k));
            self.state[i as usize]=FREE;
            let z=self.f.c.all[i as usize];
            for k in list {self.new.all[k].open(z+ANKLE-0.02,z+HEAD+0.3);self.fresh[k]=true;let b=self.new.all[k].body;if !ids.contains(&b) {ids.push(b);}}
        }
        if ids.is_empty() {return;}
        let mid=self.at(way[way.len()/2] as usize);
        self.report.opened.push((mid,why,ids));
    }
    /// The way through the fewest taken places from one part of the free floor to any other place that `goal` accepts.
    fn way(&self,start:&[u32],own:&[u32],goal:impl Fn(usize)->bool)->Option<Vec<u32>> {
        // Per place looked at: where from, how many taken ones on the way, done.
        let mut seen:std::collections::HashMap<u32,(u32,u32,bool),std::hash::BuildHasherDefault<Mix>>=start.iter().map(|&s|(s,(s,0,false))).collect();
        let mut q:std::collections::VecDeque<u32>=start.iter().copied().collect();
        while let Some(i)=q.pop_front() {
            let Some(e)=seen.get_mut(&i) else{continue};
            if std::mem::replace(&mut e.2,true) {continue;}
            let now=e.1;
            if goal(i as usize) {
                let (mut p,mut out)=(i,Vec::new());
                while seen[&p].0!=p {if self.state[p as usize]!=FREE {out.push(p);}p=seen[&p].0;}
                return Some(out);
            }
            let c=own[i as usize];
            self.f.around(i,|n,_|{
                let k=n as usize;
                let step=u32::from(self.state[k]!=FREE);
                if own[k]!=c {return;}
                let e=seen.entry(n).or_insert((NONE,u32::MAX,false));
                if !e.2 && now+step<e.1 {*e=(i,now+step,false);if step==0 {q.push_front(n);}else{q.push_back(n);}}
            });
        }
        None
    }
    /// Opens the bodies where they would shut a way. True: something was opened, look again.
    fn ways(&mut self,must:&[u32],whole:&[u32],size:&[u32])->bool {
        let (part,left)=parts(&self.f,|i|self.state[i]==FREE);
        // The largest free part of each connected floor.
        let mut main=vec![NONE;size.len()];
        let mut all:Vec<Vec<u32>>=vec![Vec::new();left.len()];
        for i in 0..part.len() {
            let p=part[i];
            if p==NONE {continue;}
            all[p as usize].push(i as u32);
            let m=&mut main[whole[i] as usize];
            if *m==NONE || left[p as usize]>left[*m as usize] {*m=p;}
        }
        let mut has=vec![false;left.len()];
        for &m in must {if part[m as usize]!=NONE {has[part[m as usize] as usize]=true;}}
        let mut again=false;
        for (p,list) in all.iter().enumerate() {
            let c=whole[list[0] as usize] as usize;
            if main[c]==p as u32 {continue;}
            if !has[p] && (list.len()<=POCKET || list.len()<=INNER && self.inner(list)) {for &i in list {self.state[i as usize]=FILLED;}continue;}
            let m=main[c];
            // The part may have been joined by an opening of this very round: the next round tells.
            if let Some(w)=self.way(list,whole,|i|part[i]==m) {
                if !w.is_empty() {self.open(&w,if has[p] {"something lies behind"}else{"shuts a way"});again=true;}
            }
        }
        // A floor nothing is left of.
        let mut lost:std::collections::BTreeMap<u32,Vec<u32>>=Default::default();
        for i in 0..part.len() {let c=whole[i];if c!=NONE && size[c as usize]>=60 && main[c as usize]==NONE {lost.entry(c).or_default().push(i as u32);}}
        for list in lost.values() {let n=self.report.opened.len();self.open(list,"covers a whole ledge");again|=self.report.opened.len()>n;}
        // Something the player goes to that has no free place near it any more.
        for &m in must {
            if self.state[m as usize]!=TAKEN {continue;}
            let c=whole[m as usize];
            let near=self.near_free(m,&part,if c==NONE {NONE}else{main[c as usize]});
            if near {continue;}
            if let Some(w)=self.way(&[m],whole,|i|part[i]!=NONE && part[i]==main[c as usize]) {
                let mut w=w;if !w.contains(&m) {w.push(m);}
                self.open(&w,"something stands in it");again=true;
            }
        }
        again
    }
    /// All its neighbours are places the bodies take: no wall of the game's and no edge of a floor on the way round.
    fn inner(&self,list:&[u32])->bool {
        let (mut taken,mut other)=(0usize,0usize);
        for &i in list {
            let ([x,y],z)=(self.f.c.at[i as usize],self.f.c.all[i as usize]);
            for (dx,dy) in [(1,0),(-1,0),(0,1),(0,-1)] {
                match self.f.near(x+dx,y+dy,z,STEP).map(|n|self.state[n as usize]) {Some(TAKEN)=>taken+=1,Some(FREE|FILLED)=>{},_=>other+=1}
            }
        }
        other*50<=taken
    }
    fn near_free(&self,m:u32,part:&[u32],main:u32)->bool {
        let ([x,y],z)=(self.f.c.at[m as usize],self.f.c.all[m as usize]);
        disc(0.9).iter().any(|o|self.f.near(x+o[0],y+o[1],z,STEP).is_some_and(|n|part[n as usize]!=NONE && part[n as usize]==main))
    }
}

fn note(what:&str,t:&std::time::Instant) {if super::noting() {eprintln!("solid scan: {what} {:.2} s",t.elapsed().as_secs_f32());}}
pub fn build(coll:&[Face],soup:&Soup,must:&[V3])->Plan {
    let set=crate::devtune::f32;
    let (broad,deep)=(set("solid_wide",WIDE),set("solid_deep",DEEP));
    let clock=std::time::Instant::now();
    // Not a post where the game shows something too: there it lets him walk through on purpose or for want of a wall, as on the console.
    let known=Columns::new(soup.old.clone());
    let step=soup.new.len().div_ceil(super::hands()).max(1);
    let found:Vec<Vec<([i32;2],Post)>>=std::thread::scope(|s|{
        let jobs:Vec<_>=soup.new.chunks(step).map(|c|{let known=&known;s.spawn(move||c.iter().filter(|(at,p)|{
            let mut l=known.look();
            !(-1..=1).any(|x|(-1..=1).any(|y|known.all[l.range(at[0]+x,at[1]+y)].iter().any(|k|k.hi>=p.lo.max(p.hi-1.) && k.lo<=p.hi.min(p.lo+1.))))
        }).copied().collect::<Vec<_>>())}).collect();
        jobs.into_iter().map(|j|j.join().unwrap_or_default()).collect()
    });
    drop(known);
    let mut left=Vec::new();
    left.reserve_exact(found.iter().map(Vec::len).sum());
    for mut v in found {left.append(&mut v);}
    sorted(&mut left,|a,b|key(&a.0).cmp(&key(&b.0)));
    let list=Columns::new(left);
    note("columns",&clock);
    // Floors only near the new bodies.
    let mut want:Tiles<()>=Tiles::default();
    for at in &list.at {let t=tile(at[0],at[1]).0;for i in -2..=2 {for j in -2..=2 {want.insert((t.0+i,t.1+j),());}}}
    note("near",&clock);
    let strips=Strips::new(coll,&want);
    note("strips",&clock);
    // Floors first, each strip thinned out before the next: strip after strip they are in the order of `key`.
    let mut floors=strips.each(|k|{
        let mut raw:Vec<([i32;2],f32)>=Vec::new();
        strips.cut(k,true,|at,v|raw.push((at,v[0])));
        raw.sort_unstable_by(|a,b|key(&a.0).cmp(&key(&b.0)).then(b.1.total_cmp(&a.1)));
        raw.dedup_by(|b,a|a.0==b.0 && a.1-b.1<0.35);
        raw.shrink_to_fit();
        raw
    });
    note("cut",&clock);
    let mut raw=Vec::new();
    raw.reserve_exact(floors.iter().map(Vec::len).sum());
    for v in &mut floors {raw.append(v);*v=Vec::new();}
    let f=Floors{c:Columns::new(raw)};
    let n=f.c.all.len();
    note("sorted",&clock);
    // The game's own bodies are felt from the knee on: he climbs what is lower. Their columns are needed only here, strip by strip.
    let near=disc(RADIUS-0.05);
    let taken:Vec<AtomicU8>=(0..n).map(|_|AtomicU8::new(FREE)).collect();
    strips.each(|k|{
        let mut wall:Vec<([i32;2],Post)>=Vec::new();
        strips.cut(k,false,|at,v|wall.push((at,Post::new(v[0],v[1],0))));
        join_here(&mut wall);
        let mut l=f.c.look();
        for (at,p) in &wall {stamp(&f,&mut l,p,*at,&near,[ANKLE,HEAD-0.2],&taken,WALL);}
    });
    let mut state:Vec<u8>=taken.into_iter().map(AtomicU8::into_inner).collect();
    state.shrink_to_fit();
    note("marked",&clock);
    let (whole,size)=parts(&f,|i|state[i]!=WALL);
    // What lies on a floor or a ramp like a plate is no wall there, however steep the ramp: he stands on that column himself.
    let mut list=list;
    let mut l=f.c.look();
    for (p,at) in list.all.iter_mut().zip(&list.at) {
        let top=l.range(at[0],at[1]).map(|i|f.c.all[i]).filter(|&z|z<p.hi+0.1 && z>p.lo-0.5).fold(f32::MIN,f32::max);
        if p.hi-top<ANKLE-0.05 {p.open(top-0.55,p.hi+1.);}
    }
    let mut w=Work{f,fresh:vec![false;list.all.len()],state,new:list,broad,deep,wide:disc(broad),soup,report:Report{floors:n,..Default::default()}};
    w.report.posts=w.new.all.len();
    let must:Vec<u32>=must.iter().filter_map(|p|{
        let (x,y)=(cell(p[0]),cell(p[1]));
        disc(0.5).iter().find_map(|o|w.f.near(x+o[0],y+o[1],p[2]-0.3,1.2).filter(|&i|w.state[i as usize]!=WALL))
    }).collect();
    note("floors",&clock);
    w.take();
    note("taken",&clock);
    for _ in 0..24 {
        if !w.ways(&must,&whole,&size) {break;}
        // What was filled may be open now.
        for s in &mut w.state {if *s==FILLED {*s=FREE;}}
        w.again();
    }
    note("ways",&clock);
    let p=w.finish();
    note("end",&clock);
    p
}

/// Taken places: their number, the body nearest to it, how high the bodies there reach; and for the notes every place with each of its bodies.
type Owned=(Vec<(u32,u32,f32)>,Vec<[u32;2]>);
impl Work<'_> {
    /// The posts that take a place, and whose place it is.
    fn owners(&self,part:&[u32])->(Vec<bool>,Vec<Owned>) {
        use std::sync::atomic::AtomicBool;
        let notes=super::noting(); // asked once: slow on Windows
        let used:Vec<AtomicBool>=self.new.all.iter().map(|_|AtomicBool::new(false)).collect();
        let step=part.len().div_ceil(super::hands()).max(1);
        let list=std::thread::scope(|s|{
            let jobs:Vec<_>=(0..part.len()).step_by(step).map(|from|{let used=&used;s.spawn(move||{
                let mut out=Owned::default();
                for i in from..(from+step).min(part.len()) {
                    if part[i]==NONE || self.state[i]==THIN {continue;}
                    let mut e=(i as u32,NONE,f32::MIN);let first=out.1.len();
                    self.near(i,self.broad,|k|{
                        let p=&self.new.all[k];
                        if !used[k].load(Relaxed) {used[k].store(true,Relaxed);}
                        if e.1==NONE {e.1=p.body;}
                        e.2=e.2.max(p.hi);
                        if notes && !out.1[first..].contains(&[e.0,p.body]) {out.1.push([e.0,p.body]);}
                    });
                    if e.1!=NONE {out.0.push(e);}
                }
                out
            })}).collect();
            jobs.into_iter().map(|j|j.join().unwrap_or_default()).collect()
        });
        (used.into_iter().map(AtomicBool::into_inner).collect(),list)
    }
    fn finish(mut self)->Plan {
        let filled:Vec<usize>=(0..self.state.len()).filter(|&i|self.state[i]==FILLED).collect();
        for &i in &filled {self.state[i]=TAKEN;}
        let (d,from)=self.depth();
        // Shallow ones are trim: they stay as they are.
        let (part,size)=parts(&self.f,|i|self.state[i]==TAKEN);
        let mut deep=vec![0f32;size.len()];
        for i in 0..part.len() {if part[i]!=NONE && d[i]<1e6 {let e=&mut deep[part[i] as usize];*e=e.max(d[i]);}}
        let mut place=vec![Place::default();size.len()];
        for i in 0..part.len() {
            if part[i]==NONE {continue;}
            let k=part[i] as usize;
            if deep[k]<self.deep {self.state[i]=THIN;continue;}
            if d[i]>=deep[k] && place[k].area==0. {place[k].at=self.at(i);place[k].area=size[k] as f32*H*H;place[k].depth=deep[k];}
        }
        let (use_,near)=self.owners(&part);
        // How high he is in the way of the body: over the inside of a hollow one his own height.
        let mut top:Vec<f32>=self.f.c.all.iter().map(|z|z+HEAD).collect();
        let mut whose=vec![NONE;part.len()];
        for (list,all) in near {
            for (i,body,hi) in list {whose[i as usize]=body;top[i as usize]=hi;}
            for [i,b] in all {let e=&mut place[part[i as usize] as usize].bodies;match e.iter_mut().find(|e|e.0==b) {Some(e)=>e.1+=1,None=>e.push((b,1))}}
        }
        if super::noting() {for i in 0..part.len() {if part[i]!=NONE && place[part[i] as usize].area>0. {let v=self.at(i);place[part[i] as usize].floor.push(v);}}}
        for &i in &filled {if self.state[i]==TAKEN {self.state[i]=FILLED;}}
        self.report.places=place.into_iter().filter(|p|p.area>0.).collect();
        if super::noting() {self.report.map=(0..self.state.len()).map(|i|(self.at(i),self.state[i])).collect();}
        let posts=Columns::new(self.new.all.iter().zip(&self.new.at).zip(&use_).filter(|(_,u)|**u).map(|((p,at),_)|(*at,Post{body:self.soup.bodies[p.body as usize].id,..*p})).collect());
        let goes=|i:&usize|matches!(self.state[*i],TAKEN|FILLED) && from[*i]!=NONE;
        let mut exits=Vec::new();
        exits.reserve_exact((0..self.state.len()).filter(goes).count());
        exits.extend((0..self.state.len()).filter(goes).map(|i|{
            let (a,b)=(self.f.c.at[i],self.f.c.at[from[i] as usize]);
            (a,Exit{z:self.f.c.all[i],hi:top[i],to:[(b[0]-a[0]) as i16,(b[1]-a[1]) as i16],body:self.soup.bodies.get(whose[i] as usize).map_or(NONE,|b|b.id)})
        }));
        Plan{posts,exits:Columns::new(exits),report:self.report}
    }
}
