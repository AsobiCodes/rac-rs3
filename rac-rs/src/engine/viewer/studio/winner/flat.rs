//! A flat covering (carpet, floor picture) laid INTO a body of the scenery: `pages/flat/NAME.flat` beside pieces.txt. The faces of the body
//! under it are cut out along the outline, the covering takes their place in every form of the body. So it moves with the body (a tram, a
//! lift) and nothing lies twice in one plane. RAC_TUNE flat_cover=0 leaves the body as it is. All places in the level file:
//!   host x y z hx hy hz       middle and half size of the body's box
//!   top z                     height of the covering
//!   cut z0 z1                 faces of the body between these heights go
//!   outline x y x y ..        convex, against the clock
//!   picture NAME x0 y0 x1 y1 left bottom right top kind gain
//!                             NAME.png beside it; the box it covers (earlier lines win), where the picture's sides lie (may be mirrored)
use super::backend::{piece, Data};
use std::path::Path;
type P2=[f32;2];
type P3=[f32;3];

/// A corner while faces are cut: place in the level file, then what the packet keeps of it.
#[derive(Clone,Copy)]
struct Corner {at:P3,own:[f32;6],colour:[f32;4],normal:[f32;4]}
fn mix<const N:usize>(a:[f32;N],b:[f32;N],t:f32)->[f32;N] {std::array::from_fn(|i|a[i]+(b[i]-a[i])*t)}
impl Corner {
    fn between(a:&Self,b:&Self,t:f32)->Self {
        let mut own=mix(a.own,b.own,t);
        own[3]=a.own[3];
        Self{at:mix(a.at,b.at,t),own,colour:mix(a.colour,b.colour,t),normal:mix(a.normal,b.normal,t)}
    }
    fn read(b:&[u8],m:&[f32;24])->Self {
        let own:[f32;6]=bytemuck::pod_read_unaligned(&b[..24]);
        Self{at:std::array::from_fn(|k|(0..3).map(|j|m[4*k+j]*own[j]).sum::<f32>()+m[4*k+3]),own,
            colour:std::array::from_fn(|k|f32::from(b[24+k])),normal:std::array::from_fn(|k|f32::from(b[28+k] as i8))}
    }
    fn write(&self,out:&mut Vec<u8>) {
        out.extend_from_slice(bytemuck::bytes_of(&self.own));
        out.extend(self.colour.map(|v|v.round().clamp(0.,255.) as u8));
        out.extend(self.normal.map(|v|v.round().clamp(-127.,127.) as i8 as u8));
    }
}
fn side(a:P2,b:P2,p:&Corner)->f32 {(b[0]-a[0])*(p.at[1]-a[1])-(b[1]-a[1])*(p.at[0]-a[0])}
/// The part of a convex face inside a convex outline, and the parts beside it.
fn split(face:Vec<Corner>,outline:&[P2])->(Vec<Corner>,Vec<Vec<Corner>>) {
    let (mut rest,mut beside)=(face,Vec::new());
    for (i,&a) in outline.iter().enumerate() {
        let b=outline[(i+1)%outline.len()];
        let long=((b[0]-a[0]).powi(2)+(b[1]-a[1]).powi(2)).sqrt().max(1e-9);
        let (mut inn,mut out)=(Vec::new(),Vec::new());
        for (k,p) in rest.iter().enumerate() {
            let q=&rest[(k+1)%rest.len()];
            let (s,t)=(side(a,b,p)/long,side(a,b,q)/long);
            if s>=0. {inn.push(*p);}
            if s<=0. {out.push(*p);}
            if (s>0.&&t<0.)||(s<0.&&t>0.) {let c=Corner::between(p,q,s/(s-t));inn.push(c);out.push(c);}
        }
        if area(&out)>1e-6 {beside.push(out);}
        rest=inn;
        if area(&rest)<=1e-6 {return (Vec::new(),beside);}
    }
    (rest,beside)
}
/// Seen from above, square metres.
fn area(p:&[Corner])->f32 {
    if p.len()<3 {return 0.;}
    let o=p[0].at;
    (p.windows(2).map(|w|(w[0].at[0]-o[0])*(w[1].at[1]-o[1])-(w[0].at[1]-o[1])*(w[1].at[0]-o[0])).sum::<f32>()/2.).abs()
}
struct Picture {name:String,over:[f32;4],sides:[f32;4],kind:f32,gain:f32}
#[derive(Default)]
struct Cover {host:[f32;6],top:f32,cut:[f32;2],outline:Vec<P2>,pictures:Vec<Picture>}
fn parse(text:&str)->Option<Cover> {
    let mut c=Cover::default();
    for line in text.lines().map(str::trim).filter(|l|!l.is_empty() && !l.starts_with('#')) {
        let mut w=line.split_whitespace();
        let key=w.next()?;
        let name=if key=="picture" {w.next()?.to_owned()} else {String::new()};
        let n:Vec<f32>=w.map(|v|v.parse().ok().filter(|v:&f32|v.is_finite())).collect::<Option<_>>()?;
        match key {
            "host"=>c.host=n.try_into().ok()?,
            "top"=>c.top=*n.first()?,
            "cut"=>c.cut=n.try_into().ok()?,
            "outline"=>c.outline=n.chunks_exact(2).map(|p|[p[0],p[1]]).collect(),
            "picture" if n.len()==10=>c.pictures.push(Picture{name,over:n[..4].try_into().ok()?,sides:n[4..8].try_into().ok()?,kind:n[8],gain:n[9]}),
            _=>return None,
        }
    }
    (c.outline.len()>2 && !c.pictures.is_empty() && c.host[3]>0.).then_some(c)
}
/// The row of the packet the body stands in now: whatever replaced it counts, what is taken out does not.
pub(super) fn body(g:&Data,want:&[f32;6])->Option<(usize,[f32;24])> {
    let rows:Vec<[f32;24]>=bytemuck::pod_collect_to_vec(&g["instances"][..g["instances"].len()/96*96]);
    let shown=|r:&[f32;24]|r[23]==0.;
    let (id,row)=rows.iter().enumerate().filter(|(_,r)|shown(r)).filter_map(|(i,r)|super::gone::off(r,want).map(|o|(o,i,*r)))
        .min_by(|a,b|a.0.total_cmp(&b.0)).map(|x|(x.1,x.2))?;
    Some((id,row))
}
/// How many shown rows wear the forms of this one.
pub(super) fn wearers(g:&Data,row:&[f32;24])->usize {
    g["instances"].chunks_exact(96).map(bytemuck::pod_read_unaligned::<[f32;24]>).filter(|r|r[23]>=0. && r[15]==row[15]).count()
}
/// The covering itself: one face per part of a picture, and a small edge down all round, so no gap shows at its rim.
fn sheet(c:&Cover,first:usize)->Vec<Vec<Corner>> {
    let mut out=Vec::new();
    for (n,p) in c.pictures.iter().enumerate() {
        let corner=|x:f32,y:f32|{
            let uv=[(x-p.sides[0])/(p.sides[2]-p.sides[0]),(p.sides[3]-y)/(p.sides[3]-p.sides[1])];
            Corner{at:[x,y,c.top],own:[x,y,c.top,(first+n) as f32,uv[0],uv[1]],colour:[128.,128.,128.,255.],normal:[0.,0.,127.,0.]}
        };
        let [x0,y0,x1,y1]=p.over;
        let mut parts=vec![split(vec![corner(x0,y0),corner(x1,y0),corner(x1,y1),corner(x0,y1)],&c.outline).0];
        for q in &c.pictures[..n] {
            let [x0,y0,x1,y1]=q.over;
            let hole=[[x0,y0],[x1,y0],[x1,y1],[x0,y1]];
            parts=parts.into_iter().filter(|f|f.len()>2).flat_map(|f|split(f,&hole).1).collect();
        }
        for f in parts.into_iter().filter(|f|f.len()>2) {
            for (k,a) in f.iter().enumerate() {
                let b=&f[(k+1)%f.len()];
                let rim=c.outline.iter().enumerate().any(|(i,&s)|{
                    let e=c.outline[(i+1)%c.outline.len()];
                    let long=((e[0]-s[0]).powi(2)+(e[1]-s[1]).powi(2)).sqrt().max(1e-9);
                    side(s,e,a).abs()<0.002*long && side(s,e,b).abs()<0.002*long
                });
                if rim {
                    let low=|v:&Corner|{let mut v=*v;v.at[2]-=0.03;v};
                    out.push(vec![low(a),low(b),*b,*a]);
                }
            }
            out.push(f);
        }
    }
    out
}
/// Places of the level file as the body's own.
fn into_body(m:&[f32;24],p:P3)->Option<P3> {
    let a:[[f64;3];3]=std::array::from_fn(|r|std::array::from_fn(|c|f64::from(m[4*r+c])));
    let d:[f64;3]=std::array::from_fn(|k|f64::from(p[k])-f64::from(m[4*k+3]));
    let det=|c:[[f64;3];3]|c[0][0]*(c[1][1]*c[2][2]-c[1][2]*c[2][1])-c[0][1]*(c[1][0]*c[2][2]-c[1][2]*c[2][0])+c[0][2]*(c[1][0]*c[2][1]-c[1][1]*c[2][0]);
    let whole=det(a);
    if whole.abs()<1e-9 {return None;}
    Some(std::array::from_fn(|k|{let mut b=a;for r in 0..3 {b[r][k]=d[r];}(det(b)/whole) as f32}))
}
/// The pictures as pages of their own; the number of the first.
fn pages(d:&wgpu::Device,dir:&Path,c:&Cover,g:&mut Data)->Option<usize> {
    let first=g["pages"].len()/32;
    let full:Vec<u32>=bytemuck::pod_collect_to_vec(&g["counts"][..]);
    let n=c.pictures.len();
    let mut names:Vec<&str>=Vec::new();
    for p in &c.pictures {if !names.contains(&p.name.as_str()) {names.push(&p.name);}}
    if first+n>2048 || full[5]+names.len() as u32>d.limits().max_texture_array_layers {return None;}
    let mut part=Data::new();
    let mut bank=Vec::new();
    for name in &names {
        if !name.bytes().all(|b|b.is_ascii_alphanumeric() || b==b'_') {return None;}
        let image=crate::texpack::png::load(&std::fs::read(dir.join(format!("{name}.png"))).ok()?).ok()?;
        let (w,h)=(image.w as usize,image.h as usize);
        let rgba=image.levels.first().filter(|l|w>0 && h>0 && l.len()==4*w*h)?;
        bank.extend(super::page_pics::chain(rgba,w,h,super::page_pics::SIDE[2]));
    }
    // Three quarters in the row number: no hard lamp shadows of the scenery on it (host covering.rs).
    let open=if crate::devtune::f32("flat_lamps",1.)>0.5 {0.75} else {0.};
    let rows:Vec<f32>=c.pictures.iter().flat_map(|p|[2.,names.iter().position(|q|*q==p.name).unwrap_or(0) as f32,p.kind,0.,p.gain,p.gain,p.gain,open]).collect();
    for k in ["vertices","indices","instances","batches","bank0","bank1","remove"] {part.insert(k.into(),Vec::with_capacity(64));} // with room: the packet reads them as numbers, and an empty list lies nowhere aligned
    part.insert("counts".into(),bytemuck::cast_slice(&[0u32,0,0,0,0,names.len() as u32,0,n as u32]).to_vec());
    part.insert("pages".into(),bytemuck::cast_slice(&rows).to_vec());
    part.insert("bank2".into(),bank);
    piece::append_piece(g,part);
    Some(first)
}
struct Grown {vertices:Vec<u8>,base:usize}
impl Grown {
    fn face(&mut self,f:&[Corner],out:&mut Vec<u32>) {
        let at=(self.base+self.vertices.len()/32) as u32;
        for c in f {c.write(&mut self.vertices);}
        for k in 1..f.len() as u32-1 {out.extend([at,at+k,at+k+1]);}
    }
}
/// The faces of one list that stay, cut along the outline.
fn stay(list:&[u32],old:&[u8],m:&[f32;24],c:&Cover,new:&mut Grown,out:&mut Vec<u32>,gone:&mut usize) {
    let n=c.outline.len() as f32;
    let mid=c.outline.iter().fold([0.;2],|s,p|[s[0]+p[0]/n,s[1]+p[1]/n]);
    // What stands up at the rim belongs to the walls: of such faces only those further in go.
    let inner:Vec<P2>=c.outline.iter().map(|p|[mid[0]+(p[0]-mid[0])*0.93,mid[1]+(p[1]-mid[1])*0.93]).collect();
    for t in list.chunks_exact(3) {
        let v=[0,1,2].map(|k|{let i=t[k] as usize;old.get(32*i..32*i+32)}.map(|b|Corner::read(b,m)));
        let [Some(a),Some(b),Some(d)]=v else {out.extend_from_slice(t);continue;};
        if ![a,b,d].iter().all(|v|(c.cut[0]..=c.cut[1]).contains(&v.at[2])) {out.extend_from_slice(t);continue;}
        let (e,f):(P3,P3)=(std::array::from_fn(|k|b.at[k]-a.at[k]),std::array::from_fn(|k|d.at[k]-a.at[k]));
        let normal=[e[1]*f[2]-e[2]*f[1],e[2]*f[0]-e[0]*f[2],e[0]*f[1]-e[1]*f[0]];
        let long=normal.iter().map(|v|v*v).sum::<f32>().sqrt();
        if long<1e-9 {out.extend_from_slice(t);continue;}
        if normal[2].abs()<0.9*long {
            let centre=Corner{at:std::array::from_fn(|k|(a.at[k]+b.at[k]+d.at[k])/3.),..a};
            if (0..inner.len()).all(|i|side(inner[i],inner[(i+1)%inner.len()],&centre)>0.) {*gone+=1;} else {out.extend_from_slice(t);}
            continue;
        }
        let (under,beside)=split(vec![a,b,d],&c.outline);
        if under.is_empty() {out.extend_from_slice(t);continue;}
        *gone+=1;
        for f in &beside {new.face(f,out);}
    }
}
fn put(d:&wgpu::Device,dir:&Path,name:&str,g:&mut Data)->Result<String,&'static str> {
    let c=std::fs::read_to_string(dir.join(format!("{name}.flat"))).ok().and_then(|t|parse(&t)).ok_or("cannot be read")?;
    let (id,row)=body(g,&c.host).ok_or("no such body here")?;
    if wearers(g,&row)!=1 {return Err("its body stands in more than one place");}
    if into_body(&row,[0.;3]).is_none() {return Err("its body is flat");}
    let first=pages(d,dir,&c,g).ok_or("a picture is missing, or no room for its pages")?;
    let old=g["vertices"].clone();
    let mut new=Grown{vertices:Vec::new(),base:old.len()/32};
    let mut cover=Vec::new();
    for mut f in sheet(&c,first) {
        for v in &mut f {if let Some(p)=into_body(&row,v.at) {v.own[..3].copy_from_slice(&p);}}
        new.face(&f,&mut cover);
    }
    // Upright in the level file; the packet keeps normals of the body.
    let long=(row[8]*row[8]+row[9]*row[9]+row[10]*row[10]).sqrt().max(1e-9);
    for v in new.vertices.chunks_exact_mut(32) {for k in 0..3 {v[28+k]=(row[8+k]/long*127.).round() as i8 as u8;}}
    let index:Vec<u32>=bytemuck::pod_collect_to_vec(&g["indices"][..]);
    let mut batches:Vec<[u32;4]>=bytemuck::pod_collect_to_vec(&g["batches"][..]);
    let mut more:Vec<u32>=Vec::new();
    let mut said=Vec::new();
    for b in batches.iter_mut().skip(row[15] as usize).take((row[22] as usize).max(1)) {
        let [start,solid,masked]=[b[0],b[1],b[2]].map(|v|v as usize);
        if solid+masked==0 {continue;}
        let all=index.get(start..start+solid+masked).ok_or("faces of its body")?;
        let mut gone=0;
        let at=index.len()+more.len();
        let mut lists=[Vec::new(),Vec::new()];
        stay(&all[..solid],&old,&row,&c,&mut new,&mut lists[0],&mut gone);
        stay(&all[solid..],&old,&row,&c,&mut new,&mut lists[1],&mut gone);
        lists[0].extend_from_slice(&cover);
        *b=[at as u32,lists[0].len() as u32,lists[1].len() as u32,b[3]];
        for l in &lists {more.extend_from_slice(l);}
        said.push(format!("{gone} of {}",(solid+masked)/3));
    }
    g.get_mut("vertices").ok_or("vertices")?.extend(new.vertices);
    g.get_mut("indices").ok_or("indices")?.extend_from_slice(bytemuck::cast_slice(&more));
    g.insert("batches".into(),bytemuck::cast_slice(&batches).to_vec());
    Ok(format!("lies in body {id}, {} faces, pages {first} on, under it went {}",cover.len()/3,said.join(", ")))
}
/// All coverings of a map, after its added bodies.
pub(super) fn lay(d:&wgpu::Device,dir:&Path,g:&mut Data) {
    if crate::devtune::f32("flat_cover",1.)<0.5 {return;}
    for folder in super::page_pics::folders(dir).iter().map(|f|f.join("flat")) {
        let Ok(list)=std::fs::read_dir(&folder) else {continue;};
        let mut names:Vec<String>=list.flatten().map(|e|e.path()).filter(|p|p.extension().is_some_and(|e|e=="flat")).filter_map(|p|Some(p.file_stem()?.to_str()?.to_owned())).collect();
        names.sort();
        for name in names {
            match put(d,&folder,&name,g) {Ok(t)=>eprintln!("winner: covering {name} {t}"),Err(e)=>eprintln!("winner: covering {name} of {}: {e}, not laid",folder.display())}
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    const SQUARE:[P2;4]=[[1.,1.],[3.,1.],[3.,3.],[1.,3.]];
    fn face(p:&[P2])->Vec<Corner> {p.iter().map(|p|Corner{at:[p[0],p[1],0.],own:[p[0],p[1],0.,7.,p[0],p[1]],colour:[128.;4],normal:[0.,0.,127.,0.]}).collect()}
    #[test]
    fn a_face_is_cut_without_loss() {
        for f in [face(&[[0.,0.],[4.,0.],[4.,4.]]),face(&[[4.,4.],[4.,0.],[0.,0.]]),face(&[[1.5,1.5],[2.,1.5],[2.,2.]]),face(&[[5.,5.],[6.,5.],[6.,6.]])] {
            let whole=area(&f);
            let (inside,beside)=split(f,&SQUARE);
            let sum=area(&inside)+beside.iter().map(|b|area(b)).sum::<f32>();
            assert!((sum-whole).abs()<1e-4 && inside.iter().all(|v|v.own[4]==v.at[0]));
        }
    }
    #[test]
    fn a_covering_fills_its_outline_once() {
        let t="host 2 2 0 2 2 1\ntop .5\ncut -1 1\noutline 1 1 3 1 3 3 1 3\npicture a 1.5 1.5 2.5 2.5 1.5 1.5 2.5 2.5 0 1\npicture b 0 0 4 4 4 0 0 4 0 1";
        let c=parse(t).unwrap();
        let up:Vec<_>=sheet(&c,40).into_iter().filter(|f|f.iter().all(|v|v.at[2]==0.5)).collect();
        assert!((up.iter().map(|f|area(f)).sum::<f32>()-4.).abs()<1e-3);
        assert!(up.iter().flatten().all(|v|v.own[3]==40. || (v.own[4]-(4.-v.at[0])/4.).abs()<1e-5));
    }
}
