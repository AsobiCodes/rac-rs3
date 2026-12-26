//! The disc's drawing on bodies of ours that are painted from a palette: trunks, pitchers and big leaves whose faces all point at one spot of
//! a sheet of colours look like plastic (0109). `pages/skins.txt` beside pieces.txt names such bodies; the faces that wear the given part of
//! the sheet get places on a picture and a page of their own with `skin-NAME.png` (page_pics.rs, with _normal, _height, _rough as for any
//! other). The shape stays to the point. RAC_TUNE skins=0 leaves the bodies, skins_list=1 names every painted body with its parts in the log. A line:
//! x y z hx hy hz (middle and half size of one body of the kind, all that wear the same forms change with it), u0 v0 u1 v1 (part of the
//! sheet), NAME, then how the picture lies:
//! In place of the six numbers `page N` names every body that wears page N of the scenery: one line dresses that plant part on the whole map.
//! `trunk LEN` as `tree`, its turns from the thickness of each trunk, so that a picture is LEN metres wide and high on thick and thin ones;
//! `tree TURNS LEN` round the bent middle line and out along the roots, LEN metres a picture; `tube TURNS TIMES` round the upright axis, TIMES
//! pictures from the top of these faces to their foot; `flat SIZE` from the side each face looks to, SIZE metres a picture; `leaf PART` the
//! whole picture (its middle PART) once on every leaf, its top at the stalk, the end nearest to the body's middle line.
use super::backend::Data;
use std::{collections::{BTreeMap,HashMap},path::Path};
type V=[f32;3];
type Row=[f32;24];
fn sub(a:V,b:V)->V {std::array::from_fn(|i|a[i]-b[i])}
fn cross(a:V,b:V)->V {[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
fn long(a:V)->f32 {(a[0]*a[0]+a[1]*a[1]+a[2]*a[2]).sqrt()}
fn number(b:&[u8;32],i:usize)->f32 {f32::from_le_bytes(b[4*i..4*i+4].try_into().unwrap())}

#[derive(Clone,Copy,PartialEq,Debug)]
enum Way {Trunk(f32),Tree(f32,f32),Tube(f32,f32),Flat(f32),Leaf(f32)}
#[derive(Clone,Copy,PartialEq,Debug)]
enum Who {Body([f32;6]),Page(usize)}
struct Wish {who:Who,part:[f32;4],name:String,way:Way}
fn wish(l:&str)->Option<Wish> {
    let mut w:Vec<&str>=l.split('#').next()?.split_whitespace().collect();
    // The places of the other words stay the same.
    let page=if w.first()==Some(&"page") {let n=w.get(1)?.parse::<usize>().ok()?;w.splice(0..2,["0";6]);Some(n)} else {None};
    let n=|i:usize|w.get(i)?.parse::<f32>().ok().filter(|v|v.is_finite());
    let some=|i:usize|n(i).filter(|v|*v>1e-3);
    let way=match *w.get(11)? {"trunk"=>Way::Trunk(some(12)?),"tree"=>Way::Tree(some(12)?.round().max(1.),some(13)?),"tube"=>Way::Tube(some(12)?.round().max(1.),some(13)?),"flat"=>Way::Flat(some(12)?),"leaf"=>Way::Leaf(some(12)?.min(1.)),_=>return None};
    let list=|a:usize,k:usize|(a..a+k).map(n).collect::<Option<Vec<_>>>();
    Some(Wish{who:match page {Some(n)=>Who::Page(n),None=>Who::Body(list(0,6)?.try_into().ok()?)},part:list(6,4)?.try_into().ok()?,name:(*w.get(10)?).to_owned(),way})
}

/// One form: its corners, their places in the world of the named body, the faces.
struct Form {start:usize,ix:Vec<u32>,own:Vec<[u8;32]>,at:Vec<V>}
fn forms(g:&Data,r:&Row)->Option<Vec<Form>> {
    let batches:Vec<[u32;4]>=bytemuck::pod_collect_to_vec(&g["batches"][..]);
    batches.iter().skip(r[15] as usize).take((r[22] as usize).max(1)).map(|b| {
        let (start,count)=(b[0] as usize,(b[1]+b[2]) as usize);
        let list:Vec<u32>=bytemuck::pod_collect_to_vec(g["indices"].get(4*start..4*(start+count))?);
        let (mut place,mut own)=(HashMap::new(),Vec::<[u8;32]>::new());
        let ix=list.iter().map(|&i|Some(match place.get(&i) {
            Some(&k)=>k,
            None=>{own.push(g["vertices"].get(32*i as usize..32*i as usize+32)?.try_into().ok()?);place.insert(i,own.len() as u32-1);own.len() as u32-1}
        })).collect::<Option<Vec<u32>>>()?;
        let at=own.iter().map(|b|{let p:V=std::array::from_fn(|k|number(b,k));std::array::from_fn(|k|r[4*k]*p[0]+r[4*k+1]*p[1]+r[4*k+2]*p[2]+r[4*k+3])}).collect();
        Some(Form{start,ix,own,at})
    }).collect()
}
impl Form {
    fn face(&self,t:&[u32])->(V,V) {
        let [a,b,c]=[0,1,2].map(|k|self.at[t[k] as usize]);
        (std::array::from_fn(|k|(a[k]+b[k]+c[k])/3.),cross(sub(b,a),sub(c,a)).map(|v|v/2.))
    }
    /// The faces that wear this part of the sheet, by the middle of their three places; not those that already have a picture of their own.
    fn wears(&self,w:&Wish,dressed:&BTreeMap<String,usize>)->Vec<usize> {
        let part=&w.part;
        self.ix.chunks_exact(3).enumerate().filter(|(_,t)| {
            let page=number(&self.own[t[0] as usize],3) as usize;
            if match w.who {Who::Page(n)=>n!=page,Who::Body(_)=>dressed.values().any(|&p|p==page)} {return false;}
            let m=[4,5].map(|k|t.iter().map(|&i|number(&self.own[i as usize],k)).sum::<f32>()/3.);
            m[0]>=part[0] && m[0]<=part[2] && m[1]>=part[1] && m[1]<=part[3]
        }).map(|x|x.0).collect()
    }
}
/// Page, corners in the world, places on the page and size of every face of a body's finest form (skin_scan.rs).
pub(super) fn faces(g:&Data,row:&Row)->Option<Vec<(usize,[V;3],[[f32;2];3],f32)>> {
    let f=forms(g,row)?.into_iter().next()?;
    Some(f.ix.chunks_exact(3).map(|t| {
        let c=[t[0] as usize,t[1] as usize,t[2] as usize];
        (number(&f.own[c[0]],3) as usize,c.map(|i|f.at[i]),c.map(|i|[number(&f.own[i],4),number(&f.own[i],5)]),long(f.face(t).1))
    }).collect())
}
/// The middle line of the faces from the ground up, in steps of `STEP`, and the usual thickness.
struct Line {low:f32,high:f32,mid:Vec<[f32;2]>,wide:Vec<f32>,thick:f32}
const STEP:f32=0.4;
fn line(faces:&[(V,f32)])->Line {
    let (low,high)=faces.iter().fold((f32::MAX,f32::MIN),|a,(p,_)|(a.0.min(p[2]),a.1.max(p[2])));
    let n=((high-low)/STEP) as usize+1;
    let bin=|z:f32|(((z-low)/STEP) as usize).min(n-1);
    let mut sum=vec![[0f32;3];n];
    for (p,a) in faces {let s=&mut sum[bin(p[2])];s[0]+=p[0]*a;s[1]+=p[1]*a;s[2]+=a;}
    let mut mid:Vec<Option<[f32;2]>>=sum.iter().map(|s|(s[2]>1e-6).then(||[s[0]/s[2],s[1]/s[2]])).collect();
    let mut wide=vec![[0f32;2];n];
    for (p,a) in faces {let k=bin(p[2]);if let Some(m)=mid[k] {wide[k][0]+=a*(p[0]-m[0]).hypot(p[1]-m[1]);wide[k][1]+=a;}}
    let wide:Vec<f32>=wide.iter().map(|w|w[0]/w[1].max(1e-6)).collect();
    // The usual thickness is that of most of the skin: thin boughs above a thick trunk count little.
    let mut most:Vec<(f32,f32)>=(0..n).filter(|&k|mid[k].is_some()).map(|k|(wide[k],sum[k][2])).collect();
    most.sort_by(|a,b|a.0.total_cmp(&b.0));
    let half=0.4*most.iter().map(|m|m.1).sum::<f32>();
    let thick=most.iter().scan(0.,|s,m|{*s+=m.1;Some((m.0,*s))}).find(|m|m.1>=half).map_or(0.5,|m|m.0).max(0.05);
    // Where roots or boughs spread, the line goes on straight from the trunk.
    for k in 0..n {if wide[k]>1.7*thick {mid[k]=None;}}
    let known:Vec<(usize,[f32;2])>=mid.iter().enumerate().filter_map(|(k,m)|Some((k,(*m)?))).collect();
    let mut full:Vec<[f32;2]>=(0..n).map(|k| {
        let i=known.partition_point(|x|x.0<k);
        match (i.checked_sub(1).map(|i|known[i]),known.get(i)) {
            (_,Some(b)) if b.0==k=>b.1,
            (Some(a),Some(b))=>{let t=(k-a.0) as f32/(b.0-a.0) as f32;[0,1].map(|c|a.1[c]+(b.1[c]-a.1[c])*t)}
            (Some(a),None)=>a.1,
            (None,Some(b))=>b.1,
            _=>[0.;2],
        }
    }).collect();
    for _ in 0..2 {
        let old=full.clone();
        for k in 0..n {let (a,b)=(old[k.saturating_sub(1)],old[(k+1).min(n-1)]);full[k]=[0,1].map(|c|0.5*old[k][c]+0.25*(a[c]+b[c]));}
    }
    let mut wide:Vec<f32>=wide.iter().map(|w|if *w>0. {w.min(1.7*thick)} else {thick}).collect();
    for _ in 0..3 {
        let old=wide.clone();
        for k in 0..n {wide[k]=0.5*old[k]+0.25*(old[k.saturating_sub(1)]+old[(k+1).min(n-1)]);}
    }
    Line{low,high,mid:full,wide,thick}
}
impl Line {
    /// Step below, step above, and how far between them.
    fn step(&self,z:f32)->(usize,usize,f32) {
        let t=((z-self.low)/STEP-0.5).clamp(0.,(self.mid.len()-1) as f32);
        let k=(t as usize).min(self.mid.len().saturating_sub(2));
        (k,(k+1).min(self.mid.len()-1),(t-k as f32).min(1.))
    }
    fn at(&self,z:f32)->[f32;2] {
        let (a,b,t)=self.step(z);
        [0,1].map(|c|self.mid[a][c]+(self.mid[b][c]-self.mid[a][c])*t)
    }
    /// How far a point `r` from the middle line stands out of the trunk there: ribs and dents do not, roots and boughs do.
    fn out(&self,z:f32,r:f32)->f32 {
        let (a,b,t)=self.step(z);
        (r-1.35*(self.wide[a]+(self.wide[b]-self.wide[a])*t)).max(0.)
    }
}
/// Places of a face's three corners on the picture.
fn lay(way:Way,line:&Line,p:[V;3],n:V)->[[f32;2];3] {
    if let Way::Flat(size)=way {
        let a=n.map(f32::abs);
        return p.map(|v|if a[2]>=a[0].max(a[1]) {[v[0]/size,-v[1]/size]} else if a[0]>a[1] {[v[1]/size,-v[2]/size]} else {[v[0]/size,-v[2]/size]});
    }
    let round=|v:V,m:[f32;2]|{let (x,y)=(v[0]-m[0],v[1]-m[1]);(y.atan2(x)/std::f32::consts::TAU,x.hypot(y))};
    let mut out=p.map(|v|match way {
        Way::Tree(turns,len)=>{let (a,r)=round(v,line.at(v[2]));[a*turns,(line.high-v[2]+line.out(v[2],r))/len]}
        Way::Tube(turns,times)=>{let k=line.mid.len()/2;let (a,_)=round(v,line.mid[k]);[a*turns,(line.high-v[2])/(line.high-line.low).max(1e-3)*times]}
        _=>[0.;2],
    });
    let (Way::Trunk(turns)|Way::Tree(turns,_)|Way::Tube(turns,_)|Way::Flat(turns)|Way::Leaf(turns))=way;
    // Across the seam the picture runs on.
    for k in 1..3 {out[k][0]-=((out[k][0]-out[0][0])/turns).round()*turns;}
    out
}
/// For every face of `list` the frame of its leaf: where the picture begins, a step across and a step along (a whole picture each).
fn leaves(f:&Form,list:&[usize],line:&Line,part:f32)->Vec<[V;3]> {
    let mut seen:HashMap<[i32;3],usize>=HashMap::new();
    let ids:Vec<[usize;3]>=list.iter().map(|&t|[0,1,2].map(|k|{let n=seen.len();*seen.entry(f.at[f.ix[3*t+k] as usize].map(|v|(v*500.).round() as i32)).or_insert(n)})).collect();
    let mut up:Vec<usize>=(0..seen.len()).collect();
    fn root(up:&mut [usize],mut i:usize)->usize {while up[i]!=i {up[i]=up[up[i]];i=up[i];}i}
    for t in &ids {for k in 1..3 {let (a,b)=(root(&mut up,t[0]),root(&mut up,t[k]));up[a]=b;}}
    let of:Vec<usize>=ids.iter().map(|t|root(&mut up,t[0])).collect();
    let mut all:HashMap<usize,Vec<V>>=HashMap::new();
    for (&t,&o) in list.iter().zip(&of) {all.entry(o).or_default().extend((0..3).map(|k|f.at[f.ix[3*t+k] as usize]));}
    let dot=|a:V,b:V|a[0]*b[0]+a[1]*b[1]+a[2]*b[2];
    let unit=|a:V|{let l=long(a);if l>1e-9 {Some(a.map(|v|v/l))} else {None}};
    let frame:HashMap<usize,[V;3]>=all.into_iter().map(|(o,p)| {
        let mid:V=std::array::from_fn(|k|p.iter().map(|v|v[k]).sum::<f32>()/p.len() as f32);
        let mut c=[[0f32;3];3];
        for v in &p {let q=sub(*v,mid);for i in 0..3 {for j in 0..3 {c[i][j]+=q[i]*q[j];}}}
        let mul=|v:V|->V {std::array::from_fn(|i|dot(c[i],v))};
        let mut a=[0.57,0.61,0.55];
        for _ in 0..40 {a=unit(mul(a)).unwrap_or(a);}
        let mut b=unit(cross(a,if a[2].abs()<0.8 {[0.,0.,1.]} else {[1.,0.,0.]})).unwrap_or([1.,0.,0.]);
        for _ in 0..40 {let m=mul(b);let k=dot(m,a);b=unit(sub(m,a.map(|v|v*k))).unwrap_or(b);}
        let n=cross(a,b);
        let off=|v:V|{let m=line.at(v[2]);(v[0]-m[0]).hypot(v[1]-m[1])};
        let stalk=p.iter().copied().min_by(|x,y|off(*x).total_cmp(&off(*y))).unwrap_or(mid);
        let way=sub(mid,stalk);
        let k=dot(way,n);
        let along=unit(sub(way,n.map(|v|v*k))).unwrap_or(a);
        let across=cross(n,along);
        let span=|d:V|p.iter().map(|v|dot(sub(*v,mid),d)).fold((f32::MAX,f32::MIN),|s,v|(s.0.min(v),s.1.max(v)));
        let ((x0,x1),(y0,y1))=(span(across),span(along));
        let (w,h)=((x1-x0).max(1e-3)/part,(y1-y0).max(1e-3)/part);
        let from:V=std::array::from_fn(|k|mid[k]+across[k]*(0.5*(x0+x1)-0.5*w)+along[k]*(0.5*(y0+y1)-0.5*h));
        (o,[from,across.map(|v|v/w),along.map(|v|v/h)])
    }).collect();
    of.iter().map(|o|frame[o]).collect()
}
/// A page of its own with a small grey picture, which the wanted one replaces.
fn page(g:&mut Data,like:usize)->Option<usize> {
    let mut row:[f32;8]=bytemuck::pod_read_unaligned(g.get("pages")?.get(32*like..32*like+32)?);
    let new=g["pages"].len()/32;
    if new+1>2048 {return None;}
    (row[0],row[1],row[3],row[7])=(0.,0.,0.,row[7].trunc());
    let mut part=Data::new();
    for k in ["vertices","indices","instances","batches","bank1","bank2","remove"] {part.insert(k.into(),Vec::with_capacity(64));} // with room: petals.rs
    part.insert("counts".into(),bytemuck::cast_slice(&[0u32,0,0,1,0,0,0,1]).to_vec());
    part.insert("bank0".into(),[128u8,128,128,255].repeat((0..8).map(|k|(super::page_pics::SIDE[0]>>k).pow(2)).sum()));
    part.insert("pages".into(),bytemuck::cast_slice(&row).to_vec());
    super::backend::piece::append_piece(g,part);
    Some(new)
}
/// Name of the picture and its page, for page_pics.rs; the text is for the log.
fn body(g:&mut Data,w:&Wish,(id,row):(usize,Row),pages:&mut BTreeMap<String,usize>)->Result<String,&'static str> {
    let forms=forms(g,&row).ok_or("faces of the body")?;
    let picked:Vec<Vec<usize>>=forms.iter().map(|f|f.wears(w,pages)).collect();
    // All forms by the line of the finest one, so that nothing jumps with the distance.
    let first:Vec<(V,f32)>=picked[0].iter().map(|&t|{let (m,n)=forms[0].face(&forms[0].ix[3*t..3*t+3]);(m,long(n))}).collect();
    if first.is_empty() {return Err("no face wears this part of the sheet");}
    // Leaves hang on the whole body, everything else has a line of its own.
    let line=if matches!(w.way,Way::Leaf(_)) {line(&forms[0].ix.chunks_exact(3).map(|t|{let (m,n)=forms[0].face(t);(m,long(n))}).collect::<Vec<_>>())} else {line(&first)};
    let way=match w.way {Way::Trunk(len)=>Way::Tree((std::f32::consts::TAU*line.thick/len).round().max(1.),len),other=>other};
    let old=number(&forms[0].own[forms[0].ix[3*picked[0][0]] as usize],3) as usize;
    let new=match pages.get(&w.name) {Some(&p)=>p,None=>{let p=page(g,old).ok_or("no room for a page")?;pages.insert(w.name.clone(),p);p}};
    let mut said=Vec::new();
    for (f,list) in forms.iter().zip(&picked) {
        let base=(g["vertices"].len()/32) as u32;
        let (mut made,mut more)=(HashMap::<(u32,[i32;2]),u32>::new(),Vec::<u8>::new());
        let leaves=if let Way::Leaf(part)=w.way {leaves(f,list,&line,part)} else {Vec::new()};
        for (n,&t) in list.iter().enumerate() {
            let c=&f.ix[3*t..3*t+3];
            let p=[0,1,2].map(|k|f.at[c[k] as usize]);
            let uv=match leaves.get(n) {
                Some([from,x,y])=>p.map(|v|{let q=sub(v,*from);[x,y].map(|d|q[0]*d[0]+q[1]*d[1]+q[2]*d[2])}),
                None=>lay(way,&line,p,f.face(c).1),
            };
            for k in 0..3 {
                let count=base+(more.len()/32) as u32;
                let i=*made.entry((c[k],uv[k].map(|v|(v*4096.).round() as i32))).or_insert_with(|| {
                    let mut b=f.own[c[k] as usize];
                    for (j,v) in [new as f32,uv[k][0],uv[k][1]].into_iter().enumerate() {b[12+4*j..16+4*j].copy_from_slice(&v.to_le_bytes());}
                    more.extend_from_slice(&b);
                    count
                });
                let at=4*(f.start+3*t+k);
                g.get_mut("indices").ok_or("indices")?[at..at+4].copy_from_slice(&i.to_le_bytes());
            }
        }
        g.get_mut("vertices").ok_or("vertices")?.extend(more);
        said.push(format!("{} of {}",list.len(),f.ix.len()/3));
    }
    Ok(format!("body {id}, worn {} times: {} faces on page {new}, {:.1} m high, {:.2} m thick",super::flat::wearers(g,&row),said.join(", "),line.high-line.low,2.*line.thick))
}
/// The shown kinds of bodies by the pages their finest form wears.
fn by_page(g:&Data)->HashMap<usize,Vec<(usize,Row)>> {
    let rows:Vec<Row>=bytemuck::pod_collect_to_vec(&g["instances"][..g["instances"].len()/96*96]);
    let gone:std::collections::HashSet<u32>=g.get("source_replacements").map(|b|bytemuck::pod_collect_to_vec::<u8,[u32;2]>(&b[..b.len()/8*8])).unwrap_or_default().into_iter().map(|p|p[0]).collect();
    let mut kinds:BTreeMap<usize,usize>=BTreeMap::new();
    for (id,r) in rows.iter().enumerate().filter(|(id,r)|r[23]==0. && !gone.contains(&(*id as u32))) {kinds.entry(r[15] as usize).or_insert(id);}
    let word=|k:&str,i:usize|g[k].get(4*i..4*i+4).map(|b|u32::from_le_bytes([b[0],b[1],b[2],b[3]]) as usize);
    let mut out:HashMap<usize,Vec<(usize,Row)>>=HashMap::new();
    for (batch,id) in kinds {
        let (Some(start),Some(a),Some(b))=(word("batches",4*batch),word("batches",4*batch+1),word("batches",4*batch+2)) else {continue;};
        let mut seen=std::collections::BTreeSet::new();
        for t in (start..start+a+b).step_by(3) {
            if let Some(p)=word("indices",t).and_then(|i|g["vertices"].get(32*i+12..32*i+16)) {seen.insert(f32::from_le_bytes([p[0],p[1],p[2],p[3]]) as usize);}
        }
        for p in seen {out.entry(p).or_default().push((id,rows[id]));}
    }
    out
}
/// One line of skins.txt on all bodies it names.
fn follow(g:&mut Data,w:&Wish,known:&mut Option<HashMap<usize,Vec<(usize,Row)>>>,pages:&mut BTreeMap<String,usize>)->Result<String,&'static str> {
    let n=match w.who {
        Who::Body(at)=>{let b=super::flat::body(g,&at).ok_or("no such body here")?;return body(g,w,b,pages);}
        Who::Page(n)=>n,
    };
    let all=known.get_or_insert_with(||by_page(g)).get(&n).cloned().ok_or("no body wears this page")?;
    let of=all.len();
    let done=all.into_iter().filter(|&b|body(g,w,b,pages).is_ok()).count();
    if done==0 {return Err("no body wears this part of the page");}
    Ok(format!("page {n}: {done} kinds of bodies of the {of} that wear it"))
}
pub(super) fn dress(d:&wgpu::Device,dir:&Path,g:&mut Data) {
    if crate::devtune::f32("skins_list",0.)>0.5 {list(g);}
    if crate::devtune::f32("skins",1.)<0.5 {return;}
    let (mut pages,mut known)=(BTreeMap::new(),None);
    let began=std::time::Instant::now();
    for folder in super::page_pics::folders(dir) {
        let Ok(text)=std::fs::read_to_string(folder.join("skins.txt")) else {continue;};
        for (n,l) in text.lines().enumerate().filter(|(_,l)|!l.trim().is_empty() && !l.trim_start().starts_with('#')) {
            let done=wish(l).ok_or("the line cannot be read").and_then(|w| {
                // Without its picture a body would turn grey.
                if !super::page_pics::has(dir,&format!("skin-{}",w.name)) {return Err("its picture is missing");}
                follow(g,&w,&mut known,&mut pages)
            });
            match done {
                Ok(t)=>eprintln!("winner: skins line {} of {}: {t}",n+1,folder.display()),
                Err(e)=>eprintln!("winner: skins line {} of {}: {e}, left",n+1,folder.display()),
            }
        }
    }
    if !pages.is_empty() {
        eprintln!("winner: skins: {} pictures, {:.0} ms before they are read",pages.len(),began.elapsed().as_secs_f32()*1e3);
        super::page_pics::skins(d,dir,g,&pages);
    }
}
/// Every shown body that stands in for one of the disc's plants, largest skin on the map first: box, wearers, and the parts of its sheet.
fn list(g:&Data) {
    let rows:Vec<Row>=bytemuck::pod_collect_to_vec(&g["instances"][..g["instances"].len()/96*96]);
    let named:HashMap<u32,u32>=g.get("source_replacements").map(|b|bytemuck::pod_collect_to_vec::<u8,[u32;2]>(&b[..b.len()/8*8])).unwrap_or_default().into_iter().map(|p|(p[1],p[0])).collect();
    let labels:Vec<&str>=g.get("instances.tsv").and_then(|t|std::str::from_utf8(t).ok()).unwrap_or("").lines().skip(1).collect();
    let mut kinds:BTreeMap<usize,(usize,usize)>=BTreeMap::new();
    for (id,r) in rows.iter().enumerate().filter(|(_,r)|r[23]==0.) {kinds.entry(r[15] as usize).or_insert((id,0)).1+=1;}
    let mut out=Vec::new();
    for (id,worn) in kinds.into_values() {
        let from=named.get(&(id as u32)).copied().unwrap_or(id as u32) as usize;
        let label=labels.get(from).map_or("",|l|l.split_once(char::is_whitespace).map_or("",|x|x.1)).replace('\t'," ");
        let Some(f)=forms(g,&rows[id]).and_then(|f|f.into_iter().next()) else {continue;};
        let mut parts:BTreeMap<(usize,[i32;2]),(f32,f32,f32)>=BTreeMap::new();
        for t in f.ix.chunks_exact(3) {
            let (m,n)=f.face(t);
            let uv=[4,5].map(|k|t.iter().map(|&i|number(&f.own[i as usize],k)).sum::<f32>()/3.);
            let p=parts.entry((number(&f.own[t[0] as usize],3) as usize,uv.map(|v|(v*20.).floor() as i32))).or_insert((0.,f32::MAX,f32::MIN));
            (p.0,p.1,p.2)=(p.0+long(n),p.1.min(m[2]),p.2.max(m[2]));
        }
        let whole:f32=parts.values().map(|p|p.0).sum();
        // Pictures laid over a body fill many places of their page: only painted ones are of interest.
        let mut parts:Vec<_>=parts.into_iter().filter(|p|p.1.0>0.02*whole).collect();
        parts.sort_by(|a,b|b.1.0.total_cmp(&a.1.0));
        let r=&rows[id];
        let text:Vec<String>=parts.iter().take(14).map(|((page,c),(a,z0,z1))|format!("{page}@{:.2},{:.2} {:.0}% #{} z {z0:.1}..{z1:.1}",c[0] as f32/20.,c[1] as f32/20.,100.*a/whole,colour(g,*page,*c).unwrap_or_default())).collect();
        out.push((whole*worn as f32,format!("body {id} ({label}) worn {worn}, {whole:.1} m2, box {:.2} {:.2} {:.2} {:.2} {:.2} {:.2}: {}",r[12],r[13],r[14],r[16],r[17],r[18],text.join(" | "))));
    }
    out.sort_by(|a,b|b.0.total_cmp(&a.0));
    for (_,t) in out.iter().take(60) {eprintln!("winner: skins list: {t}");}
}
/// The picture's colour in the middle of a twentieth.
fn colour(g:&Data,page:usize,c:[i32;2])->Option<String> {
    let row:[f32;8]=bytemuck::pod_read_unaligned(g.get("pages")?.get(32*page..32*page+32)?);
    let side=*super::page_pics::SIDE.get(row[0] as usize)?;
    let size:usize=(0..8).map(|k|4*(side>>k).pow(2)).sum();
    let [x,y]=c.map(|v|((v as f32+0.5)/20.).rem_euclid(1.));
    let at=row[1] as usize*size+4*((y*side as f32) as usize*side+(x*side as f32) as usize);
    let p=g.get(&format!("bank{}",row[0] as usize))?.get(at..at+3)?;
    Some(format!("{:02x}{:02x}{:02x}",p[0],p[1],p[2]))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_line_is_read() {
        let w=wish("1 2 3 .5 .5 .5 0 0 .2 .3 bark tree 3 2.5 # trunk").unwrap();
        assert!(w.name=="bark" && w.way==Way::Tree(3.,2.5) && w.part==[0.,0.,0.2,0.3]);
        assert!(wish("1 2 3").is_none());
        let w=wish("page 420 -9 -9 9 9 bark trunk 3").unwrap();
        assert!(w.who==Who::Page(420) && w.name=="bark" && w.way==Way::Trunk(3.) && w.part==[-9.,-9.,9.,9.]);
    }
    #[test]
    fn the_picture_runs_on_across_the_seam() {
        let ring:Vec<(V,f32)>=(0..64).map(|i|{let a=i as f32*0.1;([a.cos(),a.sin(),(i%8) as f32*0.5],1.)}).collect();
        let l=line(&ring);
        assert!((l.thick-1.).abs()<0.2 && l.out(1.,1.1)==0. && l.out(1.,3.)>1.);
        let uv=lay(Way::Tube(2.,1.),&l,[[-1.,0.05,0.],[-1.,-0.05,0.],[-1.,-0.05,1.]],[-1.,0.,0.]);
        assert!((uv[0][0]-uv[1][0]).abs()<0.1);
    }
}
