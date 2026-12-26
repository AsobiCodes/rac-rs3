//! Bare earth on a lawn (a trodden path, a patch without grass) is a flat picture with a soft edge that the game lays on its lawn. Our lawns
//! wear a carpet of moss, and that went on under the picture: seen flat over the ground its waves came out through it as long green strips.
//! Here the carpet ends where such a picture covers the ground: its points get the distance 0 to the carpet's end there and more of it towards
//! the picture's soft edge, so that the rim is ragged like that of the lawn itself (visibility.wgsl `leafBed`). A picture that is green at the
//! place takes nothing away. The small tufts that are strewn over the lawn stay away from it too. Holds for every map. RAC_TUNE bare_earth=0: as it was; plate_log=1 names every such picture.
use super::V;
use super::carpet::{CARPET,Read,place};
use scene_winner::Data;
use std::collections::HashMap;

/// Side of a cell of the search (metres), and how far over or under the picture the carpet may lie.
const CELL:f32=1.;
const NEAR:f32=0.08;
/// How much of the ground a picture has to cover for the first leaves to go, and for the last.
const FIRST:f32=0.15;
const LAST:f32=0.55;
/// Least half width of a picture (metres).
const WIDE:f32=0.7;
/// A tuft: half its size at most (metres), how often its body lies on the map at least, and how much earth under its foot takes it away.
const TUFT:f32=0.3;
const OFTEN:u32=100;
const UNDER:f32=0.4;
const SIDE:[usize;3]=[128,512,1280];

fn cell(x:f32)->i32 {(x/CELL).floor() as i32}
fn smooth(a:f32,b:f32,x:f32)->f32 {let t=((x-a)/(b-a)).clamp(0.,1.);t*t*(3.-2.*t)}
fn four(b:&[u8],at:usize)->Option<f32> {Some(f32::from_le_bytes(b.get(at..at+4)?.try_into().ok()?))}
/// A page's picture at the size of about 128 points a side.
struct Page<'a> {side:usize,rgba:&'a [u8]}
fn page(g:&Data,n:usize)->Option<Page<'_>> {
    let row=g.get("pages")?.get(32*n..32*n+32)?;
    let (bank,layer)=(four(row,0)? as usize,four(row,4)? as usize);
    let full=*SIDE.get(bank)?;
    let all:usize=(0..8).map(|l|(full>>l)*(full>>l)*4).sum();
    let (mut side,mut from)=(full,layer*all);
    while side>160 {from+=side*side*4;side/=2;}
    Some(Page{side,rgba:g.get(&format!("bank{bank}"))?.get(from..from+side*side*4)?})
}
impl Page<'_> {
    /// Mean of 3 x 3 points: colour and how much is covered, 0 to 1.
    fn at(&self,u:f32,v:f32)->[f32;4] {
        let n=self.side as i64;
        let (x,y)=((u*n as f32).floor() as i64,(v*n as f32).floor() as i64);
        let mut sum=[0f32;4];
        for j in -1..=1 {for i in -1..=1 {
            let k=4*((y+j).rem_euclid(n)*n+(x+i).rem_euclid(n)) as usize;
            let a=f32::from(self.rgba[k+3])/255.;
            for c in 0..3 {sum[c]+=f32::from(self.rgba[k+c])*a;}
            sum[3]+=a;
        }}
        let a=sum[3].max(1e-6);
        [sum[0]/a,sum[1]/a,sum[2]/a,sum[3]/9.]
    }
}
/// A face of a picture on the ground: its corners, their place in the picture and their colour.
struct Face {p:[V;3],uv:[[f32;2];3],ink:[V;3],page:usize,row:usize}
fn weights(t:&[V;3],x:f32,y:f32)->Option<V> {
    let side=|a:&V,b:&V|(b[0]-a[0])*(y-a[1])-(b[1]-a[1])*(x-a[0]);
    let s=[side(&t[1],&t[2]),side(&t[2],&t[0]),side(&t[0],&t[1])];
    if !(s.iter().all(|&x|x>=0.) || s.iter().all(|&x|x<=0.)) {return None;}
    let sum=s[0]+s[1]+s[2];
    (sum.abs()>1e-6).then(||s.map(|x|x/sum))
}
impl Face {
    /// How much bare earth lies over the place, 0 to 1.
    fn earth(&self,picture:&Page,p:&V)->Option<f32> {
        let w=weights(&self.p,p[0],p[1])?;
        let mix=|f:&dyn Fn(usize)->f32|(0..3).map(|k|w[k]*f(k)).sum::<f32>();
        if (mix(&|k|self.p[k][2])-p[2]).abs()>NEAR {return None;}
        let c=picture.at(mix(&|k|self.uv[k][0]),mix(&|k|self.uv[k][1]));
        let ink:V=std::array::from_fn(|i|mix(&|k|self.ink[k][i]).max(1.));
        let green=c[1]*ink[1]/(c[0]*ink[0]).max(1.);
        Some(c[3]*(1.-smooth(1.04,1.2,green)))
    }
}
/// The flat pictures of the packet with holes or a soft edge.
fn plates(r:&Read)->Vec<Face> {
    let mut out=Vec::new();
    for (row,m) in r.rows.iter().enumerate().filter(|(_,m)|m[23]>=0. && m[16]>=WIDE && m[17]>=WIDE) {
        let k=m[15] as usize;
        let ix=r.points(k,false);
        if ix.is_empty() || r.carpet(k) {continue;}
        let flat:Vec<_>=ix.chunks_exact(3).filter_map(|t|Some((t,r.face(m,t)?))).collect();
        // Leaves of a plant that happen to lie are no picture on the ground.
        if flat.len()*3*10<ix.len()*9 {continue;}
        out.extend(flat.into_iter().filter_map(|(t,p)|{
            let c=[0,1,2].map(|n|r.v.get(t[n] as usize));
            let c=[c[0]?,c[1]?,c[2]?];
            Some(Face{p,uv:c.map(|c|[c[4],c[5]]),ink:c.map(|c|{let b=c[6].to_le_bytes();[b[0],b[1],b[2]].map(f32::from)}),page:c[0][3] as usize,row})
        }));
    }
    out
}
struct Found {points:Vec<(u32,u8)>,tufts:Vec<usize>,faces:usize}
fn look(g:&Data,log:bool)->Option<Found> {
    let r=Read::new(g)?;
    let carpet:Vec<bool>=(0..r.batches.len()).map(|k|r.carpet(k)).collect();
    if !carpet.contains(&true) {return None;}
    let faces=plates(&r);
    let mut at:HashMap<[i32;2],Vec<u32>>=HashMap::new();
    let mut pages:HashMap<usize,Option<Page>>=HashMap::new();
    for (n,f) in faces.iter().enumerate() {
        pages.entry(f.page).or_insert_with(||page(g,f.page));
        let span=|k:usize|{let (a,b)=f.p.iter().fold((f32::MAX,f32::MIN),|s,p|(s.0.min(p[k]),s.1.max(p[k])));cell(a)..=cell(b)};
        for x in span(0) {for y in span(1) {at.entry([x,y]).or_default().push(n as u32);}}
    }
    if at.is_empty() {return None;}
    let mut placed=vec![0u32;carpet.len()];
    let rows:Vec<_>=r.rows.iter().filter(|m|m[23]>=0. && r.forms(m).any(|k|carpet.get(k)==Some(&true))).collect();
    for m in &rows {for k in r.forms(m) {if let Some(n)=placed.get_mut(k) {*n+=1;}}}
    let (mut out,mut by)=(Vec::new(),HashMap::<usize,[usize;2]>::new());
    let most=|p:&V,mut each:Option<&mut HashMap<usize,[usize;2]>>|{
        let mut most=0f32;
        for &n in at.get(&[cell(p[0]),cell(p[1])]).into_iter().flatten() {
            let f=&faces[n as usize];
            let Some(e)=pages.get(&f.page).and_then(|x|x.as_ref()).and_then(|x|f.earth(x,p)) else{continue};
            if let Some(by)=&mut each {let s=by.entry(f.row).or_default();s[0]+=1;s[1]+=usize::from(e>LAST);}
            most=most.max(e);
        }
        most
    };
    let mut often:HashMap<u32,u32>=HashMap::new();
    for m in &r.rows {*often.entry(m[15] as u32).or_default()+=1;}
    let tufts=r.rows.iter().enumerate().filter(|(_,m)|m[23]>=0. && m[16..19].iter().all(|&h|h<=TUFT) && often.get(&(m[15] as u32)).is_some_and(|&n|n>=OFTEN))
        .filter(|(_,m)|most(&[m[12],m[13],m[14]-m[18]],None)>UNDER).map(|x|x.0).collect();
    for m in rows {
        // A piece that lies at several places has one rim for all of them.
        for k in r.forms(m).filter(|&k|carpet.get(k)==Some(&true) && placed[k]==1) {
            let mut own=r.points(k,false).to_vec();
            own.sort_unstable();own.dedup();
            for i in own {
                let Some(c)=r.v.get(i as usize).filter(|c|c[7].to_le_bytes()[3]==CARPET) else{continue};
                let p=place(m,c);
                let most=most(&p,log.then_some(&mut by));
                let old=c[6].to_le_bytes()[3];
                let new=(f32::from(old)*(1.-smooth(FIRST,LAST,most))) as u8;
                if new<old {out.push((i,new));}
            }
        }
    }
    if log {for (row,[n,bare]) in &by {let m=&r.rows[*row];eprintln!("EARTH placement {row} (batch {}) at {:.1?}: over {n} points of the carpet, {bare} of them go",m[15],&m[12..15]);}}
    Some(Found{points:out,tufts,faces:faces.len()})
}
/// Before the pictures are lifted over what is left of the carpet (`carpet.rs`).
pub(super) fn clear(g:&mut Data) {
    if crate::devtune::f32("bare_earth",1.)<0.5 {return;}
    let began=std::time::Instant::now();
    let Some(f)=look(g,crate::devtune::f32("plate_log",0.)>0.5) else{return};
    let Some(v)=g.get_mut("vertices") else{return};
    for (i,a) in &f.points {if let Some(b)=v.get_mut(*i as usize*32+27) {*b=*a;}}
    // Below 0 = not drawn, for the card and for all that reads the bodies after this.
    if let Some(v)=g.get_mut("instances") {for &i in &f.tufts {if let Some(b)=v.get_mut(i*96+92..i*96+96) {b.copy_from_slice(&(-1f32).to_le_bytes());}}}
    eprintln!("winner: bare earth on the lawns: {} faces of flat pictures, {} points of the moss carpet end there, {} tufts gone, {:.2} s",f.faces,f.points.len(),f.tufts.len(),began.elapsed().as_secs_f32());
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A page of one colour, the left half covered.
    fn half(c:[u8;3])->Vec<u8> {(0..16).flat_map(|k|[c[0],c[1],c[2],if k%4<2 {255} else {0}]).collect()}
    #[test]
    fn only_earth_takes_the_carpet_away() {
        let p=[[0.,0.,0.],[8.,0.,0.],[0.,8.,0.]];
        let f=Face{uv:[[0.,0.],[1.,0.],[0.,1.]],p,ink:[[128.;3];3],page:0,row:0};
        let brown=half([60,55,35]);
        let green=half([50,70,30]);
        let at=|b:&[u8],p:V|f.earth(&Page{side:4,rgba:b},&p);
        assert!(at(&brown,[1.1,1.,0.01]).unwrap()>LAST);
        assert_eq!(at(&green,[1.1,1.,0.01]),Some(0.));
        assert_eq!(at(&brown,[1.1,1.,0.3]),None);
        assert_eq!(at(&brown,[7.,7.,0.]),None);
    }
}
