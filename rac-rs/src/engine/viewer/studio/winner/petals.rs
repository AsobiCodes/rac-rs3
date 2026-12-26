//! Leaves and petals made as two skins with a hand of air between them look like rubber: thick rims, hard folds. `pages/petals.txt` beside
//! pieces.txt names such bodies; here their skins come together towards the rim, folds and corners are rounded, and the rim carries a
//! mark by which the light shines through it (`gain.a` .25 of a page of their own, blue of the corner's colour; light.wgsl). The picture
//! and its colours stay. RAC_TUNE petal_soft=0 leaves the bodies. A line: x y z hx hy hz (middle and half size of one body of the kind in
//! the level file; all that wear the same forms change with it), then thin (0.15 = rim's share of the thickness), rim (0.12 m), fold (rounds, 4), glow (1).
use super::backend::Data;
use std::{collections::{BinaryHeap,HashMap},path::Path};
type V=[f32;3];
fn sub(a:V,b:V)->V {std::array::from_fn(|i|a[i]-b[i])}
fn add(a:V,b:V,k:f32)->V {std::array::from_fn(|i|a[i]+b[i]*k)}
fn dot(a:V,b:V)->f32 {a[0]*b[0]+a[1]*b[1]+a[2]*b[2]}
fn cross(a:V,b:V)->V {[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
fn unit(a:V)->V {let l=dot(a,a).sqrt();if l>1e-12 {a.map(|v|v/l)} else {[0.;3]}}
fn smooth(a:f32,b:f32,x:f32)->f32 {let t=((x-a)/(b-a)).clamp(0.,1.);t*t*(3.-2.*t)}

#[derive(Clone,Copy)]
struct Wish {thin:f32,rim:f32,fold:usize,glow:f32}
/// How far apart the two skins of a petal may be, metres.
const SKINS:f32=0.03;
/// No point moves further than this when folds are rounded, metres.
const FAR:f32=0.04;

/// One form of the body, points of the same place taken as one. Lengths in metres.
struct Form {at:Vec<V>,of:Vec<u32>,tri:Vec<[u32;3]>}
struct Skin {partner:Vec<Option<u32>>,edge:Vec<bool>,near:Vec<Vec<u32>>,side:Vec<bool>}
impl Form {
    fn new(points:&[V],tri:&[[u32;3]])->Self {
        let mut seen:HashMap<[u32;3],u32>=HashMap::new();
        let mut at=Vec::new();
        let of:Vec<u32>=points.iter().map(|p|*seen.entry(p.map(|v|(v+0.).to_bits())).or_insert_with(||{at.push(*p);at.len() as u32-1})).collect();
        let tri=tri.iter().map(|t|t.map(|i|of[i as usize])).collect();
        Self{at,of,tri}
    }
    fn normal(&self,t:&[u32;3])->V {let [a,b,c]=t.map(|i|self.at[i as usize]);cross(sub(b,a),sub(c,a))}
    fn normals(&self,skip:&[bool])->Vec<V> {
        let mut n=vec![[0.;3];self.at.len()];
        for (t,_) in self.tri.iter().zip(skip).filter(|x|!x.1) {let f=self.normal(t);for &i in t {n[i as usize]=add(n[i as usize],f,1.);}}
        n.into_iter().map(unit).collect()
    }
    /// The point of the other skin behind every point; which faces close the rim between the skins; the rim itself.
    fn skins(&self)->Skin {
        let n=self.normals(&vec![false;self.tri.len()]);
        let cell=|p:V|p.map(|v|(v/SKINS).floor() as i32);
        let mut grid:HashMap<[i32;3],Vec<u32>>=HashMap::new();
        for (i,&p) in self.at.iter().enumerate() {grid.entry(cell(p)).or_default().push(i as u32);}
        let partner:Vec<Option<u32>>=self.at.iter().enumerate().map(|(i,&p)|{
            let c=cell(p);
            let mut best=(SKINS,None);
            for k in 0..27 {
                let Some(list)=grid.get(&[c[0]+k%3-1,c[1]+k/3%3-1,c[2]+k/9-1]) else {continue;};
                for &j in list {
                    let q=sub(self.at[j as usize],p);
                    let far=dot(q,q).sqrt();
                    if j as usize!=i && far<best.0 && far>1e-5 && dot(n[i],n[j as usize])< -0.3 && dot(q,n[i])< -0.3*far {best=(far,Some(j));}
                }
            }
            best.1
        }).collect();
        let side:Vec<bool>=self.tri.iter().map(|t|{
            let f=unit(self.normal(t));
            let off:Vec<f32>=t.iter().filter_map(|&i|partner[i as usize].map(|j|dot(unit(sub(self.at[j as usize],self.at[i as usize])),f).abs())).collect();
            off.len()==3 && off.iter().sum::<f32>()<1.2
        }).collect();
        let mut count:HashMap<(u32,u32),u32>=HashMap::new();
        for (t,_) in self.tri.iter().zip(&side).filter(|x|!x.1) {for k in 0..3 {let (a,b)=(t[k],t[(k+1)%3]);*count.entry((a.min(b),a.max(b))).or_default()+=1;}}
        let mut edge=vec![false;self.at.len()];
        for (&(a,b),&c) in &count {if c==1 {edge[a as usize]=true;edge[b as usize]=true;}}
        let mut near=vec![Vec::new();self.at.len()];
        for (&(a,b),&c) in &count {
            // The rim is rounded along itself only, else every petal would shrink.
            if c==1 || !edge[a as usize] {near[a as usize].push(b);}
            if c==1 || !edge[b as usize] {near[b as usize].push(a);}
        }
        for l in &mut near {l.sort_unstable();}
        Skin{partner,edge,near,side}
    }
    /// Metres along the skin from the nearest rim, up to `reach`.
    fn inward(&self,s:&Skin,reach:f32)->Vec<f32> {
        let mut all=vec![Vec::new();self.at.len()];
        for (t,_) in self.tri.iter().zip(&s.side).filter(|x|!x.1) {for k in 0..3 {let (a,b)=(t[k],t[(k+1)%3]);all[a as usize].push(b);all[b as usize].push(a);}}
        let mut far=vec![f32::MAX;self.at.len()];
        let mut heap=BinaryHeap::new();
        for (i,_) in s.edge.iter().enumerate().filter(|x|*x.1) {far[i]=0.;heap.push((std::cmp::Reverse(0u32),i as u32));}
        while let Some((std::cmp::Reverse(d),i))=heap.pop() {
            let here=far[i as usize];
            if d>(here*1e5) as u32 {continue;}
            for &j in &all[i as usize] {
                let e=sub(self.at[j as usize],self.at[i as usize]);
                let to=here+dot(e,e).sqrt();
                if to<far[j as usize] && to<reach {far[j as usize]=to;heap.push((std::cmp::Reverse((to*1e5) as u32),j));}
            }
        }
        far
    }
    fn soften(&mut self,s:&Skin,w:&Wish)->Vec<f32> {
        let first=self.at.clone();
        for _ in 0..w.fold {
            let old=self.at.clone();
            for (i,l) in s.near.iter().enumerate().filter(|(i,l)|l.len()>1 && s.partner[*i].is_some()) {
                let mid=l.iter().fold([0.;3],|a,&j|add(a,old[j as usize],1./l.len() as f32));
                let step=sub(add(old[i],sub(mid,old[i]),0.5),first[i]);
                let long=dot(step,step).sqrt();
                self.at[i]=add(first[i],step,(FAR/long.max(1e-9)).min(1.));
            }
        }
        let far=self.inward(s,w.rim.max(1e-3)*1.01);
        let old=self.at.clone();
        for (i,j) in s.partner.iter().enumerate().filter_map(|(i,j)|Some((i,(*j)? as usize))) {
            let was=sub(first[j],first[i]);
            let thick=dot(was,was).sqrt()*(w.thin+(1.-w.thin)*smooth(0.,w.rim,far[i]));
            // Behind this point after the folds moved; where the skins came out of step the old way holds.
            let now=sub(old[j],old[i]);
            let way=if dot(now,was)>0. {unit(now)} else {unit(was)};
            let mid=add(old[i],now,0.5);
            self.at[i]=add(mid,way,-0.5*thick);
        }
        far
    }
}
fn wishes(text:&str)->Vec<([f32;6],Wish)> {
    text.lines().map(str::trim).filter(|l|!l.is_empty() && !l.starts_with('#')).filter_map(|l|{
        let n:Vec<f32>=l.split_whitespace().map(|v|v.parse().ok().filter(|v:&f32|v.is_finite())).collect::<Option<_>>()?;
        let v=|i:usize,or:f32|n.get(i).copied().unwrap_or(or);
        Some((n.get(..6)?.try_into().ok()?,Wish{thin:v(6,0.15).clamp(0.02,1.),rim:v(7,0.12).clamp(0.,1.),fold:v(8,4.).clamp(0.,20.) as usize,glow:v(9,1.).clamp(0.,1.)}))
    }).collect()
}
/// A page like this one whose rims let light through; the picture is shared.
fn lit_page(g:&mut Data,page:usize,made:&mut HashMap<usize,usize>)->Option<usize> {
    if let Some(&p)=made.get(&page) {return Some(p);}
    let row:[f32;8]=bytemuck::pod_read_unaligned(g.get("pages")?.get(32*page..32*page+32)?);
    let new=g["pages"].len()/32;
    // Rows with a mark of their own (paint in the colours, the disc's rooms) keep it.
    if row[7].fract()!=0. || row[7]>=65536. || new+1>2048 {return None;}
    let mut part=Data::new();
    for k in ["vertices","indices","instances","batches","bank0","bank1","bank2","remove"] {part.insert(k.into(),Vec::with_capacity(64));} // with room: the packet reads them as numbers, and an empty list lies nowhere aligned
    part.insert("counts".into(),bytemuck::cast_slice(&[0u32,0,0,0,0,0,0,1]).to_vec());
    // `append_piece` adds the layers there are: the shared picture is counted from their end.
    let layers=u32::from_le_bytes(g.get("counts")?.get(4*(3+row[0] as usize)..4*(4+row[0] as usize))?.try_into().ok()?) as f32;
    let mut own=row;
    own[1]-=layers;
    own[7]+=0.25;
    part.insert("pages".into(),bytemuck::cast_slice(&own).to_vec());
    super::backend::piece::append_piece(g,part);
    made.insert(page,new);
    Some(new)
}
fn body(g:&mut Data,want:&[f32;6],w:&Wish)->Result<String,&'static str> {
    let (id,row)=super::flat::body(g,want).ok_or("no such body here")?;
    let scale=(row[0]*row[0]+row[4]*row[4]+row[8]*row[8]).sqrt();
    if !(1e-4..1e4).contains(&scale) {return Err("its size");}
    let batches:Vec<[u32;4]>=bytemuck::pod_collect_to_vec(&g["batches"][..]);
    let mut made=HashMap::new();
    let mut said=Vec::new();
    for b in batches.iter().skip(row[15] as usize).take((row[22] as usize).max(1)) {
        let (start,count)=(b[0] as usize,(b[1]+b[2]) as usize);
        let list:Vec<u32>=bytemuck::pod_collect_to_vec(g["indices"].get(4*start..4*(start+count)).ok_or("faces of the body")?);
        let mut place:HashMap<u32,u32>=HashMap::new();
        let mut olds=Vec::new();
        let ix:Vec<u32>=list.iter().map(|&i|*place.entry(i).or_insert_with(||{olds.push(i);olds.len() as u32-1})).collect();
        let mut v:Vec<[u8;32]>=olds.iter().map(|&i|g["vertices"].get(32*i as usize..32*i as usize+32).and_then(|b|b.try_into().ok())).collect::<Option<_>>().ok_or("points of the body")?;
        let points:Vec<V>=v.iter().map(|b|std::array::from_fn(|k|f32::from_le_bytes(b[4*k..4*k+4].try_into().unwrap())*scale)).collect();
        let tri:Vec<[u32;3]>=ix.chunks_exact(3).map(|t|[t[0],t[1],t[2]]).collect();
        let mut form=Form::new(&points,&tri);
        let skin=form.skins();
        let two=skin.partner.iter().filter(|p|p.is_some()).count();
        if 2*two<form.at.len() {said.push(format!("{} faces: no two skins, left",tri.len()));continue;}
        let far=form.soften(&skin,w);
        let n=form.normals(&skin.side);
        // The colours of the corners must be a plain shade: their blue becomes the mark.
        let grey=v.iter().all(|b|b[24].abs_diff(b[25]).max(b[25].abs_diff(b[26]))<14);
        let pages:std::collections::BTreeSet<usize>=v.iter().map(|b|f32::from_le_bytes(b[12..16].try_into().unwrap()) as usize).collect();
        let lit:HashMap<usize,usize>=if grey && w.glow>0. {pages.iter().filter_map(|&p|Some((p,lit_page(g,p,&mut made)?))).collect()} else {HashMap::new()};
        for (i,b) in v.iter_mut().enumerate() {
            let k=form.of[i] as usize;
            if skin.partner[k].is_some() {
                for j in 0..3 {b[4*j..4*j+4].copy_from_slice(&(form.at[k][j]/scale).to_le_bytes());}
                if n[k]!=[0.;3] {for j in 0..3 {b[28+j]=(n[k][j]*127.).round() as i8 as u8;}}
            }
            let page=f32::from_le_bytes(b[12..16].try_into().unwrap()) as usize;
            if let Some(&p)=lit.get(&page) {
                b[12..16].copy_from_slice(&(p as f32).to_le_bytes());
                let shade=((u32::from(b[24])+u32::from(b[25])+u32::from(b[26]))/3) as u8;
                b[24]=shade;b[25]=shade;
                // A little everywhere in a petal, most at its rim, nothing in stems.
                let mark=if skin.partner[k].is_some() {0.22+0.78*(1.-smooth(0.,w.rim.max(1e-3)*0.75,far[k]))} else {0.};
                b[26]=(255.*w.glow*mark) as u8;
            }
        }
        let base=(g["vertices"].len()/32) as u32;
        g.get_mut("vertices").ok_or("vertices")?.extend(v.iter().flatten());
        let new:Vec<u32>=ix.iter().map(|i|i+base).collect();
        g.get_mut("indices").ok_or("indices")?[4*start..4*(start+count)].copy_from_slice(bytemuck::cast_slice(&new));
        said.push(format!("{} faces: {two} of {} points in two skins, {} at the rim, light through {} of {} pages",tri.len(),form.at.len(),skin.edge.iter().filter(|e|**e).count(),lit.len(),pages.len()));
    }
    Ok(format!("body {id}, worn {} times: {}",super::flat::wearers(g,&row),said.join("; ")))
}
pub(super) fn soften(dir:&Path,g:&mut Data) {
    if crate::devtune::f32("petal_soft",1.)<0.5 {return;}
    for folder in super::page_pics::folders(dir) {
        let Ok(text)=std::fs::read_to_string(folder.join("petals.txt")) else {continue;};
        for (n,(want,w)) in wishes(&text).iter().enumerate() {
            let began=std::time::Instant::now();
            match body(g,want,w) {
                Ok(t)=>eprintln!("winner: petals {} of {}: {t}, {:.2} s",n+1,folder.display(),began.elapsed().as_secs_f32()),
                Err(e)=>eprintln!("winner: petals {} of {}: {e}, left",n+1,folder.display()),
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// A folded sheet of two skins, 14 mm apart, closed at the rim.
    fn petal(n:usize)->(Vec<V>,Vec<[u32;3]>) {
        let mut p=Vec::new();
        for z in [0.007f32,-0.007] {for y in 0..=n {for x in 0..=n {
            let (x,y)=(x as f32*0.05,y as f32*0.05);
            p.push([x,y,z+(x-0.05*n as f32/2.).abs()*0.3]);
        }}}
        let w=n as u32+1;
        let mut t=Vec::new();
        for y in 0..n as u32 {for x in 0..n as u32 {
            let a=y*w+x;
            t.push([a,a+1,a+w+1]);t.push([a,a+w+1,a+w]);
            let b=a+w*w;
            t.push([b,b+w+1,b+1]);t.push([b,b+w,b+w+1]);
        }}
        for k in 0..n as u32 {for (a,b) in [(k,k+1),(n as u32*w+k+1,n as u32*w+k),((k+1)*w,k*w),(k*w+n as u32,(k+1)*w+n as u32)] {
            t.push([a+w*w,b+w*w,b]);t.push([a+w*w,b,a]);
        }}
        (p,t)
    }
    #[test]
    fn rims_get_thin_and_folds_round() {
        let (p,t)=petal(12);
        let mut f=Form::new(&p,&t);
        let s=f.skins();
        assert_eq!(s.partner.iter().filter(|p|p.is_some()).count(),2*169);
        assert_eq!(s.edge.iter().filter(|e|**e).count(),2*48);
        assert_eq!(s.side.iter().filter(|e|**e).count(),96);
        let before=f.at[6*13+6][2]-f.at[6*13+7][2];
        f.soften(&s,&Wish{thin:0.15,rim:0.12,fold:4,glow:1.});
        let gap=|i:usize|{let d=sub(f.at[i],f.at[i+169]);dot(d,d).sqrt()};
        assert!(gap(3*13)<0.0035 && gap(6*13+3)>0.012 && gap(6*13+3)<0.016,"{} {}",gap(3*13),gap(6*13+3));
        assert!((f.at[6*13+6][2]-f.at[6*13+7][2]).abs()<0.7*before.abs());
        assert!((f.at[13*3][0]).abs()<0.01,"the rim shrank: {}",f.at[13*3][0]);
    }
    #[test]
    fn lines_with_and_without_wishes() {
        let w=wishes("# a\n1 2 3 .5 .5 .5\n1 2 3 .5 .5 .5 .3 .2 6 .5\nx\n");
        assert!(w.len()==2 && w[0].1.fold==4 && w[1].1.fold==6 && w[1].1.thin==0.3);
    }
}
