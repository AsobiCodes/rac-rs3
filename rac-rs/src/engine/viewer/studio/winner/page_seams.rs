//! Where one picture of the ground or the rock ends and the next begins, the two run into each other (host seams.rs, seams.wgsl). Here the
//! borders are found when a map is made and laid into the table `seams`:
//! - shared edges of two faces with different pictures, one of them new (page_pics.rs), that bend by less than 45 degrees, where the pictures
//!   the map came with go on into each other: a kerb, a joint or two colours side by side stay as sharp as the disc has them;
//! - the lines where bodies of rock and ground stand in one another (`ground_contact`).
//! RAC_TUNE ground_blend=1 (0 = off), ground_reach = metres to either side.
use super::backend::{Data,page_relief::ROW};
use super::page_pics::SIDE;
use rayon::prelude::*;
use std::{borrow::Cow,collections::HashMap};
type P=[f32;3];
type Uv=[f32;2];
/// Points of a picture that are looked at, metres from the border.
const DEEP:[f32;5]=[0.04,0.12,0.3,0.45,0.6];
const THUMB:usize=128;
const CELL:f32=1.;
/// More than this is left out, longest first.
const MOST:usize=120_000;
const PROBES:usize=12;
/// Metres of a border whose cells are looked for at once.
const PIECE:f32=4.;
/// Metres of borders in the table, nearly all rows of it come from their length.
const METRES:f32=80_000.;

fn sub(a:P,b:P)->P {std::array::from_fn(|i|a[i]-b[i])}
fn add(a:P,b:P,k:f32)->P {std::array::from_fn(|i|a[i]+b[i]*k)}
fn dot(a:P,b:P)->f32 {(0..3).map(|i|a[i]*b[i]).sum()}
fn cross(a:P,b:P)->P {[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
fn unit(a:P)->Option<P> {let l=dot(a,a).sqrt();(l>1e-6).then(||a.map(|x|x/l))}
fn f(b:&[u8],i:usize)->f32 {b.get(4*i..4*i+4).map_or(0.,|v|f32::from_le_bytes(v.try_into().unwrap()))}
/// No water, glass or lamps. Ground of one map has many materials (map 9, seen in its log: 14 and 13 mostly, with 1, 2, 3, 9, 10, 12, 23 beside
/// them), and plates stay sharp by their own pictures (`even`).
fn natural(kind:f32)->bool {!matches!(kind as u32,5|6|7|25)}
pub(super) fn on()->bool {super::backend::seams::on()}

/// The picture of a page at 128 x 128, from its bank.
fn thumb(g:&Data,page:usize)->Option<Vec<u8>> {
    let p=g.get("pages")?.get(32*page..32*page+32)?;
    let (bank,layer)=(f(p,0) as usize,f(p,1) as usize);
    let side=*SIDE.get(bank)?;
    let size:usize=(0..8).map(|i|4*(side>>i).pow(2)).sum();
    let skip=[0,2,3][bank];
    let (now,at)=(side>>skip,(0..skip).map(|i|4*(side>>i).pow(2)).sum::<usize>());
    let raw=g.get(&format!("bank{bank}"))?.get(layer*size+at..layer*size+at+4*now*now)?;
    Some((0..THUMB*THUMB).flat_map(|i|{let k=4*(i/THUMB*now/THUMB*now+i%THUMB*now/THUMB);[raw[k],raw[k+1],raw[k+2]]}).collect())
}
/// The pictures of the ground as the map came with them, before new ones are laid over them.
pub(super) fn before(g:&mut Data) {
    if !on() {return;}
    let n=g["pages"].len()/32;
    let mut out=Vec::new();
    for page in (0..n).filter(|&p|natural(f(&g["pages"],8*p+2))) {
        if let Some(t)=thumb(g,page) {out.extend_from_slice(&(page as u32).to_le_bytes());out.extend(t);}
    }
    g.insert("seam_old".into(),out);
}

struct Face {page:u32,body:u32,p:[P;3],uv:[Uv;3],n:P}
impl Face {
    fn middle(&self)->P {std::array::from_fn(|k|(self.p[0][k]+self.p[1][k]+self.p[2][k])/3.)}
    /// Steps of the picture for a metre in the plane of the face.
    fn steps(&self)->Option<[P;2]> {
        let (a,b)=(sub(self.p[1],self.p[0]),sub(self.p[2],self.p[0]));
        let (aa,ab,bb)=(dot(a,a),dot(a,b),dot(b,b));
        let gram=aa*bb-ab*ab;
        if gram<1e-10 {return None;}
        Some(std::array::from_fn(|c| {
            let (u,v)=(self.uv[1][c]-self.uv[0][c],self.uv[2][c]-self.uv[0][c]);
            std::array::from_fn(|k|(u*(bb*a[k]-ab*b[k])+v*(aa*b[k]-ab*a[k]))/gram)
        }))
    }
    /// The picture's place at a point of the plane and its steps along the line and into the face.
    fn along(&self,at:P,e:P,into:P)->Option<[[f32;3];2]> {
        let g=self.steps()?;
        Some(std::array::from_fn(|c|[self.uv[0][c]+dot(g[c],sub(at,self.p[0])),dot(g[c],e),dot(g[c],into)]))
    }
}
/// The most faces that are looked at (84 bytes each, their edges 96). Counted before one is made: every body stands in the packet once with
/// its triangles, but in the world as often as it is placed, plants thousands of times.
const FACES:usize=700_000;
/// The faces with ground or rock on them, as they stand in the world: of bodies that are placed once or are large, the rarest first (the
/// ground is there once). Leaves (cut out) never. Second: the faces of all bodies, third: those left out over the limit.
fn faces(g:&Data)->(Vec<Face>,usize,usize) {
    let (v,ix,b,pages)=(&g["vertices"],&g["indices"],&g["batches"],&g["pages"]);
    let good:Vec<bool>=pages.chunks_exact(32).map(|p|natural(f(p,2))).collect();
    let word=|b:&[u8],i:usize|b.get(4*i..4*i+4).map_or(0,|v|u32::from_le_bytes(v.try_into().unwrap()));
    let of=|t:usize|good.get(f(v,8*word(ix,t) as usize+3) as usize).copied().unwrap_or(false);
    let n=b.len()/16;
    let mut uses=vec![0u32;n];
    let live=|m:&[u8]|(f(m,23)>=0.).then(||f(m,15) as usize).filter(|&k|k<n);
    for k in g["instances"].chunks_exact(96).filter_map(live) {uses[k]+=1;}
    // For every body: its triangles of ground or rock and the box around it.
    let shape:Vec<(usize,Bounds)>=(0..n).into_par_iter().map(|k| {
        let mut all:Bounds=[[f32::MAX;3],[f32::MIN;3]];
        let mut had=0;
        if uses[k]==0 {return (0,all);}
        let start=word(b,4*k) as usize;
        for t in (0..word(b,4*k+1) as usize/3).map(|t|start+3*t).filter(|&t|of(t)) {
            had+=1;
            for j in 0..3 {let q=8*word(ix,t+j) as usize;for c in 0..3 {let x=f(v,q+c);all[0][c]=all[0][c].min(x);all[1][c]=all[1][c].max(x);}}
        }
        (had,all)
    }).collect();
    let mut rows:Vec<(u32,u32,&[u8])>=Vec::new();
    let mut total=0;
    for (body,m) in g["instances"].chunks_exact(96).enumerate() {
        let Some(k)=live(m) else {continue;};
        let (had,q)=&shape[k];
        total+=had;
        let large=||(0..3).any(|r|(0..3).map(|c|(f(m,4*r+c)*(q[1][c]-q[0][c])).abs()).sum::<f32>()>=LARGE);
        if *had>0 && (uses[k]==1 || large()) {rows.push((uses[k],body as u32,m));}
    }
    rows.sort_by_key(|r|(r.0,r.1));
    let (mut sum,mut over)=(0,0);
    rows.retain(|r|{let had=shape[f(r.2,15) as usize].0;let fits=sum+had<=FACES;if fits {sum+=had;} else {over+=had;}fits});
    let out=rows.par_iter().flat_map_iter(|&(_,body,m)| {
        let k=4*f(m,15) as usize;
        let (start,n)=(word(b,k) as usize,word(b,k+1) as usize/3);
        let good=&good;
        (0..n).filter_map(move |t| {
            let i:[usize;3]=std::array::from_fn(|j|8*word(ix,start+3*t+j) as usize);
            let page=f(v,i[0]+3) as usize;
            if !good.get(page).copied().unwrap_or(false) {return None;}
            let p=i.map(|q|std::array::from_fn(|r|(0..3).map(|c|f(m,4*r+c)*f(v,q+c)).sum::<f32>()+f(m,4*r+3)));
            let uv=i.map(|q|[f(v,q+4),f(v,q+5)]);
            let mut n=unit(cross(sub(p[1],p[0]),sub(p[2],p[0])))?;
            // Out of the body: the side its own normals look to.
            let own:P=std::array::from_fn(|r|(0..3).map(|c|f(m,4*r+c)*i.iter().map(|q|f32::from(v[4*q+28+c] as i8)).sum::<f32>()).sum());
            if dot(own,n)<0. {n=n.map(|x|-x);}
            Some(Face{page:page as u32,body,p,uv,n})
        })
    }).collect();
    (out,total,over)
}
/// A border: its ends, and for either page the picture's place at the first end, its steps along the line and into its own face, and the way into it.
struct Line {ends:[P;2],pages:[u32;2],map:[[[f32;3];2];2],into:[P;2],contact:bool}
fn long(l:&Line)->f32 {let d=sub(l.ends[1],l.ends[0]);dot(d,d).sqrt()}

fn shared(faces:&[Face],new:&[bool])->Vec<Line> {
    let place=|p:P|p.map(|x|(x*200.).round() as i32);
    let mut edges:Vec<([i32;3],[i32;3],u32,u8)>=faces.par_iter().enumerate().flat_map_iter(|(i,q)|(0..3).filter_map(move |k| {
        let (a,b)=(place(q.p[k]),place(q.p[(k+1)%3]));
        (a!=b).then(||(a.min(b),a.max(b),i as u32,k as u8))
    })).collect();
    edges.par_sort_unstable();
    let mut out=Vec::new();
    for run in edges.chunk_by(|a,b|a.0==b.0 && a.1==b.1) {
        let mut had:Vec<(u32,u32)>=Vec::new();
        for (i,a) in run.iter().take(32).enumerate() {for b in run.iter().take(32).skip(i+1) {
            let (x,y)=(&faces[a.2 as usize],&faces[b.2 as usize]);
            let pair=(x.page.min(y.page),x.page.max(y.page));
            let fresh=|p:u32|new.get(p as usize).copied().unwrap_or(false);
            if x.page==y.page || dot(x.n,y.n).abs()<0.7 || !(fresh(x.page)||fresh(y.page)) || had.contains(&pair) {continue;}
            had.push(pair);
            let ends=[x.p[a.3 as usize],x.p[(a.3 as usize+1)%3]];
            let Some(e)=unit(sub(ends[1],ends[0])) else {continue;};
            let way=|q:&Face| {let d=sub(q.middle(),ends[0]);unit(add(d,e,-dot(d,e)))};
            let (Some(p),Some(q))=(way(x),way(y)) else {continue;};
            // Two sheets folded onto one another are no neighbours.
            if dot(p,q)>-0.5 {continue;}
            if let (Some(m),Some(n))=(x.along(ends[0],e,p),y.along(ends[0],e,q)) {out.push(Line{ends,pages:[x.page,y.page],map:[m,n],into:[p,q],contact:false});}
        }}
    }
    out
}
/// Where the edge of one triangle goes through the other.
fn through(a:P,b:P,t:&Face)->Option<P> {
    let (da,db)=(dot(t.n,sub(a,t.p[0])),dot(t.n,sub(b,t.p[0])));
    if da*db>0. || (da-db).abs()<1e-7 {return None;}
    let x=add(a,sub(b,a),da/(da-db));
    let side:[f32;3]=std::array::from_fn(|k|dot(t.n,cross(sub(t.p[(k+1)%3],t.p[k]),sub(x,t.p[k]))));
    (side.iter().all(|&s|s>=-1e-6) || side.iter().all(|&s|s<=1e-6)).then_some(x)
}
/// Stones and plants keep their outline: only bodies of this length or more run into the ground.
const LARGE:f32=4.;
/// Seconds the search may take, and the most lines it hands on: what is over is left out and said in the log.
const SECONDS:f32=0.25;
const LINES:usize=2*MOST;
type Bounds=[P;2];
fn around(q:&Face)->Bounds {[std::array::from_fn(|k|q.p.iter().map(|p|p[k]).fold(f32::MAX,f32::min)),std::array::from_fn(|k|q.p.iter().map(|p|p[k]).fold(f32::MIN,f32::max))]}
/// Boxes in boxes over faces. It takes two rows a face however large the faces are (a grid took 30 GB for the ground sheets of map 9).
struct Tree {nodes:Vec<(Bounds,u32,u32)>,order:Vec<u32>}
impl Tree {
    const LEAF:usize=4;
    fn new(faces:&[Face],mut order:Vec<u32>)->Self {
        let mut nodes=Vec::with_capacity(order.len());
        let bounds:Vec<Bounds>=faces.par_iter().map(around).collect();
        // (node, first, end) still to be cut in two; the second half of a node stands behind the first.
        let mut open=vec![(0usize,0usize,order.len())];
        nodes.push(([[0.;3];2],0,0));
        while let Some((at,a,b))=open.pop() {
            let mut all:Bounds=[[f32::MAX;3],[f32::MIN;3]];
            for &i in &order[a..b] {let q=&bounds[i as usize];for k in 0..3 {all[0][k]=all[0][k].min(q[0][k]);all[1][k]=all[1][k].max(q[1][k]);}}
            if b-a<=Self::LEAF {nodes[at]=(all,a as u32,(b-a) as u32);continue;}
            let d=sub(all[1],all[0]);
            let k=(0..3).max_by(|&x,&y|d[x].total_cmp(&d[y])).unwrap_or(0);
            let half=(b-a)/2;
            let mid=|i:&u32|{let q=&bounds[*i as usize];q[0][k]+q[1][k]};
            order[a..b].select_nth_unstable_by(half,|x,y|mid(x).total_cmp(&mid(y)));
            let next=nodes.len();
            nodes.extend([([[0.;3];2],0,0);2]);
            nodes[at]=(all,next as u32,0);
            open.extend([(next,a,a+half),(next+1,a+half,b)]);
        }
        Self{nodes,order}
    }
    /// Every face whose box touches the box of `q` and its plane.
    fn near(&self,q:&Face,stack:&mut Vec<u32>,mut found:impl FnMut(u32)) {
        let own=around(q);
        stack.clear();
        stack.push(0);
        while let Some(i)=stack.pop() {
            let (b,first,n)=&self.nodes[i as usize];
            if (0..3).any(|k|b[0][k]>own[1][k] || b[1][k]<own[0][k]) {continue;}
            let middle:P=std::array::from_fn(|k|(b[0][k]+b[1][k])/2.);
            if dot(q.n,sub(middle,q.p[0])).abs()>(0..3).map(|k|q.n[k].abs()*(b[1][k]-b[0][k])/2.).sum::<f32>()+0.01 {continue;}
            if *n==0 {if self.order.len()>Self::LEAF {stack.extend([*first,*first+1]);}} else {for &f in &self.order[*first as usize..(*first+*n) as usize] {found(f);}}
        }
    }
}
/// The line in which two faces of two bodies cut each other.
fn meet(x:&Face,y:&Face)->Option<Line> {
    if x.body==y.body || x.page==y.page || dot(x.n,y.n).abs()>0.985 {return None;}
    let mut hit:Vec<P>=(0..3).filter_map(|k|through(x.p[k],x.p[(k+1)%3],y)).chain((0..3).filter_map(|k|through(y.p[k],y.p[(k+1)%3],x))).collect();
    if hit.len()<2 {return None;}
    let axis=cross(x.n,y.n);
    hit.sort_by(|p,q|dot(axis,*p).total_cmp(&dot(axis,*q)));
    let ends=[hit[0],hit[hit.len()-1]];
    let d=sub(ends[1],ends[0]);
    if dot(d,d)<0.0016 {return None;}
    let e=unit(d)?;
    let way=|q:&Face,o:&Face| {let w=cross(e,q.n);unit(if dot(w,o.n)<0. {w.map(|v|-v)} else {w})};
    let (p,q)=(way(x,y)?,way(y,x)?);
    Some(Line{ends,pages:[x.page,y.page],map:[x.along(ends[0],e,p)?,y.along(ends[0],e,q)?],into:[p,q],contact:true})
}
/// The lines, and how many faces were not looked at because the time or the room was over.
fn contacts(faces:&[Face],new:&[bool],seconds:f32)->(Vec<Line>,usize) {
    use std::sync::atomic::{AtomicUsize,Ordering::Relaxed};
    let began=std::time::Instant::now();
    let mut size:HashMap<u32,Bounds>=HashMap::new();
    for q in faces.iter() {
        let s=size.entry(q.body).or_insert([[f32::MAX;3],[f32::MIN;3]]);
        for p in &q.p {for k in 0..3 {s[0][k]=s[0][k].min(p[k]);s[1][k]=s[1][k].max(p[k]);}}
    }
    let list:Vec<u32>=(0..faces.len() as u32).filter(|&i|{let q=&faces[i as usize];size.get(&q.body).is_some_and(|s|(0..3).any(|k|s[1][k]-s[0][k]>=LARGE))}).collect();
    if list.is_empty() {return Default::default();}
    let fresh=|p:u32|new.get(p as usize).copied().unwrap_or(false);
    let tree=Tree::new(faces,list.clone());
    let (had,missed)=(AtomicUsize::new(0),AtomicUsize::new(0));
    let out=list.par_iter().fold(||(Vec::new(),Vec::new()),|(mut out,mut stack),&i| {
        if had.load(Relaxed)>=LINES || began.elapsed().as_secs_f32()>seconds {missed.fetch_add(1,Relaxed);return (out,stack);}
        let (x,n)=(&faces[i as usize],out.len());
        tree.near(x,&mut stack,|j|if j>i && (fresh(x.page)||fresh(faces[j as usize].page)) && let Some(l)=meet(x,&faces[j as usize]) {out.push(l);});
        had.fetch_add(out.len()-n,Relaxed);
        (out,stack)
    }).map(|r|r.0).reduce(Vec::new,|mut a,mut b|{a.append(&mut b);a});
    (out,missed.into_inner())
}
/// Pairs of pages whose pictures, as the map came with them, go on into each other: like colours near the border, and no line along it.
fn even(lines:&[Line],old:&HashMap<u32,Cow<[u8]>>)->HashMap<(u32,u32),(bool,f32)> {
    let mut sums:HashMap<(u32,u32),(f32,[[P;5];2])>=HashMap::new();
    for l in lines {
        let turn=usize::from(l.pages[0]>l.pages[1]);
        let w=long(l);
        let s=sums.entry((l.pages[turn],l.pages[1-turn])).or_default();
        s.0+=w;
        for h in 0..2 {
            let Some(t)=old.get(&l.pages[h]) else {continue;};
            for (k,deep) in DEEP.iter().enumerate() {for i in 0..8 {
                let at:[usize;2]=std::array::from_fn(|c|{let m=l.map[h][c];let u=m[0]+m[1]*w*(i as f32+0.5)/8.+m[2]*deep;((u-u.floor())*THUMB as f32) as usize%THUMB});
                let p=&t[3*(at[1]*THUMB+at[0])..];
                for c in 0..3 {s.1[h^turn][k][c]+=f32::from(p[c])*w/8.;}
            }}
        }
    }
    sums.into_iter().map(|(k,(w,s))| {
        let s=s.map(|h|h.map(|c|c.map(|v|v/w.max(1e-6))));
        let off=|a:P,b:P|(0..3).map(|c|(a[c]-b[c]).abs()).sum::<f32>()/3.;
        let apart=(0..5).map(|i|off(s[0][i],s[1][i])).fold(0f32,f32::max);
        let joint=(0..2).map(|h|off(s[h][0],std::array::from_fn(|c|(s[h][2][c]+s[h][3][c])/2.))).fold(0f32,f32::max);
        (k,(apart<14. && joint<9.,w))
    }).collect()
}
/// A direction in 20 bits.
fn way(v:P)->u32 {
    let l=v.iter().map(|x|x.abs()).sum::<f32>().max(1e-9);
    let mut q=[v[0]/l,v[1]/l];
    if v[2]<0. {q=[(1.-q[1].abs()).copysign(q[0]),(1.-q[0].abs()).copysign(q[1])];}
    let c=q.map(|x|((x+1.)*511.5).round().clamp(0.,1023.) as u32);
    c[0]|c[1]<<10
}
fn key(c:[i32;3])->u32 {let q=c.map(|v|(v+1024) as u32);(q[0]&2047)|(q[1]&2047)<<11|(q[2]&1023)<<22}
fn slot(key:u32)->usize {(key.wrapping_mul(2_654_435_769)>>8) as usize}
/// The line of every page: whether it has borders (over 4).
fn marks(lines:&[Line])->Vec<[f32;4]> {
    let mut out=vec![[0.,0.,0.,1.];2048];
    for l in lines {for p in l.pages {if let Some(o)=out.get_mut(p as usize) {o[3]=9.;}}}
    out
}
/// Header, pages, cells, lists, borders, as seams.wgsl reads them.
fn table(lines:&[Line],marks:Vec<[f32;4]>,reach:f32)->Vec<u8> {
    let mut near:Vec<(u32,u32,u32)>=lines.par_iter().enumerate().flat_map_iter(|(i,l)| {
        let [a,b]=l.ends;
        let far=if l.contact {reach.min(0.5)} else {reach};
        let e=sub(b,a);let ee=dot(e,e).max(1e-9);
        // The box of a long slanting border holds a million cells, the boxes of its pieces a few each.
        let n=(ee.sqrt()/PIECE).ceil().max(1.) as usize;
        let mut cells:Vec<[i32;3]>=(0..n).flat_map(|j| {
            let (a,b)=(add(a,e,j as f32/n as f32),add(a,e,(j+1) as f32/n as f32));
            let lo:[i32;3]=std::array::from_fn(|k|((a[k].min(b[k])-far)/CELL).floor() as i32);
            let hi:[i32;3]=std::array::from_fn(|k|((a[k].max(b[k])+far)/CELL).floor() as i32);
            (lo[0]..=hi[0]).flat_map(move |x|(lo[1]..=hi[1]).flat_map(move |y|(lo[2]..=hi[2]).map(move |z|[x,y,z])))
        }).collect();
        cells.sort_unstable();
        cells.dedup();
        cells.into_iter().filter_map(move |c| {
            let r=sub(c.map(|v|(v as f32+0.5)*CELL),a);
            let d=add(r,e,-(dot(r,e)/ee).clamp(0.,1.));
            let d=dot(d,d).sqrt();
            (d<=far+0.866*CELL).then(||(key(c),(d*1000.) as u32,i as u32))
        })
    }).collect();
    near.par_sort_unstable();
    let runs:Vec<&[(u32,u32,u32)]>=near.chunk_by(|a,b|a.0==b.0).collect();
    let mut size=(2*runs.len()).next_power_of_two().max(16);
    let cells=loop {
        let mut cells=vec![[0u32;4];size];
        let mut first=0;
        let fits=runs.iter().all(|r| {
            // A crowded corner: the nearest ones.
            let n=r.len().min(24) as u32;
            let row=[r[0].0,first,n,0];
            first+=n;
            (0..PROBES).any(|i| {let c=&mut cells[(slot(r[0].0)+i)&(size-1)];let free=c[2]==0;if free {*c=row;}free})
        });
        if fits || size>1<<22 {break cells;}
        size*=2;
    };
    let mut list:Vec<u32>=runs.iter().flat_map(|r|r.iter().take(24).map(|x|x.2)).collect();
    list.resize(list.len().next_multiple_of(4).max(4),0);
    let at=2+marks.len()+cells.len();
    let mut out:Vec<[u32;4]>=vec![[1,cells.len() as u32-1,at as u32,(at+list.len()/4) as u32],[reach,CELL,0.8,0.3].map(f32::to_bits)];
    out.extend(marks.iter().map(|t|t.map(f32::to_bits)));
    out.extend(cells);
    out.extend(list.chunks_exact(4).map(|c|[c[0],c[1],c[2],c[3]]));
    for l in lines {
        let e=unit(sub(l.ends[1],l.ends[0])).unwrap_or([1.,0.,0.]);
        let word=|h:usize|l.pages[h]|u32::from(l.contact)<<11|way(l.into[1-h])<<12;
        for h in 0..2 {let p=l.ends[h].map(f32::to_bits);out.push([p[0],p[1],p[2],word(h)]);}
        for h in 0..2 {for m in l.map[h] {
            let g=add(e.map(|x|x*m[1]),l.into[1-h],m[2]);
            out.push([g[0],g[1],g[2],m[0]-m[0].floor()].map(f32::to_bits));
        }}
    }
    bytemuck::cast_slice(&out).to_vec()
}
/// Keeps the borders within `MOST` and `METRES`: those of the ground's own faces first, then the longest. How many went.
fn shorten(lines:&mut Vec<Line>)->usize {
    let n=lines.len();
    // The longest of all belong to sheets nobody stands on.
    lines.retain(|l|long(l)<1000.);
    if lines.len()>MOST || lines.iter().map(long).sum::<f32>()>METRES {
        lines.sort_by(|a,b|a.contact.cmp(&b.contact).then(long(b).total_cmp(&long(a))));
        let mut sum=0.;
        let most=lines.iter().take(MOST).take_while(|l|{sum+=long(l);sum<=METRES}).count();
        lines.truncate(most);
    }
    n-lines.len()
}
/// After all pictures and pieces are in the packet, before it goes to the card.
pub(super) fn build(g:&mut Data) {
    let old=g.remove("seam_old").unwrap_or_default();
    if !on() {return;}
    let began=std::time::Instant::now();
    let mut new=vec![false;g["pages"].len()/32];
    for r in g.get("relief_rows").map_or(&[][..],Vec::as_slice).chunks_exact(ROW) {if let Some(n)=new.get_mut(u32::from_le_bytes(r[..4].try_into().unwrap()) as usize) {*n=true;}}
    if !new.contains(&true) {return;}
    let mut old:HashMap<u32,Cow<[u8]>>=old.chunks_exact(4+3*THUMB*THUMB).map(|c|(u32::from_le_bytes(c[..4].try_into().unwrap()),Cow::Borrowed(&c[4..]))).collect();
    let (faces,total,far)=faces(g);
    if far>0 {eprintln!("ground: {far} faces of bodies placed often are not looked at, more than {FACES}");}
    let mut lines=shared(&faces,&new);
    for l in &lines {for p in l.pages {if !old.contains_key(&p) && let Some(t)=thumb(g,p as usize) {old.insert(p,t.into());}}}
    let pairs=even(&lines,&old);
    let all=(lines.len(),lines.iter().map(long).sum::<f32>());
    lines.retain(|l|pairs[&(l.pages[0].min(l.pages[1]),l.pages[0].max(l.pages[1]))].0);
    let ground=(lines.len(),lines.iter().map(long).sum::<f32>());
    let mut missed=0;
    if crate::devtune::f32("ground_contact",1.)>0.5 {let (c,m)=contacts(&faces,&new,SECONDS);lines.extend(c);missed=m;}
    let stand=(lines.len()-ground.0,lines[ground.0..].iter().map(long).sum::<f32>());
    let over=shorten(&mut lines);
    if missed+over>0 {eprintln!("ground: LEFT OUT {over} borders over the limit, {missed} faces not looked at for bodies that meet");}
    if crate::devtune::f32("ground_log",0.)>0.5 {
        let mut p:Vec<_>=pairs.iter().collect();
        p.sort_by(|a,b|b.1.1.total_cmp(&a.1.1));
        for (k,v) in p {eprintln!("GROUND pages {} {} {:.0} m {}",k.0,k.1,v.1,if v.0 {"mixed"} else {"sharp"});}
    }
    let marks=marks(&lines);
    let bytes=table(&lines,marks,crate::devtune::f32("ground_reach",0.9).clamp(0.1,2.));
    eprintln!("ground: {} of {total} faces, {} borders ({:.0} m) with new pictures, {} mixed ({:.0} m), {} lines where bodies meet ({:.0} m), {:.1} MB, {:.2} s",
        faces.len(),all.0,all.1,ground.0,ground.1,stand.0,stand.1,bytes.len() as f32/1e6,began.elapsed().as_secs_f32());
    g.insert("seams".into(),bytes);
}

#[cfg(test)]
mod tests {
    use super::*;
    fn face(body:u32,p:[P;3])->Face {
        let n=unit(cross(sub(p[1],p[0]),sub(p[2],p[0]))).unwrap();
        Face{page:body,body,p,uv:[[0.,0.],[1.,0.],[0.,1.]],n}
    }
    #[test]
    fn one_face_of_100_km_is_no_trouble() {
        // Slanted, so that its box is a cube of 100 km; 40 000 walls of 8 m on it and as many far below.
        let mut all=vec![face(0,[[-5e4,-5e4,-5e4],[5e4,-5e4,0.],[-5e4,5e4,0.]])];
        for i in 0..80_000u32 {
            let (x,y)=((i/2%200) as f32*10.-9000.,(i/400) as f32*10.-9000.);
            let z=(x+5e4)*0.5+(y+5e4)*0.5-5e4-if i%2==0 {4.} else {100.};
            all.push(face(i+1,[[x,y,z],[x+8.,y,z],[x,y,z+16.]]));
        }
        let began=std::time::Instant::now();
        let (lines,missed)=contacts(&all,&vec![true;all.len()],60.);
        eprintln!("{} lines, {:.2} s",lines.len(),began.elapsed().as_secs_f32());
        assert!(missed==0 && lines.len()==40_000 && lines.iter().all(|l|l.pages.contains(&0)),"{} lines, {missed} missed",lines.len());
        assert!(contacts(&all,&vec![true;all.len()],0.).1>0,"the time is a limit");
        let marks=marks(&lines);
        assert!(table(&lines,marks,0.9).len()<100_000_000);
    }
    #[test]
    fn a_long_border_is_in_every_cell_along_it_and_nowhere_else() {
        let l=Line{ends:[[0.;3],[300.,300.,300.]],pages:[1,2],map:[[[0.;3];2];2],into:[[1.,-1.,0.],[-1.,1.,0.]],contact:false};
        let t=table(&[l],vec![[0.;4];2048],0.9);
        let words:&[[u32;4]]=bytemuck::cast_slice(&t);
        let cells=words[2+2048..words[0][2] as usize].iter().filter(|c|c[2]>0).count();
        assert!((3000..7000).contains(&cells),"{cells}");
    }
    #[test]
    fn a_plant_placed_often_is_counted_and_not_made() {
        let fl=|x:&[f32]|x.iter().flat_map(|v|v.to_le_bytes()).collect::<Vec<u8>>();
        let mut g=Data::new();
        g.insert("pages".into(),fl(&[0.;8]));
        g.insert("vertices".into(),fl(&[0.,0.,0.,0.,0.,0.,0.,0.,8.,0.,0.,0.,1.,0.,0.,0.,0.,8.,0.,0.,0.,1.,0.,0.]));
        g.insert("indices".into(),(0..60_000u32).flat_map(|i|(i%3).to_le_bytes()).collect());
        // The plant has 20 000 faces and stands there 50 000 times, the ground has one: a thousand million faces, one is made beside 34 plants.
        g.insert("batches".into(),[0u32,60_000,0,0,0,3,0,0].iter().flat_map(|v|v.to_le_bytes()).collect());
        let row=|k:f32|{let mut m=[0f32;24];m[0]=1.;m[5]=1.;m[10]=1.;m[15]=k;m};
        g.insert("instances".into(),(0..=50_000).flat_map(|i|fl(&row(if i==7 {1.} else {0.}))).collect());
        let (made,all,over)=faces(&g);
        assert_eq!((made.len(),all,over),(680_001,1_000_000_001,999_320_000));
        assert_eq!(made[0].body,7);
    }
}
