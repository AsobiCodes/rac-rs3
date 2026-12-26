//! The carpet of our lawns ends in a ragged rim: every point carries how far it is from the end of the carpet, and close to it the shader
//! cuts leaves out (visibility.wgsl `leafBed`). Between two pieces of the carpet inside one lawn there can be a gap, and both pieces end at
//! it: the ground's own picture shows through as a straight line, plain from the air. Here the points at such a gap move over it to its
//! middle, so that the two pieces meet, and where pieces meet the carpet is cut no more than the rest of the map's lawns. The true end of
//! a lawn and all other points stay as they are. Holds for every map. RAC_TUNE lawn_join=1; 0 = as it was.
use super::V;
use super::carpet::{CARPET,Read,height,place};
use scene_winner::Data;
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize,Ordering::Relaxed};

/// Side of a cell of the search (metres).
const CELL:f32=0.5;
/// The widest gap that is closed, and how much higher or lower the other side may lie.
const REACH:f32=0.42;
const STEP:f32=0.1;
/// How far the two sides are put over each other.
const LAP:f32=0.02;
/// The furthest that a gap or an end is looked for, how far from a gap the cuts are taken back, how wide the ragged rim at a true end is.
const FAR:f32=1.2;
const BESIDE:f32=0.6;
const RIM:f32=0.5;
/// Cells of one face's box; a face larger than that is no carpet.
const MOST:i32=4096;
/// A body's forms: near, middle, far. Each is searched among its own kind.
const FORMS:usize=3;

fn cell(x:f32)->i32 {(x/CELL).floor() as i32}
struct Point {index:u32,form:usize,at:V,old:u8,/** Of the placement: its turn and size. */turn:[f32;9]}
/// What a point of the carpet lies at.
#[derive(Clone,Copy)]
enum Place {Inside,End,/** The way over the gap to its middle. */Gap(V)}
/// The faces of one form over the ground.
#[derive(Default)]
struct Cover {faces:Vec<[V;3]>,at:HashMap<[i32;2],Vec<u32>>}
impl Cover {
    fn add(&mut self,f:[V;3]) {
        let span=|k:usize|{let (a,b)=f.iter().fold((f32::MAX,f32::MIN),|s,p|(s.0.min(p[k]),s.1.max(p[k])));(cell(a),cell(b))};
        let ((x0,x1),(y0,y1))=(span(0),span(1));
        if x1.saturating_sub(x0).saturating_add(1).saturating_mul(y1.saturating_sub(y0).saturating_add(1))>MOST {return;}
        for x in x0..=x1 {for y in y0..=y1 {self.at.entry([x,y]).or_default().push(self.faces.len() as u32);}}
        self.faces.push(f);
    }
    /// How much higher the carpet lies at a place than the point.
    fn rise(&self,p:&V,x:f32,y:f32)->Option<f32> {
        self.at.get(&[cell(x),cell(y)])?.iter().find_map(|&n|height(&self.faces[n as usize],x,y).map(|z|z-p[2]).filter(|d|d.abs()<=STEP))
    }
    /// Straight out of the carpet at the point's side of the rim: the other piece has to lie there, and a little to both sides of that way too
    /// (a corner of the lawn's own rim is no gap).
    fn look(&self,p:&V)->Place {
        let (mut x,mut y)=(0f32,0f32);
        for k in 0..16 {
            let (s,c)=(k as f32*std::f32::consts::TAU/16.+0.1).sin_cos();
            if self.rise(p,p[0]+0.02*c,p[1]+0.02*s).is_none() {x+=c;y+=s;}
        }
        let l=x.hypot(y);
        if l<1. {return Place::Inside;}
        let (x,y)=(x/l,y/l);
        let over=|x:f32,y:f32,far:f32|(1..=(far*100.) as i32).map(|n|n as f32*0.01).find_map(|d|self.rise(p,p[0]+(d+0.005)*x,p[1]+(d+0.005)*y).map(|z|(d,z)));
        let Some((wide,z))=over(x,y,REACH) else{return Place::End};
        let (s,c)=0.4f32.sin_cos();
        if ![s,-s].iter().all(|s|over(c*x-s*y,s*x+c*y,1.5*REACH).is_some()) {return Place::End;}
        let d=0.5*wide+LAP;
        Place::Gap([x*d,y*d,z*(d/wide).min(1.)])
    }
}
/// Places on the ground, for the nearest one.
#[derive(Default)]
struct Near(HashMap<[i32;2],Vec<V>>);
impl Near {
    fn add(&mut self,p:V) {self.0.entry([cell(p[0]),cell(p[1])]).or_default().push(p);}
    fn to(&self,p:&V)->f32 {
        let (x,y)=(cell(p[0]),cell(p[1]));
        let mut best=FAR;
        for r in 0..=(FAR/CELL) as i32+1 {
            if (r-1) as f32*CELL>best {break;}
            for i in -r..=r {for j in -r..=r {
                if i.abs().max(j.abs())!=r {continue;}
                for q in self.0.get(&[x+i,y+j]).into_iter().flatten() {
                    let d=super::sub(*q,*p);
                    best=best.min(super::dot(d,d).sqrt());
                }
            }}
        }
        best
    }
}
fn spread<T:Send>(n:usize,one:impl Fn(usize)->T+Sync)->Vec<T> {
    let threads=std::thread::available_parallelism().map_or(4,|n|n.get()/2).clamp(1,12);
    let next=AtomicUsize::new(0);
    let mut all:Vec<(usize,Vec<T>)>=std::thread::scope(|s|{
        let jobs:Vec<_>=(0..threads).map(|_|s.spawn(||{
            let mut mine=Vec::new();
            loop {
                let k=next.fetch_add(1,Relaxed)*256;
                if k>=n {return mine;}
                mine.push((k,(k..(k+256).min(n)).map(&one).collect()));
            }
        })).collect();
        jobs.into_iter().flat_map(|j|j.join().unwrap_or_default()).collect()
    });
    all.sort_by_key(|x|x.0);
    all.into_iter().flat_map(|x|x.1).collect()
}
struct Found {shifts:Vec<(u32,V)>,moves:Vec<(u32,u8)>,points:usize,ends:usize,usual:u8,twice:usize}
fn read(r:&Read)->([Cover;FORMS],Vec<Point>,usize) {
    let carpet:Vec<bool>=(0..r.batches.len()).map(|k|r.carpet(k)).collect();
    let mut placed=vec![0u32;carpet.len()];
    let rows:Vec<_>=r.rows.iter().filter(|m|m[23]>=0. && r.forms(m).any(|k|carpet.get(k)==Some(&true))).collect();
    for m in &rows {for k in r.forms(m) {if let Some(n)=placed.get_mut(k) {*n+=1;}}}
    let (mut cover,mut points,mut twice)=(<[Cover;FORMS]>::default(),Vec::new(),0);
    for m in rows {
        let count=r.forms(m).len();
        for (form,k) in r.forms(m).enumerate().take(FORMS).filter(|x|carpet.get(x.1)==Some(&true)) {
            let ix=r.points(k,false);
            // A body with fewer forms shows its last one from further away too.
            let to=if form+1==count {FORMS} else {form+1};
            for t in ix.chunks_exact(3) {if let Some(f)=r.face(m,t) {for c in &mut cover[form..to] {c.add(f);}}}
            // A piece that lies at several places has one set of distances for all of them.
            if placed[k]>1 {twice+=1;continue;}
            let mut own=ix.to_vec();
            own.sort_unstable();own.dedup();
            for i in own {
                let Some(c)=r.v.get(i as usize) else{continue};
                if c[7].to_le_bytes()[3]!=CARPET {continue;}
                points.push(Point{index:i,form,at:place(m,c),turn:[m[0],m[1],m[2],m[4],m[5],m[6],m[8],m[9],m[10]],old:c[6].to_le_bytes()[3]});
            }
        }
    }
    (cover,points,twice)
}
fn look(g:&Data)->Option<Found> {
    let r=Read::new(g)?;
    let (cover,points,twice)=read(&r);
    let places=spread(points.len(),|n|cover[points[n].form].look(&points[n].at));
    let (mut gaps,mut ends)=(<[Near;FORMS]>::default(),<[Near;FORMS]>::default());
    for (p,w) in points.iter().zip(&places) {match w {Place::Gap(_)=>gaps[p.form].add(p.at),Place::End=>ends[p.form].add(p.at),Place::Inside=>()}}
    let away=spread(points.len(),|n|{let p=&points[n];(gaps[p.form].to(&p.at),ends[p.form].to(&p.at))});
    // How much the lawns of this map are cut where neither is near.
    let mut all:Vec<u8>=points.iter().zip(&away).filter(|x|x.1.0>=1. && x.1.1>=1.).map(|x|x.0.old).collect();
    all.sort_unstable();
    let usual=all.get(all.len()/2).copied().unwrap_or(255);
    let moves=points.iter().zip(&away).filter_map(|(p,(gap,end))|{
        // Pieces that meet without a gap carry an end where there is none.
        if *gap>=BESIDE && p.old as f32>=0.6*usual as f32 {return None;}
        let new=(usual as f32*(end/RIM).min(1.)) as u8;
        (new>p.old).then_some((p.index,new))
    }).collect();
    // Back into the body's own measure: turned the other way, by its size.
    let shifts:Vec<(u32,V)>=points.iter().zip(&places).filter_map(|(p,w)|{
        let Place::Gap(w)=w else{return None};
        let t=&p.turn;
        let size=t[0]*t[0]+t[3]*t[3]+t[6]*t[6];
        (size>1e-12).then(||(p.index,std::array::from_fn(|k|(t[k]*w[0]+t[3+k]*w[1]+t[6+k]*w[2])/size)))
    }).collect();
    Some(Found{shifts,moves,points:points.len(),ends:places.iter().filter(|p|matches!(p,Place::End)).count(),usual,twice})
}
/// Before anything else reads the packet's bodies.
pub(super) fn join(g:&mut Data) {
    if crate::devtune::f32("lawn_join",1.)<0.5 {return;}
    let began=std::time::Instant::now();
    let Some(f)=look(g).filter(|f|f.points>0) else{return};
    let Some(v)=g.get_mut("vertices") else{return};
    for (i,a) in &f.moves {if let Some(b)=v.get_mut(*i as usize*32+27) {*b=*a;}}
    for (i,d) in &f.shifts {super::shift(v,*i,d);}
    eprintln!("winner: carpet of the lawns: {} of {} points moved over a gap, {} at a true end, {} where pieces meet cut as the others ({}), {} pieces lie at several places and stay, {:.2} s",
        f.shifts.len(),f.points,f.ends,f.moves.len(),f.usual,f.twice,began.elapsed().as_secs_f32());
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Two carpets of 2 x 2 m side by side, each with distance 0 round its own rim.
    #[test]
    fn two_carpets_side_by_side_are_one() {
        let mark=f32::from_le_bytes([0,0,127,CARPET]);
        let (mut v,mut ix)=(Vec::<[f32;8]>::new(),Vec::<u32>::new());
        for side in 0..2 {
            let from=v.len() as u32;
            for y in 0..21 {for x in 0..21 {
                let d=(x.min(20-x).min(y).min(20-y) as f32*0.1/0.5).min(1.);
                v.push([side as f32*2.2+x as f32*0.1,y as f32*0.1,0.,1.,0.,0.,f32::from_le_bytes([0,0,0,(d*255.) as u8]),mark]);
            }}
            for y in 0..20u32 {for x in 0..20u32 {let a=from+y*21+x;ix.extend([a,a+1,a+22,a,a+22,a+21]);}}
        }
        let n=ix.len() as u32;
        let mut m=[0f32;24];
        m[0]=1.;m[5]=1.;m[10]=1.;m[22]=1.;m[16]=2.;m[17]=1.;m[12]=2.;m[13]=1.;
        let mut g=Data::from([("vertices".into(),bytemuck::cast_slice(&v).to_vec()),("indices".into(),bytemuck::cast_slice(&ix).to_vec()),
            ("batches".into(),bytemuck::cast_slice(&[[0u32,0,n,0]]).to_vec()),("instances".into(),bytemuck::cast_slice(&[m]).to_vec())]);
        let f=look(&g).unwrap();
        assert!(f.shifts.len()>=30);
        for (i,a) in &f.moves {g.get_mut("vertices").unwrap()[*i as usize*32+27]=*a;}
        let a=|x:usize,y:usize|g["vertices"][(y*21+x)*32+27];
        assert_eq!(a(20,10),f.usual);
        assert!(f.shifts.iter().any(|s|s.0==10*21+20 && (s.1[0]-0.12).abs()<0.015));
        assert_eq!(a(0,10),0);
    }
}
