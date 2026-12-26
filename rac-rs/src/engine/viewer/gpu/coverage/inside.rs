//! Scenery the eye stands in or behind. The game draws a tie from its front side only (rac_formats::tie_front), so a camera inside a pillar
//! looks through it; ours stood before a grey wall. Two questions for every body near the eye:
//! - Where do lines through the picture meet the back of the game's own mesh first? Then the bodies that stand for it are drawn with their
//!   front sides only (scene_winner `Inside`), and deep inside only with the faces that stand for one of the game's; where the game shows nothing of it and the eye is well inside, they are left out whole.
//! - Our bodies are thicker than the game's mesh: close to it the eye can stand in OUR body while the game shows the open scene. How much of
//!   the picture does our body cover where the game shows none of the tie? Is that much, what stands within 3 m of the eye is left out and the
//!   rest of the body stays: a rib that goes round a whole room has its far foot in the picture. Its near faces that stand for one of the
//!   game's stay too, from half a metre on. RAC_TUNE one_sided_far=0: such a body is left out whole, as before.
//! A room made of one tie shows its fronts to an eye inside: it stays. Left out is the picture only, shadows keep the body.
//! RAC_TUNE one_sided=0: as before. Open: well inside a pillar the inner sides of loose slabs still show.
use super::Packet;
use crate::viewer::Scene;
use std::collections::{HashMap,HashSet};
type V=[f32;3];
type Tri=[V;3];
/// Lines through the picture, across and down; how many must meet a back before anything changes; metres they reach.
const LINES:[usize;2]=[12,7];
const ENOUGH:usize=2;
const REACH:f32=40.;
/// Room round the box of a tie, metres.
const ROUND:f32=1.5;
/// Share of a body's triangles whose winding and point normals agree, from which its normals tell front from back.
const SOUND:f32=0.97;
/// Squares of the picture in which our body is held against the game's mesh.
const GRID:[usize;2]=[24,14];
/// The eye is close to the game's mesh: metres to come in, to go out. Metres in which our body counts as standing before the eye.
const CLOSE:[f32;2]=[1.2,1.5];
const BEFORE:f32=3.;
/// While the body is still drawn, sides of it that face the eye count only this near: a wall one walks up to stays.
const FACING:f32=0.5;
/// Deep in the game's mesh a face of ours is drawn when one of the game's lies this near (metres) and looks the same way (cosine).
const ALIKE:[f32;2]=[0.6,0.5];
/// Triangles of one flat sheet: cosine between them, metres off the plane.
const SHEET:[f32;2]=[0.95,0.05];
/// Share of the picture our body may cover where the game shows none of the tie: above the first it goes, below the second it comes back.
const TOO_MUCH:[f32;2]=[0.08,0.03];
/// Share of all directions in which the eye sees the inner side of the game's mesh: 1 = closed round the eye, 0.5 = before a wide wall's back.
const DEEP:[f32;2]=[0.6,0.5];

/// The nearest form of the scenery bodies, by batch: corners in steps of 1/65535 of the batch's box.
#[derive(Default)]
pub(super) struct Shapes(HashMap<usize,Vec<[u16;9]>>);
/// Runs of triangles of a body, counted from its first.
type Runs=Vec<std::ops::Range<u32>>;
impl Shapes {
    pub(super) fn read(data:&scene_winner::Data,wanted:&HashSet<usize>,boxes:&[[V;2]])->Self {
        if crate::devtune::f32("one_sided",1.)<0.5 {return Self::default();}
        let (v,ix)=(&data["vertices"],&data["indices"]);
        let mut all=0;
        let of=|k:usize|->Option<Vec<[u16;9]>> {
            let b:[u32;4]=bytemuck::pod_read_unaligned(data["batches"].get(k*16..k*16+16)?);
            let [lo,hi]=*boxes.get(k)?;
            let from=b[0] as usize*4;
            ix.get(from..from+(b[1]+b[2]) as usize*4)?.chunks_exact(12).map(|t|{
                let mut out=[0u16;9];
                for (c,i) in t.chunks_exact(4).enumerate() {
                    let at=u32::from_le_bytes(i.try_into().ok()?) as usize*32;
                    let p:V=bytemuck::pod_read_unaligned(v.get(at..at+12)?);
                    for j in 0..3 {out[3*c+j]=((p[j]-lo[j])/(hi[j]-lo[j]).max(1e-6)*65535.).round() as u16;}
                }
                Some(out)
            }).collect()
        };
        let list:HashMap<usize,Vec<[u16;9]>>=wanted.iter().filter_map(|&k|{let t=of(k)?;all+=t.len();Some((k,t))}).collect();
        eprintln!("winner: {} scenery forms kept for the eye test, {all} triangles, {} MB",list.len(),all*18/1_000_000);
        Self(list)
    }
    /// The triangles of a placed body.
    fn placed(&self,row:&[f32;24],boxes:&[[V;2]])->Vec<Tri> {
        let k=row[15] as usize;
        let (Some(list),Some(&[lo,hi]))=(self.0.get(&k),boxes.get(k)) else{return Vec::new()};
        // Mirrored: the winding turns with it, the point normals do not (visibility.wgsl `vertex`).
        let m=|r:usize|->V {[row[4*r],row[4*r+1],row[4*r+2]]};
        let mirrored=dot(m(0),cross(m(1),m(2)))<0.;
        list.iter().map(|t|std::array::from_fn(|c|{
            let c=if mirrored {2-c} else {c};
            let p:V=std::array::from_fn(|j|lo[j]+(hi[j]-lo[j])*f32::from(t[3*c+j])/65535.);
            std::array::from_fn(|r|row[4*r]*p[0]+row[4*r+1]*p[1]+row[4*r+2]*p[2]+row[4*r+3])
        })).collect()
    }
}

/// `main`: scenery that is asked about; the others (moss, plants, loose layers) go with the ties they lie on.
struct Body {id:usize,ties:Vec<usize>,lo:V,hi:V,main:bool,sound:bool}
#[derive(Clone,Copy,PartialEq,Debug)]
enum How {Fronts,
    /// As `Fronts`, and only the faces that stand for one of the game's.
    Alike,
    /// Left out near the eye only.
    Far,Out}
/// inside.wgsl `leaves`: faces turned inside out (their fronts go instead of their backs); both sides stay; the last half metre before the eye
/// goes; the last 3 m go.
const TURNED:u32=1;
const BOTH:u32=2;
const HALF:u32=4;
const NEAR:u32=8;
/// The faces of ours that stand for one of the game's, those that do and are turned inside out, those the game shows from both sides, and the rest.
#[derive(Default)]
struct Sorted {right:Runs,turned:Runs,both:Runs,rest:Runs}
#[derive(Default)]
struct Game {one:Vec<Tri>,both:Vec<Tri>}
#[derive(Default)]
pub(super) struct Within {scene:Option<usize>,list:Vec<Body>,game:HashMap<usize,Game>,own:HashMap<usize,Vec<Tri>>,alike:HashMap<usize,Sorted>,on:HashMap<usize,How>,seen:Option<([V;4],[f32;2])>}

fn sub(a:V,b:V)->V {std::array::from_fn(|i|a[i]-b[i])}
fn dot(a:V,b:V)->f32 {a[0]*b[0]+a[1]*b[1]+a[2]*b[2]}
fn cross(a:V,b:V)->V {[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}

/// Per batch the share of triangles whose winding looks to the side of their point normals.
pub(super) fn sound(data:&scene_winner::Data)->Vec<f32> {
    let (v,ix)=(&data["vertices"],&data["indices"]);
    let corner=|i:&[u8]|->Option<(V,V)> {
        let at=u32::from_le_bytes(i.try_into().ok()?) as usize*32;
        let b=v.get(at..at+32)?;
        Some((bytemuck::pod_read_unaligned(&b[..12]),std::array::from_fn(|k|b[28+k] as i8 as f32)))
    };
    data["batches"].chunks_exact(16).map(|b|{
        let b:[u32;4]=bytemuck::pod_read_unaligned(b);
        let from=b[0] as usize*4;
        let (mut good,mut all)=(0usize,0usize);
        for t in ix.get(from..from+(b[1]+b[2]) as usize*4).unwrap_or(&[]).chunks_exact(12) {
            let (Some(a),Some(b),Some(c))=(corner(&t[..4]),corner(&t[4..8]),corner(&t[8..])) else{continue};
            let n=cross(sub(b.0,a.0),sub(c.0,a.0));
            if dot(n,n)<1e-12 {continue;}
            all+=1;
            good+=usize::from((0..3).map(|i|n[i]*(a.1[i]+b.1[i]+c.1[i])).sum::<f32>()>0.);
        }
        if all==0 {0.} else {good as f32/all as f32}
    }).collect()
}

/// How many of the lines meet a back first.
fn backs(tris:&[Tri],eye:V,[right,up,forward]:[V;3],tan:[f32;2])->usize {
    // Per triangle the planes through the eye and its sides, its own plane, and whether the eye is behind it.
    let all:Vec<([V;3],V,f32)>=tris.iter().map(|t|{
        let [a,b,c]=t.map(|p|sub(p,eye));
        let n=cross(sub(b,a),sub(c,a));
        ([cross(a,b),cross(b,c),cross(c,a)],n,dot(n,a))
    }).collect();
    (0..LINES[0]*LINES[1]).filter(|k|{
        let x=((k%LINES[0]) as f32+0.5)/LINES[0] as f32*2.-1.;
        let y=((k/LINES[0]) as f32+0.5)/LINES[1] as f32*2.-1.;
        let d:V=std::array::from_fn(|i|forward[i]+right[i]*x*tan[0]+up[i]*y*tan[1]);
        let mut best=(REACH,false);
        for (side,n,at) in &all {
            let s=side.map(|p|dot(p,d));
            if !(s.iter().all(|x|*x>=0.) || s.iter().all(|x|*x<=0.)) {continue;}
            let z=at/dot(*n,d);
            if z>0.02 && z<best.0 {best=(z,*at>0.);}
        }
        best.1
    }).count()
}

/// Metres from a point to a triangle.
fn far(p:V,[a,b,c]:Tri)->f32 {
    let n=cross(sub(b,a),sub(c,a));
    let nn=dot(n,n);
    if nn>1e-12 && [(a,b),(b,c),(c,a)].iter().all(|&(u,v)|dot(cross(sub(v,u),sub(p,u)),n)>=0.) {return dot(sub(p,a),n).abs()/nn.sqrt();}
    [(a,b),(b,c),(c,a)].iter().map(|&(u,v)|{
        let e=sub(v,u);
        let t=(dot(sub(p,u),e)/dot(e,e).max(1e-12)).clamp(0.,1.);
        let d:V=std::array::from_fn(|i|p[i]-u[i]-e[i]*t);
        dot(d,d).sqrt()
    }).fold(f32::MAX,f32::min)
}
/// Share of all directions in which the eye meets the inner side of the triangles, less those in which it meets the outer one.
fn round_eye(tris:&[Tri],eye:V)->f32 {
    tris.iter().map(|t|{
        let [a,b,c]=t.map(|p|sub(p,eye));
        let [x,y,z]=[a,b,c].map(|p|dot(p,p).sqrt());
        2.*dot(a,cross(b,c)).atan2(x*y*z+dot(a,b)*z+dot(b,c)*x+dot(c,a)*y)
    }).sum::<f32>()/(4.*std::f32::consts::PI)
}
/// Where the game's faces lie, ours are seen from the game's side, whatever way they are turned: a sheet laid on the pillars of a room was inside
/// out, and with its backs the pillar was gone. The inner sides of ribs and slabs we set on a pillar stand for none.
fn alike(own:&[Tri],one:&[Tri],both:&[Tri])->Sorted {
    let unit=|t:&Tri|{let n=cross(sub(t[1],t[0]),sub(t[2],t[0]));let l=dot(n,n).sqrt().max(1e-12);n.map(|x|x/l)};
    let game:Vec<(V,&Tri,bool)>=one.iter().map(|t|(unit(t),t,false)).chain(both.iter().map(|t|(unit(t),t,true))).collect();
    // 1 = as one of the game's, 3 = one with two sides, 2 = against all that lie there, 0 = none there.
    let kind=|t:&Tri|->u8 {
        let n=unit(t);
        let mid:V=std::array::from_fn(|i|(t[0][i]+t[1][i]+t[2][i])/3.);
        let mut out=0;
        for (m,g,two) in &game {
            let way=dot(n,*m);
            if way.abs()<=ALIKE[1] || (way<0. && !two && out!=0) || dot(sub(mid,g[0]),*m).abs()>=ALIKE[0] || far(mid,**g)>=ALIKE[0] {continue;}
            if way>0. && !two {return 1;}
            out=if *two {3} else {2};
        }
        out
    };
    // A big body has millions of pairs: over all cores, once when the eye comes in.
    let size=if own.len()*game.len()>500_000 {own.len().div_ceil(std::thread::available_parallelism().map_or(4,|n|n.get().min(12)))} else {own.len()}.max(1);
    let mut kinds:Vec<u8>=std::thread::scope(|s|{
        let mut parts=own.chunks(size);
        let first=parts.next().unwrap_or(&[]);
        let work:Vec<_>=parts.map(|p|s.spawn(||p.iter().map(kind).collect::<Vec<u8>>())).collect();
        let mut all:Vec<u8>=first.iter().map(kind).collect();
        for w in work {all.extend(w.join().expect("sorting the faces round the eye"));}
        all
    });
    whole_sheets(own,&mut kinds);
    let mut out=Sorted::default();
    for (k,kind) in kinds.iter().enumerate() {
        let runs=match kind {1=>&mut out.right,2=>&mut out.turned,3=>&mut out.both,_=>&mut out.rest};
        let k=k as u32;
        match runs.last_mut() {Some(r) if r.end==k=>r.end+=1,_=>runs.push(k..k+1)}
    }
    out
}
/// A flat sheet of ours counts as one: where some of its triangles lie near a face of the game and the others a little too far, those go with
/// them, corner by corner. Without it every second triangle of a pillar's side was gone.
fn whole_sheets(own:&[Tri],kinds:&mut [u8]) {
    if !kinds.contains(&0) || kinds.iter().all(|k|*k==0) {return;}
    let key=|p:&V|p.map(|x|(x*200.).round() as i32);
    let mut at:HashMap<[i32;3],Vec<u32>>=HashMap::with_capacity(own.len());
    for (k,t) in own.iter().enumerate() {if kinds[k]==0 {for p in t {at.entry(key(p)).or_default().push(k as u32);}}}
    let unit=|t:&Tri|{let n=cross(sub(t[1],t[0]),sub(t[2],t[0]));let l=dot(n,n).sqrt().max(1e-12);n.map(|x|x/l)};
    let mut next:Vec<u32>=(0..own.len() as u32).filter(|&k|kinds[k as usize]!=0).collect();
    while let Some(k)=next.pop() {
        let t=&own[k as usize];
        let n=unit(t);
        for p in t {
            let Some(round)=at.get_mut(&key(p)) else{continue};
            round.retain(|&o|{
                if kinds[o as usize]!=0 {return false;}
                let other=&own[o as usize];
                if dot(n,unit(other))<SHEET[0] || other.iter().any(|q|dot(sub(*q,t[0]),n).abs()>SHEET[1]) {return true;}
                kinds[o as usize]=kinds[k as usize];
                next.push(o);
                false
            });
        }
    }
}
/// Which sides of the triangles count, by the winding: all, those that face the eye, those that do not.
#[derive(Clone,Copy,PartialEq)]
enum Sides {All,Fronts,Backs}
/// The camera: right, up, forward and the half picture at a depth of one.
struct Eye {at:V,axes:[V;3],tan:[f32;2]}
impl Eye {
    /// Marks the squares of the picture whose middle a triangle covers nearer than `reach`.
    fn cover(&self,tris:&[Tri],sides:Sides,reach:f32,out:&mut [bool]) {
        for t in tris {
            // Right, up, forward is a left-handed frame: a triangle that shows its front has its normal (n) turned away from the eye here.
            // In the picture: x and y are +-1 at its edges at a depth of one.
            let z=t.map(|p|dot(sub(p,self.at),self.axes[2]));
            if z.iter().all(|z|*z<0.02) || z.iter().all(|z|*z>reach) {continue;}
            let [a,b,c]:[V;3]=std::array::from_fn(|i|{let p=sub(t[i],self.at);[dot(p,self.axes[0])/self.tan[0],dot(p,self.axes[1])/self.tan[1],z[i]]});
            let n=cross(sub(b,a),sub(c,a));
            let at=dot(n,a);
            if sides!=Sides::All && (at>0.)!=(sides==Sides::Fronts) {continue;}
            let mut span=[[0,GRID[0]],[0,GRID[1]]];
            if z.iter().all(|z|*z>0.02) {
                for k in 0..2 {
                    let q=[a,b,c].map(|p|(p[k]/p[2]+1.)*0.5*GRID[k] as f32-0.5);
                    span[k]=[q.iter().copied().fold(f32::MAX,f32::min).ceil().max(0.) as usize,(q.iter().copied().fold(f32::MIN,f32::max).floor()+1.).clamp(0.,GRID[k] as f32) as usize];
                }
            }
            let side=[cross(a,b),cross(b,c),cross(c,a)];
            for y in span[1][0]..span[1][1] {
                for x in span[0][0]..span[0][1] {
                    let d=[(x as f32+0.5)/GRID[0] as f32*2.-1.,(y as f32+0.5)/GRID[1] as f32*2.-1.,1.];
                    let s=side.map(|p|dot(p,d));
                    if !(s.iter().all(|x|*x>=0.) || s.iter().all(|x|*x<=0.)) {continue;}
                    let z=at/dot(n,d);
                    if z>0.02 && z<reach {out[y*GRID[0]+x]=true;}
                }
            }
        }
    }
}
/// What the picture has of a body, in shares: the game's mesh, ours close before the eye where the game shows nothing.
struct Seen {backs:usize,deep:f32,game:f32,gap:f32,extra:f32}
fn judge(s:&Seen,was:Option<How>,sound:bool)->Option<How> {
    let k=usize::from(matches!(was,Some(How::Out | How::Far)));
    let behind=s.backs>=if was.is_some() {1} else {ENOUGH};
    if behind && s.deep>DEEP[k] && s.game<=[0.,0.01][k] {return Some(How::Out);}
    if s.gap<CLOSE[k] && s.extra>TOO_MUCH[k] && s.extra>[2.,1.5][k]*s.game {return Some(How::Far);}
    let deep=s.deep>DEEP[usize::from(was==Some(How::Alike))];
    (behind && sound).then_some(if deep {How::Alike} else {How::Fronts})
}

impl Packet {
    /// Once per scene, with the routes: which bodies stand for which one-sided tie.
    fn enclose(&mut self,pieces:&[(usize,usize)],s:&Scene) {
        self.within=Within{scene:self.scene,..Default::default()};
        if crate::devtune::f32("one_sided",1.)<0.5 || s.tie_front.iter().all(|f|f.faces.is_empty()) {return;}
        let tie_of:HashMap<usize,usize>=pieces.iter().map(|&(tie,piece)|(piece,tie)).collect();
        let mut source:HashMap<usize,Vec<usize>>=HashMap::new();
        for (id,piece) in self.pal.iter().map(|(&p,&id)|(id,p)).chain(self.layers.values().flatten().map(|(k,&id)|(id,k.2))) {
            source.entry(self.replaced.get(&id).copied().unwrap_or(id)).or_default().push(piece);
        }
        let (mut fit,mut unsound,mut loose)=(0,0,0);
        for (id,from) in source {
            let ties:Option<Vec<usize>>=from.iter().map(|p|tie_of.get(p).copied().filter(|&t|s.tie_front.get(t).is_some_and(|f|!f.faces.is_empty()))).collect();
            let Some(mut ties)=ties else{continue};
            ties.sort_unstable();ties.dedup();
            let k=self.rows[id][15] as usize;
            if self.cuts.has_body(k..k+1) {continue;}
            let sound=self.sound.get(k).is_some_and(|&x|x>=SOUND);
            let main=sound || self.shapes.0.contains_key(&k);
            if !main {loose+=1;} else if sound {fit+=1;} else {unsound+=1;}
            let (mut lo,mut hi)=([f32::MAX;3],[f32::MIN;3]);
            for p in ties.iter().flat_map(|&t|s.tie_front[t].placed()).flatten() {for i in 0..3 {lo[i]=lo[i].min(p[i]);hi[i]=hi[i].max(p[i]);}}
            self.within.list.push(Body{id,ties,lo:lo.map(|x|x-ROUND),hi:hi.map(|x|x+ROUND),main,sound});
        }
        self.within.list.sort_unstable_by_key(|b|b.id);
        eprintln!("winner: {fit} bodies are seen from their front side only when the eye is behind their tie ({unsound} more can only be left out, {loose} go with the tie they lie on)");
    }
    fn seen_of(&self,b:&Body,w:&Within,e:&Eye,out:bool)->Seen {
        let game=||b.ties.iter().filter_map(|t|w.game.get(t));
        let mut shown=[false;GRID[0]*GRID[1]];
        let mut s=Seen {backs:0,deep:0.,game:0.,gap:f32::MAX,extra:0.};
        for g in game() {
            s.backs+=backs(&g.one,e.at,e.axes,e.tan);
            s.deep+=round_eye(&g.one,e.at);
            s.gap=g.one.iter().chain(&g.both).map(|t|far(e.at,*t)).fold(s.gap,f32::min);
            e.cover(&g.one,Sides::Fronts,f32::MAX,&mut shown);
            e.cover(&g.both,Sides::All,f32::MAX,&mut shown);
        }
        let share=|n:usize|n as f32/shown.len() as f32;
        s.game=share(shown.iter().filter(|x|**x).count());
        if s.gap<CLOSE[1] && let Some(own)=w.own.get(&b.id) {
            let mut ours=[false;GRID[0]*GRID[1]];
            if out || !b.sound {e.cover(own,Sides::All,BEFORE,&mut ours);} else {
                e.cover(own,Sides::Backs,BEFORE,&mut ours);
                e.cover(own,Sides::Fronts,FACING,&mut ours);
            }
            s.extra=share(ours.iter().zip(&shown).filter(|(o,g)|**o && !**g).count());
        }
        s
    }
    /// Once a frame. `v`: right, up, forward.
    pub(in crate::viewer) fn look_through(&mut self,s:&Scene,eye:V,v:[V;3],tan:[f32;2],r:&mut scene_winner::Renderer,q:&wgpu::Queue) {
        if self.within.scene!=self.scene && let Some(layers)=&s.p5 {self.enclose(layers.tie_pieces(),s);}
        let view=([eye,v[0],v[1],v[2]],tan);
        if self.within.seen==Some(view) {return;}
        self.within.seen=Some(view);
        let _s=crate::viewer::profile::span("w_inside");
        let mut w=std::mem::take(&mut self.within);
        let list=std::mem::take(&mut w.list);
        let round:Vec<&Body>=list.iter().filter(|b|(0..3).all(|i|eye[i]>b.lo[i] && eye[i]<b.hi[i])
            && !b.ties.iter().any(|t|s.tie_home.contains_key(t) || s.tie_hid.get(*t).copied().unwrap_or(false))).collect();
        w.game.retain(|t,_|round.iter().any(|b|b.ties.contains(t)));
        w.alike.retain(|id,_|round.iter().any(|b|b.id==*id));
        w.own.retain(|id,_|round.iter().any(|b|b.id==*id));
        let e=Eye {at:eye,axes:v,tan};
        let far=crate::devtune::f32("one_sided_far",1.)>0.5;
        let mut on:HashMap<usize,How>=HashMap::new();
        for b in round.iter().filter(|b|b.main) {
            for &t in &b.ties {w.game.entry(t).or_insert_with(||Game {one:s.tie_front[t].placed(),both:s.tie_front[t].placed_both()});}
            w.own.entry(b.id).or_insert_with(||self.shapes.placed(&self.rows[b.id],&self.boxes));
            let was=w.on.get(&b.id).copied();
            let seen=self.seen_of(b,&w,&e,matches!(was,Some(How::Out | How::Far)));
            let how=judge(&seen,was,b.sound).map(|h|if h==How::Far && !far {How::Out} else {h});
            if crate::devtune::f32("one_sided_log",0.)>0.5 && how!=was {
                eprintln!("one_sided: eye {eye:.2?} body {} ties {:?} {was:?} -> {how:?}: backs {} deep {:.2} game {:.3} gap {:.2} extra {:.3}",b.id,b.ties,seen.backs,seen.deep,seen.game,seen.gap,seen.extra);
            }
            if how.is_some_and(|h|h!=How::Out) && b.sound && !w.alike.contains_key(&b.id) && let Some(own)=w.own.get(&b.id).filter(|o|!o.is_empty()) {
                let of=|side:fn(&Game)->&Vec<Tri>|->Vec<Tri> {b.ties.iter().filter_map(|t|w.game.get(t)).flat_map(side).copied().collect()};
                let (one,both)=(of(|g|&g.one),of(|g|&g.both));
                let sorted=alike(own,&one,&both);
                if crate::devtune::f32("one_sided_log",0.)>0.5 {
                    let n=|r:&Runs|r.iter().map(|r|r.len()).sum::<usize>();
                    eprintln!("one_sided: body {} faces: {} as the game's, {} inside out, {} two-sided, {} of our own",b.id,n(&sorted.right),n(&sorted.turned),n(&sorted.both),n(&sorted.rest));
                }
                w.alike.insert(b.id,sorted);
            }
            if let Some(h)=how {on.insert(b.id,h);}
        }
        for how in [How::Out,How::Far] {
            let gone:HashSet<usize>=round.iter().filter(|b|b.main && matches!(on.get(&b.id),Some(h) if *h==How::Out || *h==how)).flat_map(|b|b.ties.iter().copied()).collect();
            for b in round.iter().filter(|b|!b.main && b.ties.iter().all(|t|gone.contains(t))) {on.entry(b.id).or_insert(how);}
        }
        let mut bodies:Vec<scene_winner::inside::Part>=Vec::new();
        for (&id,&how) in &on {
            if self.rows[id][23]<0. || self.hidden.contains(&(id as u32)) || self.away.hides(id as u32) {continue;}
            let first=self.rows[id][15] as usize;
            let [at,solid,cut,_]=self.cuts.stands(self.moved.get(&first).map_or(first,|m|m.0));
            let whole=[at..at+solid,at+solid..at+solid+cut];
            let of=|runs:&Runs|whole.clone().map(|r|runs.iter().map(|k|(at+3*k.start).max(r.start)..(at+3*k.end).min(r.end)).filter(|k|k.start<k.end).collect());
            let all=||whole.clone().map(|r|std::iter::once(r).filter(|r|!r.is_empty()).collect());
            let id=id as u32;
            match (how,w.alike.get(&(id as usize))) {
                (How::Out,_)=>bodies.push((id,0,Default::default())),
                (How::Far,Some(f))=>bodies.extend([(id,HALF,of(&f.right)),(id,HALF|TURNED,of(&f.turned)),(id,HALF|BOTH,of(&f.both)),(id,NEAR|BOTH,of(&f.rest))]),
                (How::Far,None)=>bodies.push((id,NEAR|BOTH,all())),
                (_,Some(f))=>{
                    bodies.extend([(id,0,of(&f.right)),(id,TURNED,of(&f.turned)),(id,BOTH,of(&f.both))]);
                    if how==How::Fronts {bodies.push((id,0,of(&f.rest)));}
                }
                _=>bodies.push((id,0,all())),
            }
        }
        bodies.sort_unstable_by_key(|b|(b.0,b.1));
        w.on=on;
        w.list=list;
        self.within=w;
        r.distant.inside.set(q,bodies);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A square standing at x, seen from the side of smaller x.
    fn wall(x:f32,r:f32)->Vec<Tri> {let p=|y:f32,z:f32|[x,y*r,z*r];vec![[p(-1.,-1.),p(-1.,1.),p(1.,1.)],[p(-1.,-1.),p(1.,1.),p(1.,-1.)]]}
    #[test]
    fn a_wall_covers_the_picture_from_its_front_only() {
        let e=Eye {at:[0.;3],axes:[[0.,-1.,0.],[0.,0.,1.],[1.,0.,0.]],tan:[0.9,0.5]};
        let count=|t:&[Tri],fronts:bool|{let mut g=[false;GRID[0]*GRID[1]];e.cover(t,if fronts {Sides::Fronts} else {Sides::All},3.,&mut g);g.iter().filter(|x|**x).count()};
        let front=wall(1.,5.);
        let back:Vec<Tri>=front.iter().map(|t|[t[2],t[1],t[0]]).collect();
        assert_eq!((count(&front,true),count(&back,true),count(&back,false)),(336,0,336));
        assert_eq!((count(&wall(4.,50.),true),count(&wall(-1.,5.),true)),(0,0));
        assert!((far([0.;3],front[0])-1.).abs()<1e-5);
        assert!(round_eye(&back,[0.;3])>0.4 && round_eye(&front,[0.;3])< -0.4);
    }
    #[test]
    fn what_leaves_and_what_stays() {
        let s=|backs,deep,game,gap,extra|Seen {backs,deep,game,gap,extra};
        // In the pillar with a floor in view.
        assert_eq!(judge(&s(53,0.67,0.66,0.1,0.),None,true),Some(How::Alike));
        // In the pillar; in our fin beside it; a room of one tie; a wall in front of the eye.
        assert_eq!(judge(&s(84,0.68,0.,5.,0.),None,true),Some(How::Out));
        assert_eq!(judge(&s(0,-0.32,0.017,0.1,0.98),None,true),Some(How::Far));
        let (w,x)=(wall(1.,5.),wall(1.1,4.));
        // The second half of a flat panel lies too far off: it goes with the first.
        let own=[x[0],[x[0][1],[1.1,-4.,9.],x[0][2]]];
        assert_eq!(alike(&own,&w[..1],&[]).rest.len(),0);
        // A wall of the game; ours on it, one turned inside out, one across it.
        let own=[x[0],[x[1][2],x[1][1],x[1][0]],[[1.,0.,0.],[2.,0.,0.],[1.5,0.,1.]]];
        let f=alike(&own,&w,&[]);
        assert_eq!((f.right,f.turned,f.rest),(vec![0..1],vec![1..2],vec![2..3]));
        assert_eq!(judge(&s(0,-0.9,1.,0.8,0.),None,true),None);
        assert_eq!(judge(&s(0,-0.4,0.9,0.3,0.1),None,true),None);
    }
}
