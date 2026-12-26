//! A plant stands in the ground. Our bodies of the disc's plants end where the disc's picture did, or a little higher, and the ground under
//! them may slope: then the foot is free in the air. When a map is read each upright plant goes down until its foot meets the ground under
//! it, on a slope until the far side does too, there by a fixed share of its height at most. Never up. RAC_TUNE plant_foot=0: as the packet
//! has it. A bush whose twigs reach lower than its body stood on the tips of them: the body over its middle goes to the ground, the twigs
//! go into it. What hangs, grows out of a wall or has no ground near its foot stays where it is; the game's own data and the walls do not change.
use super::sources::Packet;
use std::collections::{HashMap,HashSet};
use std::sync::atomic::{AtomicU32,AtomicUsize,Ordering::Relaxed};

/// The foot: the lowest points of the finest form on so many cells a side, within this share of the height.
const GRID:usize=5;
const LOW:f32=0.12;
/// Ground further under the foot than this share of the height (and these metres) is not its own.
const REACH:(f32,f32,f32)=(0.6,0.25,1.2);
/// How much of its height may go into the ground on a slope, beyond the first touch.
const SLOPE:f32=0.2;
/// The middle of a plant: this share of its half width, looked at from below in so many places a side.
const HEART:(f32,usize)=(0.16,7);
/// The underside there is its body, not a crown on a stem, up to this share of the height; so far it may go down.
const BODY:f32=0.4;
/// A tall one goes no deeper than this for it (metres).
const DEEP:f32=0.4;
/// Smaller steps are not seen (metres).
const SEEN:f32=0.015;
/// Upright: the up axis of the body against that of the world.
const UPRIGHT:f32=0.7;
/// Side of a cell of the ground (metres).
const CELL:f32=0.5;
/// A ground triangle steeper than this (up part of its normal) is a wall.
const FLOOR:f32=0.35;

/// One plant: where its foot is over the ground.
#[derive(Clone,Debug)]
pub struct Foot {
    pub id:usize,pub asset:String,pub mesh:usize,pub piece:usize,pub at:[f32;3],pub high:f32,pub up:f32,
    /// Lowest point of the body.
    pub low:f32,
    /// Smallest and nearly largest distance of the foot's points over the ground; None = no ground near.
    pub gap:Option<[f32;2]>,
    /// The underside of its middle over the ground.
    pub heart:Option<f32>,
    /// The up part of the ground's normal under it.
    pub flat:f32,
    /// Metres it goes down.
    pub down:f32,
}
struct Plant {id:usize,first:usize,count:usize,heart:Option<usize>,high:f32,up:f32,low:f32}
struct Tables<'a> {v:&'a [[f32;8]],ix:&'a [u32],batches:&'a [[u32;4]]}
impl<'a> Tables<'a> {
    fn new(data:&'a scene_winner::Data)->Option<Self> {
        Some(Self{v:bytemuck::try_cast_slice(data.get("vertices")?).ok()?,ix:bytemuck::try_cast_slice(data.get("indices")?).ok()?,batches:bytemuck::try_cast_slice(data.get("batches")?).ok()?})
    }
    fn list(&self,k:usize)->&'a [u32] {
        self.batches.get(k).and_then(|b|self.ix.get(b[0] as usize..(b[0]+b[1]+b[2]) as usize)).unwrap_or(&[])
    }
    fn at(&self,i:u32)->[f32;3] {self.v.get(i as usize).map_or([f32::NAN;3],|v|[v[0],v[1],v[2]])}
    /// Points of the underside of a batch, local.
    fn foot(&self,k:usize,b:&[[f32;3];2])->Vec<[f32;3]> {
        let top=b[0][2]+(b[1][2]-b[0][2])*LOW;
        let mut low:[Option<[f32;3]>;GRID*GRID]=[None;GRID*GRID];
        let list=self.list(k);
        // The foot's own width, not that of the crown.
        let (mut lo,mut hi)=([f32::MAX;2],[f32::MIN;2]);
        for p in list.iter().map(|&i|self.at(i)).filter(|p|p[2]<=top) {for j in 0..2 {lo[j]=lo[j].min(p[j]);hi[j]=hi[j].max(p[j]);}}
        for p in list.iter().map(|&i|self.at(i)).filter(|p|p[2]<=top) {
            let c=[0,1].map(|j|(((p[j]-lo[j])/(hi[j]-lo[j]).max(1e-9)*GRID as f32) as usize).min(GRID-1));
            let e=&mut low[c[1]*GRID+c[0]];
            if e.is_none_or(|o|p[2]<o[2]) {*e=Some(p);}
        }
        low.into_iter().flatten().collect()
    }
    /// The underside of the middle of a batch, local: the median height seen from below. None: a crown on a stem, or nothing there.
    fn heart(&self,k:usize,b:&[[f32;3];2])->Option<[f32;3]> {
        let list=self.list(k);
        let mut mid=[0f64;2];
        for p in list.iter().map(|&i|self.at(i)) {for j in 0..2 {mid[j]+=f64::from(p[j]);}}
        let mid=mid.map(|x|(x/list.len().max(1) as f64) as f32);
        let half=HEART.0*0.5*(b[1][0]-b[0][0]).max(b[1][1]-b[0][1]);
        let n=HEART.1;
        let at=|c:usize,j:usize|mid[j]+((c as f32+0.5)*2./n as f32-1.)*half;
        let mut low=vec![f32::MAX;n*n];
        for f in list.chunks_exact(3) {
            let f=[0,1,2].map(|v|self.at(f[v]));
            let off=|j:usize|f.iter().all(|p|p[j]<mid[j]-half) || f.iter().all(|p|p[j]>mid[j]+half);
            if off(0) || off(1) {continue;}
            for (c,l) in low.iter_mut().enumerate() {
                if let Some(z)=super::plate::over(&f,[at(c%n,0),at(c/n,1)]) {*l=l.min(z);}
            }
        }
        low.retain(|z|*z<f32::MAX);
        low.sort_unstable_by(f32::total_cmp);
        let z=*low.get(low.len()/2).filter(|_|low.len()*2>=n*n)?;
        (z-b[0][2]<=BODY*(b[1][2]-b[0][2])).then_some([mid[0],mid[1],z])
    }
}
fn place(m:&[f32;24],p:[f32;3])->[f32;3] {std::array::from_fn(|r|m[4*r]*p[0]+m[4*r+1]*p[1]+m[4*r+2]*p[2]+m[4*r+3])}
/// The up part of a triangle's normal, both windings.
fn up(t:&[[f32;3];3])->f32 {
    let e=|k:usize|->[f32;3]{std::array::from_fn(|j|t[k][j]-t[0][j])};
    let (a,b)=(e(1),e(2));
    let n=[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]];
    (n[2]/(n[0]*n[0]+n[1]*n[1]+n[2]*n[2]).sqrt().max(1e-20)).abs()
}
fn cell(x:f32)->i32 {(x/CELL).floor() as i32}
/// Coarse cells for the question whether a body can be ground at all.
const WIDE:i32=16;
fn reach(high:f32)->f32 {(high*REACH.0).clamp(REACH.1,REACH.2)}
/// How far a plant goes down for the distances of its foot's points (sorted, None = no ground) and its height.
fn lower(gap:Option<[f32;2]>,high:f32)->f32 {
    let Some([near,far])=gap else{return 0.};
    let d=far.clamp(0.,near.max(0.)+SLOPE*high);
    if d>=SEEN {d} else {0.}
}
/// The same for its middle.
fn sink(heart:Option<f32>,high:f32)->f32 {heart.filter(|d|*d>=SEEN).map_or(0.,|d|d.min(BODY*high))}

/// A plant grows out of the ground: its lowest point stands this share of its height under it (RAC_TUNE plant_deep), where the ground is no
/// slope. One that stands deeper already stays.
fn root(gap:Option<[f32;2]>,flat:f32,high:f32,deep:f32)->f32 {
    let Some([near,_])=gap.filter(|_|flat>=UPRIGHT) else{return 0.};
    let d=(near+(deep*high).min(DEEP)).min(BODY*high);
    if d>=SEEN {d} else {0.}
}

impl Packet {
    /// Every plant that is drawn: the bodies of the plant layers and what stands in for them.
    fn plants(&self)->HashMap<usize,(&str,usize,usize)> {
        let mut out=HashMap::new();
        for (name,m) in self.layers.iter().filter(|l|l.0.ends_with("/plants")) {
            for (k,&id) in m {
                let shown=self.replaced.get(&id).copied().unwrap_or(id);
                out.entry(shown).or_insert((name.as_str(),k.1,k.2));
            }
        }
        out.retain(|&id,_|self.rows.get(id).is_some_and(|m|m[23]>=0.));
        out
    }
    /// Where every plant's foot is over the ground, and how far it has to go down.
    pub(in crate::viewer) fn feet(&self,data:&scene_winner::Data)->Vec<Foot> {
        let Some(t)=Tables::new(data) else{return Vec::new()};
        let names=self.plants();
        let mut ids:Vec<usize>=names.keys().copied().collect();
        ids.sort_unstable();
        let mut feet:HashMap<usize,(Vec<[f32;3]>,Option<[f32;3]>)>=HashMap::new();
        let (mut plants,mut points,mut asked)=(Vec::new(),Vec::<[f32;3]>::new(),HashMap::<[i32;2],Vec<u32>>::new());
        for id in ids {
            let m=&self.rows[id];
            let k=m[15] as usize;
            let Some(b)=self.boxes.get(k).filter(|b|(0..3).all(|j|b[0][j]<=b[1][j])) else{continue};
            let long=(m[2]*m[2]+m[6]*m[6]+m[10]*m[10]).sqrt();
            let mut p=Plant{id,first:points.len(),count:0,heart:None,high:(b[1][2]-b[0][2])*long,up:m[10]/long.max(1e-9),low:f32::MAX};
            let (foot,heart)=&*feet.entry(k).or_insert_with(||(t.foot(k,b),t.heart(k,b)));
            for q in foot.iter().map(|&q|place(m,q)) {
                p.low=p.low.min(q[2]);
                asked.entry([cell(q[0]),cell(q[1])]).or_default().push(points.len() as u32);
                points.push(q);
            }
            p.count=points.len()-p.first;
            if let Some(q)=heart.map(|q|place(m,q)) {
                p.heart=Some(points.len());
                asked.entry([cell(q[0]),cell(q[1])]).or_default().push(points.len() as u32);
                points.push(q);
            }
            plants.push(p);
        }
        let near:HashSet<[i32;2]>=asked.keys().map(|c|c.map(|x|x.div_euclid(WIDE))).collect();
        let limit:Vec<[f32;2]>={
            let mut l=vec![[0.;2];points.len()];
            for p in &plants {let r=reach(p.high);for i in (p.first..p.first+p.count).chain(p.heart) {l[i]=[points[i][2]-r,points[i][2]+r];}}
            l
        };
        // The height of the ground under each point as its distance, the smallest above and below: bits of a float >= 0 keep their order.
        let under:Vec<[AtomicU32;2]>=(0..points.len()).map(|_|[AtomicU32::new(u32::MAX),AtomicU32::new(u32::MAX)]).collect();
        let slope:Vec<AtomicU32>=(0..points.len()).map(|_|AtomicU32::new(0)).collect();
        let soft:HashSet<usize>=self.layers.iter().filter(|l|l.0.ends_with("/moss")).flat_map(|l|l.1.values()).flat_map(|id|[*id,self.replaced.get(id).copied().unwrap_or(*id)]).collect();
        let ground=|id:usize| {
            let m=&self.rows[id];
            if m[23]!=0. || self.replaced.contains_key(&id) || names.contains_key(&id) || soft.contains(&id) {return;}
            if self.batches.get(m[15] as usize).is_none_or(|s|!s.solid) {return;}
            let c=|j:usize|[cell(m[12+j]-m[16+j]).div_euclid(WIDE),cell(m[12+j]+m[16+j]).div_euclid(WIDE)];
            let (x,y)=(c(0),c(1));
            if i64::from(x[1]-x[0])*i64::from(y[1]-y[0])<4096 && !(x[0]..=x[1]).any(|x|(y[0]..=y[1]).any(|y|near.contains(&[x,y]))) {return;}
            let b=t.batches[m[15] as usize];
            for f in t.ix.get(b[0] as usize..(b[0]+b[1]) as usize).unwrap_or(&[]).chunks_exact(3) {
                let f=[0,1,2].map(|k|place(m,t.at(f[k])));
                let span=|j:usize|f.iter().fold((f32::MAX,f32::MIN),|r,v|(r.0.min(v[j]),r.1.max(v[j])));
                let (x,y,z)=(span(0),span(1),span(2));
                if !(x.1-x.0<200. && y.1-y.0<200.) || x.0==x.1 || y.0==y.1 {continue;}
                for cx in cell(x.0)..=cell(x.1) {
                    for cy in cell(y.0)..=cell(y.1) {
                        let Some(list)=asked.get(&[cx,cy]) else{continue};
                        for &i in list {
                            let i=i as usize;
                            if z.1<limit[i][0] || z.0>limit[i][1] {continue;}
                            let Some(h)=super::plate::over(&f,[points[i][0],points[i][1]]) else{continue};
                            let n=up(&f);
                            if n<FLOOR {continue;}
                            let d=points[i][2]-h;
                            if under[i][usize::from(d<0.)].fetch_min(d.abs().to_bits(),Relaxed)>d.abs().to_bits() {slope[i].store(n.to_bits(),Relaxed);}
                        }
                    }
                }
            }
        };
        let next=AtomicUsize::new(0);
        std::thread::scope(|s|for _ in 0..crate::solid::hands() {
            s.spawn(||loop {
                let from=next.fetch_add(16,Relaxed);
                if from>=self.rows.len() {break;}
                (from..(from+16).min(self.rows.len())).for_each(&ground);
            });
        });
        let read=|a:&AtomicU32|{let b=a.load(Relaxed);(b!=u32::MAX).then(||f32::from_bits(b))};
        plants.into_iter().map(|p|{
            let r=reach(p.high);
            // Ground over a point: it is in the ground. Unless some lies closer under it (the top of a root under a stone's edge).
            let over=|i:usize|match [read(&under[i][0]),read(&under[i][1])] {
                [Some(d),Some(u)]=>Some(if u<d {-u} else {d}),
                [Some(d),None]=>Some(d),
                [None,Some(u)]=>Some(-u),
                _=>None,
            }.filter(|d|d.abs()<=r);
            let mut gaps:Vec<f32>=(p.first..p.first+p.count).filter_map(over).collect();
            let heart=p.heart.and_then(over);
            gaps.sort_unstable_by(f32::total_cmp);
            let gap=(p.count>0 && gaps.len()*2>=p.count).then(||[gaps[0],gaps[(gaps.len()-1)*9/10]]);
            let flat=(p.first..p.first+p.count).filter(|&i|read(&under[i][0]).is_some() || read(&under[i][1]).is_some()).map(|i|f32::from_bits(slope[i].load(Relaxed))).fold(f32::MAX,f32::min);
            let (name,mesh,piece)=names[&p.id];
            let m=&self.rows[p.id];
            Foot{id:p.id,asset:name.to_owned(),mesh,piece,at:[m[3],m[7],m[11]],high:p.high,up:p.up,low:p.low,gap,heart,flat,down:if p.up>=UPRIGHT {lower(gap,p.high).max(sink(heart,p.high))} else {0.}}
        }).collect()
    }
    /// Before the packet goes to the card, after the walls were made from it.
    pub(in crate::viewer) fn set_down(&mut self,data:&mut scene_winner::Data) {
        if crate::devtune::f32("plant_foot",0.)<0.5 {return;}
        let began=std::time::Instant::now();
        let mut feet=self.feet(data);
        let deep=crate::devtune::f32("plant_deep",0.2).clamp(0.,BODY);
        if deep>0. {for f in feet.iter_mut().filter(|f|f.up>=UPRIGHT) {f.down=f.down.max(root(f.gap,f.flat,f.high,deep));}}
        let Some(items)=data.get_mut("instances") else{return};
        let (mut n,mut most,mut sum)=(0usize,0f32,0f32);
        for f in feet.iter().filter(|f|f.down>0.) {
            let Some(row)=items.get_mut(f.id*96..f.id*96+96) else{continue};
            let m=&mut self.rows[f.id];
            for k in [11,14] {
                m[k]-=f.down;
                row[4*k..4*k+4].copy_from_slice(&m[k].to_le_bytes());
            }
            n+=1;most=most.max(f.down);sum+=f.down;
        }
        let count=|k:&dyn Fn(&Foot)->bool|feet.iter().filter(|f|k(f)).count();
        eprintln!("winner: plants: {} upright, {} with ground at the foot, {} with a middle over ground, {} of them free",count(&|f|f.up>=UPRIGHT),count(&|f|f.gap.is_some()),count(&|f|f.heart.is_some()),count(&|f|f.heart.is_some_and(|d|d>=SEEN)));
        eprintln!("winner: {n} of {} plants set down to the ground, {:.2} m in the mean, {most:.2} m at most, {:.0} ms",feet.len(),sum/n.max(1) as f32,began.elapsed().as_secs_f32()*1e3);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn down_to_the_ground_and_never_up() {
        assert_eq!(lower(None,2.),0.);
        assert_eq!(lower(Some([-0.3,-0.1]),2.),0.);
        assert_eq!(lower(Some([0.3,0.3]),2.),0.3);
        // On a slope: all of it, but a fifth of the height past the first touch at most.
        assert!((lower(Some([0.,0.2]),2.)-0.2).abs()<1e-6);
        assert!((lower(Some([0.1,1.]),2.)-0.5).abs()<1e-6);
        assert_eq!([sink(None,2.),sink(Some(-0.2),2.),sink(Some(0.3),2.),sink(Some(1.1),2.)],[0.,0.,0.3,0.8]);
    }
    #[test]
    fn rooted_in_flat_ground_only() {
        assert_eq!([root(None,1.,2.,0.1),root(Some([0.,0.]),0.5,2.,0.1),root(Some([-0.3,0.]),1.,2.,0.1)],[0.;3]);
        assert!((root(Some([0.1,0.2]),1.,2.,0.1)-0.3).abs()<1e-6);
    }
    /// A ball on four thin twigs, and a crown on a stem.
    #[test]
    fn the_middle_is_the_body_and_not_a_crown() {
        let (mut v,mut ix)=(Vec::<[f32;8]>::new(),Vec::<u32>::new());
        let mut face=|p:[[f32;3];3]|for q in p {ix.push(v.len() as u32);v.push([q[0],q[1],q[2],0.,0.,0.,0.,0.]);};
        let mut sheet=|r:f32,z:f32|{face([[-r,-r,z],[r,-r,z],[r,r,z]]);face([[-r,-r,z],[r,r,z],[-r,r,z]]);};
        sheet(0.4,0.3);
        sheet(1.,1.);
        for (x,y) in [(1.,1.),(-1.,1.),(1.,-1.),(-1.,-1.)] {face([[x,y,0.],[x,y,0.4],[0.9*x,y,0.4]]);}
        let batches=[[0u32,ix.len() as u32,0,0]];
        let t=Tables{v:&v,ix:&ix,batches:&batches};
        let h=t.heart(0,&[[-1.,-1.,0.],[1.,1.,1.]]).unwrap();
        assert!((h[2]-0.3).abs()<1e-6);
        assert!(t.heart(0,&[[-1.,-1.,-1.],[1.,1.,1.]]).is_none());
    }
}
