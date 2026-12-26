//! The floor of a body of scenery the game moves (a tram, a lift, a landed ship: `Gpu::move_tie`) against the floor the game lets one stand
//! on there (`Gpu::stand_tie`). Our model may have its floor a hand higher than that: then the feet sink into it.
use super::sources::Packet;
use std::collections::HashMap;

/// Cells along each side of an instance.
const N:usize=24;
/// Heights of all flat surfaces of one instance over the middles of its cells, at its place in the level file.
struct Field {lo:[f32;2],step:[f32;2],at:Vec<Vec<f32>>}
#[derive(Default)]
pub(super) struct Floors {of:HashMap<u32,Field>}
/// Height of a triangle over a point; None = the point is beside it or the triangle is no floor. Both windings.
pub(super) fn over(t:&[[f32;3];3],p:[f32;2])->Option<f32> {
    let [a,b,c]=t;
    let side=|a:&[f32;3],b:&[f32;3]|(b[0]-a[0])*(p[1]-a[1])-(b[1]-a[1])*(p[0]-a[0]);
    let s=[side(b,c),side(c,a),side(a,b)];
    if !(s.iter().all(|&x|x>=0.) || s.iter().all(|&x|x<=0.)) {return None;}
    let sum=s[0]+s[1]+s[2];
    if sum.abs()<1e-7 {return None;}
    let z=(s[0]*a[2]+s[1]*b[2]+s[2]*c[2])/sum;
    z.is_finite().then_some(z)
}
/// Up component of the unit normal, with the winding.
fn up(t:&[[f32;3];3])->f32 {
    let e=|k:usize|->[f32;3]{std::array::from_fn(|j|t[k][j]-t[0][j])};
    let (a,b)=(e(1),e(2));
    let n=[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]];
    n[2]/(n[0]*n[0]+n[1]*n[1]+n[2]*n[2]).sqrt().max(1e-20)
}
impl Field {
    fn new(m:&[f32;24])->Self {
        let step=[2.*m[16]/N as f32,2.*m[17]/N as f32];
        Self{lo:[m[12]-m[16],m[13]-m[17]],step,at:vec![Vec::new();N*N]}
    }
    fn mid(&self,i:usize)->[f32;2] {[self.lo[0]+((i%N) as f32+0.5)*self.step[0],self.lo[1]+((i/N) as f32+0.5)*self.step[1]]}
    fn add(&mut self,t:&[[f32;3];3]) {
        if up(t).abs()<0.95 {return;}
        let range=|j:usize|{
            let (l,h)=t.iter().fold((f32::MAX,f32::MIN),|r,v|(r.0.min(v[j]),r.1.max(v[j])));
            let f=|x:f32|((x-self.lo[j])/self.step[j]-0.5).clamp(-1.,N as f32);
            (f(l).ceil().max(0.) as usize,(f(h).floor()+1.).max(0.) as usize)
        };
        let ((x0,x1),(y0,y1))=(range(0),range(1));
        for y in y0..y1.min(N) {for x in x0..x1.min(N) {
            let i=y*N+x;
            if let Some(z)=over(t,self.mid(i)) && !self.at[i].iter().any(|o|(o-z).abs()<0.003) {self.at[i].push(z);}
        }}
    }
}
impl Floors {
    /// Read as plain slices and by several threads: it looks at every triangle of every larger placement (map 2: 50 s with a lookup by
    /// name per number, in one thread).
    pub(super) fn read(p:&Packet,data:&scene_winner::Data)->Self {
        let began=std::time::Instant::now();
        let get=|k:&str|data.get(k).map_or(&[][..],|b|&b[..]);
        let (Ok(v),Ok(ix),Ok(batches))=(bytemuck::try_cast_slice::<u8,[f32;8]>(get("vertices")),bytemuck::try_cast_slice::<u8,u32>(get("indices")),
            bytemuck::try_cast_slice::<u8,[u32;4]>(get("batches"))) else {return Self::default()};
        let ids:Vec<usize>=(0..p.rows.len()).filter(|id|{
            let m=&p.rows[*id];
            m[23]>=0. && !p.replaced.contains_key(id) && (1.5..60.).contains(&m[16]) && (1.5..60.).contains(&m[17])
        }).collect();
        let one=|id:usize|->Option<(u32,Field)> {
            let m=&p.rows[id];
            let [start,s,c,_]=batches.get(m[15] as usize)?.map(|x|x as usize);
            let mut f=Field::new(m);
            for t in ix.get(start..(start+s+c).min(ix.len()))?.chunks_exact(3) {
                f.add(&[0,1,2].map(|k|{
                    let v=v.get(t[k] as usize).copied().unwrap_or([f32::NAN;8]);
                    std::array::from_fn(|r|(0..3).map(|c|m[4*r+c]*v[c]).sum::<f32>()+m[4*r+3])
                }));
            }
            (f.at.iter().filter(|v|!v.is_empty()).count()>=N).then_some((id as u32,f))
        };
        let next=std::sync::atomic::AtomicUsize::new(0);
        let threads=std::thread::available_parallelism().map_or(4,|n|n.get()/2).clamp(1,12);
        let of=std::thread::scope(|s|{
            let jobs:Vec<_>=(0..threads).map(|_|s.spawn(||{
                let mut out=Vec::new();
                while let Some(&id)=ids.get(next.fetch_add(1,std::sync::atomic::Ordering::Relaxed)) {out.extend(one(id));}
                out
            })).collect();
            jobs.into_iter().flat_map(|j|j.join().unwrap_or_default()).collect::<HashMap<_,_>>()
        });
        eprintln!("winner: floors of {} of {} larger placements read in {:.2} s",of.len(),ids.len(),began.elapsed().as_secs_f32());
        Self{of}
    }
}
/// How far ours lies above the game's floor: the height difference most cells agree on (1 cm), and how many of the cells where the
/// two meet at all do (a ship's roof, which one can stand on too, is no place of its floor). In each cell the highest surface of ours within 40 cm of the game's counts, so the underside of a plate does not.
fn above(ours:&Field,game:&[[[f32;3];3]])->Option<(usize,usize,f32)> {
    let mut d=Vec::new();
    for (i,h) in ours.at.iter().enumerate() {
        let p=ours.mid(i);
        for g in game.iter().filter_map(|t|over(t,p)) {
            if let Some(o)=h.iter().copied().filter(|o|(o-g).abs()<0.4).max_by(f32::total_cmp) {d.push(o-g);}
        }
    }
    d.sort_unstable_by(f32::total_cmp);
    let mut best=(0,0.);
    let mut from=0;
    for to in 0..d.len() {
        while d[to]-d[from]>0.01 {from+=1;}
        if to-from+1>best.0 {best=(to-from+1,d[(from+to)/2]);}
    }
    (best.0>0).then_some((best.0,d.len(),best.1))
}
impl Packet {
    /// Once per moved body of a scene: (cells that agree, metres it goes down). `game` = the triangles one can stand on, at the file place.
    /// floor_low=0 in RAC_TUNE: as before.
    pub(super) fn sunk(&self,tie:usize,game:&[[[f32;3];3]],ids:&[u32])->Option<(usize,f32)> {
        if crate::devtune::f32("floor_low",1.)<=0. {return None;}
        let floor:Vec<[[f32;3];3]>=game.iter().filter(|t|up(t)>0.95).copied().collect();
        let (id,(n,all,d))=ids.iter().filter_map(|id|Some((id,above(self.floors.of.get(id)?,&floor)?))).max_by_key(|x|x.1.0)?;
        // A fifth of the whole body, and two fifths of what meets.
        let low=n*5>=N*N && n*5>=all*2 && (0.03..0.4).contains(&d);
        eprintln!("winner: tie {tie}, instance {id}: our floor {d:.3} m over the one of the game in {n} of {all} places that meet, goes down: {low}");
        low.then_some((n,d))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn sheet(z:f32)->[[[f32;3];3];2] {[[[0.,0.,z],[4.,0.,z],[4.,4.,z]],[[0.,0.,z],[4.,4.,z],[0.,4.,z]]]}
    #[test]
    fn floor_a_hand_too_high() {
        let mut m=[0f32;24];
        (m[12],m[13],m[16],m[17])=(2.,2.,2.,2.);
        let mut f=Field::new(&m);
        for t in sheet(1.2).iter().chain(&sheet(1.1)) {f.add(t);}
        let (n,all,d)=above(&f,&sheet(1.)).unwrap();
        assert!(n==all && (d-0.2).abs()<1e-4 && up(&sheet(1.)[0])>0.99);
    }
}
