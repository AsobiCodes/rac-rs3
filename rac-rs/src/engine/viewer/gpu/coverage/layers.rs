//! Two materials of one body on one plane (a wall and the dark lines on it): the pictures of the body lie some tenths of a millimetre before
//! or behind each other, another way at every corner, so with each shake of the picture another part of the lines came through. The game
//! draws such parts one after the other and the later one simply lies on top. Here the part that covers little of the other one is taken as
//! the one that lies on it and is lifted clear of it when the map is read. Holds for every body of every map.
//! RAC_TUNE lit_front=1: parts of the same size too (a lamp and its frame): the lit one lies on top (`lit.rs`), also between two bodies.
use std::collections::{BTreeMap,HashMap};
use std::sync::atomic::{AtomicUsize,Ordering::Relaxed};
mod lit;mod carpet;mod bare;mod lawn_rim;
type V=[f32;3];
fn sub(a:V,b:V)->V {std::array::from_fn(|i|a[i]-b[i])}
fn dot(a:V,b:V)->f32 {a[0]*b[0]+a[1]*b[1]+a[2]*b[2]}
fn cross(a:V,b:V)->V {[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
/// Metres: how far a lying part is put before the other, how near two parts fight, how deep a part of the lines may be sunk.
const CLEAR:f32=0.004;
const FIGHT:f32=0.004;
const SUNK:f32=0.03;
/// How far off the plane the rest of a lying part is looked for: a box let into the wall has its body behind the plane.
const BODY:f32=0.2;
const LIMIT:usize=60_000;

struct Face {p:[V;3],ix:[u32;3],page:u32,n:V,area:f32,lo:V,hi:V}
/// Places inside a triangle, for shares and distances.
fn places()->Vec<V> {
    let n=5;
    (0..n).flat_map(|i|(0..n-i).map(move |j|{let (a,b)=((i as f32+1./3.)/n as f32,(j as f32+1./3.)/n as f32);[a,b,1.-a-b]})).collect()
}
impl Face {
    fn read(v:&[[f32;8]],t:&[u32])->Option<Self> {
        let ix=[t[0],t[1],t[2]];
        let c=[v.get(ix[0] as usize)?,v.get(ix[1] as usize)?,v.get(ix[2] as usize)?];
        let p=c.map(|c|[c[0],c[1],c[2]]);
        let n=cross(sub(p[1],p[0]),sub(p[2],p[0]));
        let len=dot(n,n).sqrt();
        if !(len>1e-12) {return None;}
        // The side the body's own normals look to.
        let own:V=std::array::from_fn(|j|c.iter().map(|c|f32::from(c[7].to_le_bytes()[j] as i8)).sum());
        let s=if dot(n,own)<0. {-1./len} else {1./len};
        Some(Self{p,ix,page:c[0][3] as u32,n:n.map(|x|x*s),area:len*0.5,
            lo:std::array::from_fn(|i|p[0][i].min(p[1][i]).min(p[2][i])),hi:std::array::from_fn(|i|p[0][i].max(p[1][i]).max(p[2][i]))})
    }
    /// How far a point lies before this face, if it lies over it.
    fn over(&self,q:V)->Option<f32> {
        let s=dot(sub(q,self.p[0]),self.n);
        let q:V=std::array::from_fn(|i|q[i]-s*self.n[i]);
        let side:[f32;3]=std::array::from_fn(|k|dot(cross(sub(self.p[(k+1)%3],self.p[k]),sub(q,self.p[k])),self.n));
        (side.iter().all(|&x|x>=0.) || side.iter().all(|&x|x<=0.)).then_some(s)
    }
}
/// What one face finds of another material under it.
struct Meet {face:usize,share:f32,low:f32,high:f32,under:usize,fights:bool,out:V}
#[derive(Default)]
struct Pair {meets:Vec<Meet>,area:f32,covered:f32}
struct Lift {batch:usize,note:String,moves:Vec<(u32,V)>,/** Faces of raised parts that stay before their body. */raised:usize}

/// Faces along the longest side of their body, with their boxes beside each other in memory.
struct Row {axis:usize,side:usize,from:f32,wide:f32,at:Vec<(V,V,u32,usize)>}
impl Row {
    fn new(f:&[Face])->Self {
        let mut at:Vec<_>=f.iter().enumerate().map(|(i,f)|(f.lo,f.hi,f.page,i)).collect();
        let long:V=std::array::from_fn(|i|at.iter().map(|x|x.1[i]).fold(f32::NEG_INFINITY,f32::max)-at.iter().map(|x|x.0[i]).fold(f32::INFINITY,f32::min));
        let axis=(0..3).max_by(|&a,&b|long[a].total_cmp(&long[b])).unwrap_or(0);
        at.sort_by(|a,b|a.0[axis].total_cmp(&b.0[axis]));
        let side=(0..3).filter(|&a|a!=axis).max_by(|&a,&b|long[a].total_cmp(&long[b])).unwrap_or(1);
        let from=at.iter().map(|x|x.0[side]).fold(f32::INFINITY,f32::min);
        let n=(at.len() as f32/40.).sqrt().clamp(1.,64.);
        Self{axis,side,from,wide:(long[side]/n).max(1e-9),at}
    }
    fn strip(&self,x:f32)->usize {((x-self.from)/self.wide).clamp(0.,64.) as usize}
    /// Every two faces of different pages whose boxes come nearer than `gap`.
    fn near(&self,gap:f32,mut look:impl FnMut(usize,usize)) {
        let mut strips:Vec<Vec<&(V,V,u32,usize)>>=vec![Vec::new();65];
        for a in &self.at {for list in &mut strips[self.strip(a.0[self.side]-gap)..=self.strip(a.1[self.side]+gap)] {list.push(a);}}
        for (n,list) in strips.iter().enumerate() {for (k,a) in list.iter().enumerate() {
            let end=a.1[self.axis]+gap;
            for b in &list[k+1..] {
                if b.0[self.axis]>end {break;}
                // Each pair once: in the strip where the later of the two begins.
                if self.strip(a.0[self.side].max(b.0[self.side]))!=n {continue;}
                if a.2!=b.2 && (0..3).all(|i|a.0[i]<=b.1[i]+gap && a.1[i]>=b.0[i]-gap) {look(a.3,b.3);}
            }
        }}
    }
}
/// Does the face come nearer to the plane of the other one than `gap`?
fn level(t:&Face,u:&Face,gap:f32)->bool {
    if dot(t.n,u.n).abs()<0.985 {return false;}
    let s=t.p.map(|q|dot(sub(q,u.p[0]),u.n));
    s.iter().any(|&x|x<=gap) && s.iter().any(|&x|x>=-gap)
}
/// `raised`: a part that stands out of the wall (a button, a screen, a lamp) and looks the way the wall looks stays before it.
fn body(k:usize,v:&[[f32;8]],ix:&[u32],scale:f32,glow:Option<&lit::Glow>,raised:bool)->Lift {
    let mut out=Lift{batch:k,note:String::new(),moves:Vec::new(),raised:0};
    // Most bodies have one page: nothing can lie on another part.
    let page=|t:&[u32]|v.get(t[0] as usize).map(|c|c[3] as u32);
    let one=ix.get(..3).and_then(page);
    if ix.chunks_exact(3).all(|t|page(t)==one) {return out;}
    let f:Vec<Face>=ix.chunks_exact(3).filter_map(|t|Face::read(v,t)).collect();
    let row=Row::new(&f);
    let (sunk,fight,clear,reach)=(SUNK/scale,FIGHT/scale,CLEAR/scale,BODY/scale);
    let spots=places();
    let spot=|t:&Face,w:&V|->V {std::array::from_fn(|i|(0..3).map(|k|w[k]*t.p[k][i]).sum())};
    let mut pairs:BTreeMap<(u32,u32),Pair>=BTreeMap::new();
    row.near(sunk,|a,b| {
        for (a,b) in [(a,b),(b,a)] {
            let (t,u)=(&f[a],&f[b]);
            if !level(t,u,sunk) {continue;}
            let (mut n,mut low,mut high,mut fights)=(0,f32::INFINITY,f32::NEG_INFINITY,false);
            for w in &spots {
                let Some(s)=u.over(spot(t,w)) else{continue};
                if s.abs()>sunk {continue;}
                n+=1;low=low.min(s);high=high.max(s);fights|=s.abs()<fight;
            }
            if n>0 {pairs.entry((t.page,u.page)).or_default().meets.push(Meet{face:a,share:n as f32/spots.len() as f32,low,high,under:b,fights,out:u.n});}
        }
    });
    for e in pairs.values_mut() {
        let mut of:HashMap<usize,f32>=HashMap::new();
        for m in &e.meets {*of.entry(m.face).or_default()+=m.share;}
        for (i,s) in of {e.area+=f[i].area;e.covered+=f[i].area*s.min(1.);}
    }
    let lying=|p:u32,q:u32|->Option<(f32,f32,bool)> {
        let (e,r)=(pairs.get(&(p,q))?,pairs.get(&(q,p))?);
        if !e.meets.iter().any(|m|m.fights) {return None;}
        let (own,other)=(e.covered/e.area.max(1e-12),r.covered/r.area.max(1e-12));
        let small=|a:f32,b:f32|a>0.6 && b<0.5 && a>1.5*b;
        // Lines on a lamp stay on it: only where neither part is the small one do light and size decide.
        Some((own,other,small(own,other) || !small(other,own) && glow.is_some_and(|g|g.wins(p,q,own,other))))
    };
    let lie:Vec<(u32,u32)>=pairs.keys().copied().filter(|&(p,q)|lying(p,q).is_some_and(|x|x.2)).collect();
    // Per lying page and the face under it: on which side of that face the rest of the part is.
    let mut depth:HashMap<(u32,usize),f32>=HashMap::new();
    if !lie.is_empty() {
        let row=Row{axis:row.axis,side:row.side,from:row.from,wide:row.wide,at:row.at.iter().filter(|x|lie.iter().any(|l|l.0==x.2 || l.1==x.2)).copied().collect()};
        row.near(reach,|a,b| {
            for (a,b) in [(a,b),(b,a)] {
                let (t,u)=(&f[a],&f[b]);
                if !lie.contains(&(t.page,u.page)) || !level(t,u,reach) {continue;}
                let bulk:f32=spots.iter().filter_map(|w|u.over(spot(t,w))).filter(|s|s.abs()>=fight && s.abs()<=reach).sum();
                if bulk!=0. {*depth.entry((t.page,b)).or_insert(0f32)+=bulk*t.area/spots.len() as f32;}
            }
        });
    }
    let mut lift:HashMap<u32,(f32,V)>=HashMap::new();
    for (&(p,q),e) in &pairs {
        let Some((own,other,lies))=lying(p,q) else{continue};
        let n=e.meets.iter().filter(|m|m.fights).count();
        let mut far=0f32;
        if lies {
            for m in &e.meets {
                // Away from the rest of the part; the normals of the wall only where the part is a mere sheet.
                let front=depth.get(&(p,m.under)).is_some_and(|&x|x>0.);
                let stays=front && raised && dot(f[m.face].n,m.out)>0.;
                out.raised+=usize::from(stays);
                let (low,out)=if front && !stays {(-m.high,m.out.map(|x|-x))} else {(m.low,m.out)};
                // What a raised part has deep in the body stays there; only its faces on the plane itself come clear of it.
                if low>=clear || (stays && !m.fights) {continue;}
                let up=if stays {(clear-low).min(2.*clear)} else {clear-low};
                far=far.max(up*scale);
                for i in f[m.face].ix {
                    let old=lift.entry(i).or_insert((0.,out));
                    if up>old.0 {*old=(up,out);}
                }
            }
        }
        let area=|x:f32|x*scale*scale;
        out.note+=&format!(" [{p} on {q}: {n} of {} faces fight, {:.2} m2, covered {own:.2}, covers {other:.2}, lifted {lies} up to {:.1} mm]",e.meets.len(),area(e.area),far*1000.);
    }
    out.moves=lift.into_iter().map(|(i,(d,n))|(i,n.map(|x|x*d))).collect();
    out.moves.sort_unstable_by_key(|m|m.0);
    out
}
/// Moves a point of the packet.
fn shift(v:&mut [u8],i:u32,d:&V) {
    for (k,d) in d.iter().enumerate() {
        let at=i as usize*32+4*k;
        let Some(b)=v.get_mut(at..at+4) else{continue};
        let x=f32::from_le_bytes(b.try_into().unwrap())+d;
        b.copy_from_slice(&x.to_le_bytes());
    }
}
/// Before anything else reads the packet's bodies.
pub(in crate::viewer) fn order(data:&mut scene_winner::Data,room:&scene_winner::Data) {
    lawn_rim::join(data);
    bare::clear(data);
    carpet::clear(data);
    let (on,log)=(crate::devtune::f32("layer_order",1.)>0.5,crate::devtune::f32("layer_log",0.)>0.5);
    if !on && !log {return;}
    let began=std::time::Instant::now();
    let glow=(crate::devtune::f32("lit_front",0.)>0.5).then(||lit::Glow::read(data,room));
    let Some(done)=find(data,glow.as_ref()) else{return};
    let out=glow.as_ref().filter(|_|on).and_then(|g|lit::pairs(data,g,log)).unwrap_or_default();
    let Some(v)=data.get_mut("vertices") else{return};
    let (mut bodies,mut points)=(0,0);
    let lamps=Lift{batch:usize::MAX,note:String::new(),moves:out,raised:0};
    for l in done.iter().chain([&lamps]) {
        for (i,d) in l.moves.iter().filter(|_|on) {
            shift(v,*i,d);
        }
        bodies+=usize::from(!l.moves.is_empty());points+=l.moves.len();
        if log && !l.note.is_empty() {eprintln!("LAYERS batch {}:{}",l.batch,l.note);}
    }
    eprintln!("winner: parts that lie on another part of their body: {points} points of {bodies} bodies lifted, {} of them lamps in a wall of another body, {} faces of raised parts in {} bodies stay before them, {:.2} s",lamps.moves.len(),
        done.iter().map(|l|l.raised).sum::<usize>(),done.iter().filter(|l|l.raised>0).count(),began.elapsed().as_secs_f32());
}
fn find(data:&scene_winner::Data,glow:Option<&lit::Glow>)->Option<Vec<Lift>> {
    let v:&[[f32;8]]=bytemuck::try_cast_slice(data.get("vertices")?).ok()?;
    let ix:&[u32]=bytemuck::try_cast_slice(data.get("indices")?).ok()?;
    let batches:Vec<[u32;4]>=data.get("batches")?.chunks_exact(16).map(bytemuck::pod_read_unaligned).collect();
    let mut scale=vec![0f32;batches.len()];
    for row in data.get("instances")?.chunks_exact(96) {
        let r:[f32;24]=bytemuck::pod_read_unaligned(row);
        let s=(r[0]*r[0]+r[4]*r[4]+r[8]*r[8]).sqrt();
        let first=r[15] as usize;
        for x in scale.iter_mut().skip(first).take((r[22] as usize).max(1)) {*x=x.max(s);}
    }
    // Only the solid part: leaves lie over each other on purpose.
    let list:Vec<usize>=(0..batches.len()).filter(|&k|scale[k]>1e-6 && batches[k][1]>=6 && batches[k][1] as usize<=3*LIMIT).collect();
    let raised=crate::devtune::f32("layer_raised",1.)>0.5;
    let next=AtomicUsize::new(0);
    let threads=std::thread::available_parallelism().map_or(4,|n|n.get()/2).clamp(1,12);
    let mut done:Vec<Lift>=std::thread::scope(|s|{
        let jobs:Vec<_>=(0..threads).map(|_|s.spawn(||{
            let mut mine=Vec::new();
            while let Some(&k)=list.get(next.fetch_add(1,Relaxed)) {
                let b=batches[k];
                let Some(ix)=ix.get(b[0] as usize..(b[0]+b[1]) as usize) else{continue};
                let l=body(k,v,ix,scale[k],glow,raised);
                if !l.note.is_empty() {mine.push(l);}
            }
            mine
        })).collect();
        jobs.into_iter().flat_map(|j|j.join().unwrap_or_default()).collect()
    });
    done.sort_unstable_by_key(|l|l.batch);
    Some(done)
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A square of side 2 r at height z that looks up.
    fn square(v:&mut Vec<[f32;8]>,ix:&mut Vec<u32>,r:f32,z:f32,page:f32) {
        let n=v.len() as u32;
        for (x,y) in [(-r,-r),(r,-r),(r,r),(-r,r)] {v.push([x,y,z,page,0.,0.,0.,f32::from_le_bytes([0,0,127,0])]);}
        ix.extend([0,1,2,0,2,3].map(|i|n+i));
    }
    #[test]
    fn a_button_stays_before_its_desk() {
        let (mut v,mut ix)=(Vec::new(),Vec::new());
        square(&mut v,&mut ix,1.,0.,1.);
        square(&mut v,&mut ix,0.05,0.001,2.);
        square(&mut v,&mut ix,0.04,0.02,2.);
        let end=|raised:bool|{
            let l=body(0,&v,&ix,1.,None,raised);
            let mut z:Vec<f32>=v.iter().map(|p|p[2]).collect();
            for (i,d) in &l.moves {z[*i as usize]+=d[2];}
            (z[4],z[8])
        };
        let (foot,top)=end(true);
        assert!((foot-0.004).abs()<1e-5 && (top-0.02).abs()<1e-6);
        let (foot,top)=end(false);
        assert!(foot<0. && top<0.);
    }
}
