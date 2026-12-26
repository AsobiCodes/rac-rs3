//! One step of the player against the walls of `plan`: he slides along them, is never lifted, and gets out gently if he stands in one.
use super::V3;
use super::grid::{H,cell};
use super::plan::{ANKLE,HEAD,Plan,RADIUS};

/// The step from one place to the next is looked at in pieces of at most this, so that nobody runs through a thin wall.
const PIECE:f32=0.2;
/// A place whose next free one is farther than this lies in a body. What is nearer is only the width the ways are planned with.
const INSIDE:f32=0.3;
/// A thing has to have a free place this near.
const REACH:f32=0.9;
/// A longer way than this in one field is no step but a jump of the game: a door, a film, a reset.
const JUMP:f32=2.5;

/// The player: how wide he is, and his size against Ratchet's.
#[derive(Clone,Copy,Debug)]
pub struct Who {pub r:f32,pub size:f32}
impl Who {pub fn new(r:f32)->Self {Self{r,size:r/RADIUS}}}

impl Plan {
    /// The deepest of the walls he is in: how far, and the way out of it.
    fn deepest(&self,p:V3,w:Who,away:&dyn Fn(u32)->bool)->Option<(f32,[f32;2])> {
        let mut best:Option<(f32,[f32;2])>=None;
        let (z0,z1)=(p[2]+ANKLE*w.size,p[2]+HEAD*w.size);
        for y in cell(p[1]-w.r)..=cell(p[1]+w.r) {
            for x in cell(p[0]-w.r)..=cell(p[0]+w.r) {
                for q in self.posts.of(x,y) {
                    if !q.stands(z0,z1) || away(q.body) {continue;}
                    let near=|v:f32,c:i32|v-v.clamp(c as f32*H,(c+1) as f32*H);
                    let d=[near(p[0],x),near(p[1],y)];
                    let l=d[0].hypot(d[1]);
                    let into=w.r-l;
                    if into>best.map_or(1e-4,|b|b.0) {best=Some((into,if l>1e-4 {[d[0]/l,d[1]/l]}else{[0.;2]}));}
                }
            }
        }
        best
    }
    /// The way from a taken place to the next free one.
    fn exit(&self,p:V3,away:&dyn Fn(u32)->bool)->Option<[f32;2]> {
        let (x,y)=(cell(p[0]),cell(p[1]));
        let e=self.exits.of(x,y).iter().filter(|e|p[2]>e.z-0.6 && p[2]<(e.hi-ANKLE).min(e.z+2.5) && !away(e.body)).min_by(|a,b|(a.z-p[2]).abs().total_cmp(&(b.z-p[2]).abs()))?;
        let to=[(x+i32::from(e.to[0])) as f32*H+H/2.-p[0],(y+i32::from(e.to[1])) as f32*H+H/2.-p[1]];
        (to[0].hypot(to[1])>0.02).then_some(to)
    }
    /// The bodies round a thing that nobody could get near any more.
    pub fn holds(&self,p:V3)->Vec<u32> {
        let none=|_:u32|false;
        if self.exit(p,&none).is_none_or(|e|e[0].hypot(e[1])<REACH) {return Vec::new();}
        let mut v=Vec::new();
        for y in cell(p[1]-REACH)..=cell(p[1]+REACH) {for x in cell(p[0]-REACH)..=cell(p[0]+REACH) {
            v.extend(self.posts.of(x,y).iter().filter(|q|q.stands(p[2]+ANKLE,p[2]+HEAD)).map(|q|q.body));
            v.extend(self.exits.of(x,y).iter().filter(|e|(e.z-p[2]).abs()<1.).map(|e|e.body));
        }}
        v.sort_unstable();v.dedup();v
    }
    /// Whether he stands in one of the walls and not only against it.
    pub fn within(&self,p:V3,w:Who,away:&dyn Fn(u32)->bool)->bool {
        self.exit(p,away).is_some_and(|e|e[0].hypot(e[1])>INSIDE) || self.deepest(p,Who{r:w.r-0.05,..w},away).is_some()
    }
    fn free(&self,mut p:V3,w:Who,away:&dyn Fn(u32)->bool)->V3 {
        for _ in 0..6 {
            let Some((into,n))=self.deepest(p,w,away) else{break};
            p[0]+=n[0]*(into+5e-4);p[1]+=n[1]*(into+5e-4);
        }
        p
    }
    /// Where he comes to on the way `from` -> `to` (feet). None: nothing of ours is there. `away`: bodies the game has taken elsewhere.
    pub fn step(&self,from:Option<V3>,to:V3,w:Who,away:&dyn Fn(u32)->bool)->Option<V3> {
        if self.posts.all.is_empty() || !to.iter().all(|v|v.is_finite()) {return None;}
        let from=from.filter(|f|(0..3).all(|j|(f[j]-to[j]).abs()<JUMP)).unwrap_or(to);
        // Nothing near the start and nothing near the end: by far the most fields.
        if self.deepest(from,Who{r:w.r+PIECE,..w},away).is_none() && self.deepest(to,w,away).is_none() {return None;}
        let d=[to[0]-from[0],to[1]-from[1]];
        let n=(d[0].hypot(d[1])/PIECE).ceil().max(1.);
        let mut p=from;
        for k in 1..=n as i32 {
            p[2]=from[2]+(to[2]-from[2])*k as f32/n;
            let q=[p[0]+d[0]/n,p[1]+d[1]/n,p[2]];
            let r=self.free(q,w,away);
            // Two walls that push each other's way: he stays where he was, but the way to more room is always open.
            let tight=|p:V3|self.deepest(p,Who{r:w.r-0.02,..w},away).map_or(0.,|d|d.0);
            let t=tight(r);
            p=if t>0. && t>=tight(p) {p}else{r};
        }
        ((p[0]-to[0]).abs()>1e-5 || (p[1]-to[1]).abs()>1e-5).then_some([p[0],p[1],to[2]])
    }
    /// Whether a line of sight is cut by one of the walls, and where.
    pub fn sight(&self,a:V3,b:V3,away:&dyn Fn(u32)->bool)->Option<V3> {
        if self.posts.all.is_empty() {return None;}
        let l=(b[0]-a[0]).hypot(b[1]-a[1]);
        let n=(l/(H*0.5)).ceil().max(1.);
        (0..=n as i32).map(|k|{let t=k as f32/n;std::array::from_fn(|j|a[j]+(b[j]-a[j])*t)}).find(|p:&V3|
            self.posts.of(cell(p[0]),cell(p[1])).iter().any(|q|q.stands(p[2],p[2]) && !away(q.body)))
    }
}
