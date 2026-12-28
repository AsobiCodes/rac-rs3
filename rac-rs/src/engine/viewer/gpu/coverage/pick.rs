//! RAC_PICK=FIELD:X,Y;X,Y..[/FIELD:..] (shares of the picture): find-out switch. What of the packet lies under these places at that
//! field, from the eye outwards, with class, piece, the triangles of its forms and their switch depths; and how many placements of each
//! class stand on which form.
use super::sources::Packet;
mod layers;
struct Ask {field:u64,at:Vec<[f32;2]>}
fn asks()->&'static [Ask] {
    static ASK:crate::serve::PerOrder<Vec<Ask>>=crate::serve::PerOrder::new();
    ASK.get_or_init(||std::env::var("RAC_PICK").unwrap_or_default().split('/').filter_map(|v|{
        let (field,list)=v.split_once(':')?;
        Some(Ask{field:field.parse().ok()?,at:list.split(';').filter_map(|p|{let (x,y)=p.split_once(',')?;Some([x.parse().ok()?,y.parse().ok()?])}).collect()})
    }).collect())
}
/// The packet's own geometry, kept only while the switch is set.
#[derive(Default)]
pub(super) struct Kept {v:Vec<[f32;8]>,ix:Vec<u32>,batches:Vec<[u32;4]>,pages:Vec<[f32;8]>,done:usize,layers:Option<layers::Writes>}
impl Kept {
    pub(super) fn keep(data:&scene_winner::Data)->Self {
        if asks().is_empty() {return Self::default();}
        let get=|k:&str|data.get(k).map_or(&[][..],|v|&v[..]);
        Self{v:get("vertices").chunks_exact(32).map(bytemuck::pod_read_unaligned).collect(),ix:get("indices").chunks_exact(4).map(bytemuck::pod_read_unaligned).collect(),
            batches:get("batches").chunks_exact(16).map(bytemuck::pod_read_unaligned).collect(),
            pages:get("pages").chunks_exact(32).map(bytemuck::pod_read_unaligned).collect(),done:0,
            layers:(crate::devtune::f32("pick_layers",0.)>0.5).then(Default::default)}
    }
}
type V=[f32;3];
fn sub(a:V,b:V)->V {std::array::from_fn(|i|a[i]-b[i])}
fn dot(a:V,b:V)->f32 {a[0]*b[0]+a[1]*b[1]+a[2]*b[2]}
fn cross(a:V,b:V)->V {[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
fn hit(o:V,d:V,[a,b,c]:[V;3])->Option<(f32,V)> {
    let (e,f)=(sub(b,a),sub(c,a));
    let p=cross(d,f);
    let det=dot(e,p);
    if det.abs()<1e-12 {return None;}
    let t=sub(o,a);
    let u=dot(t,p)/det;
    let q=cross(t,e);
    let v=dot(d,q)/det;
    let s=dot(f,q)/det;
    let n=cross(e,f);
    let l=dot(n,n).sqrt().max(1e-20);
    (u>=0. && v>=0. && u+v<=1. && s>0.05).then_some((s,n.map(|x|x/l)))
}
impl Packet {
    pub(in crate::viewer) fn pick(&mut self,eye:V,[right,up,forward]:[V;3],tan:[f32;2]) {
        let field=crate::serve::rel(crate::viewer::framecsv::FIELD.load(std::sync::atomic::Ordering::Relaxed));
        let Some(a)=asks().get(self.kept.done).filter(|a|field>=a.field) else{return};
        self.kept.done+=1;
        let class=super::error::classes(self);
        eprintln!("PICK field {field} eye {eye:?} forward {forward:?}");
        for at in &a.at {
            let (x,y)=((2.*at[0]-1.)*tan[0],(1.-2.*at[1])*tan[1]);
            let ray=std::array::from_fn(|i|forward[i]+right[i]*x+up[i]*y);
            if let Some(writes)=&self.kept.layers {layers::report(self,writes,eye,ray,*at,&class);}
            else {self.pick_one(eye,ray,*at,&class);}
        }
        if self.kept.layers.is_some(){return;}
        let mut n:std::collections::BTreeMap<&str,[usize;4]>=Default::default();
        for (id,m) in self.rows.iter().enumerate().filter(|(id,_)|self.picked(*id)) {
            let c=sub([m[12],m[13],m[14]],eye);
            let reach=(0..3).map(|i|forward[i].abs()*m[16+i]).sum::<f32>();
            let z=dot(forward,c);
            if z+reach<0. || dot(right,c).abs()>(z+reach)*tan[0]+m[16]+m[17]+m[18] {continue;}
            let e=n.entry(&class[id]).or_default();
            if m[22]<2. {e[3]+=1;} else {e[usize::from(z-reach>=m[20])+usize::from(z-reach>=m[21])]+=1;}
        }
        eprintln!("PICK forms in view, class: [near, middle, far of the packet; one form only]: {n:?}");
    }
    fn picked(&self,id:usize)->bool {
        self.rows[id][23]>=0. && !self.replaced.contains_key(&id) && !self.hidden.contains(&(id as u32)) && !self.away.hides(id as u32)
    }
    fn pick_one(&self,eye:V,d:V,at:[f32;2],class:&[String]) {
        let g=&self.kept;
        let mut found:Vec<(f32,usize,usize,V)>=Vec::new();
        for (id,m) in self.rows.iter().enumerate() {
            let place=|i:u32|->V {let p=&g.v[i as usize];std::array::from_fn(|r|(0..3).map(|c|m[4*r+c]*p[c]).sum::<f32>()+m[4*r+3])};
            let c=sub([m[12],m[13],m[14]],eye);
            let r=(m[16]*m[16]+m[17]*m[17]+m[18]*m[18]).sqrt()+0.1;
            let off=cross(c,d);
            if dot(off,off)>r*r*dot(d,d) {continue;}
            let Some(&[start,s,l,_])=g.batches.get(m[15] as usize) else{continue};
            let Some(list)=g.ix.get(start as usize..(start+s+l) as usize) else{continue};
            let best=list.chunks_exact(3).enumerate().filter_map(|(n,t)|hit(eye,d,[place(t[0]),place(t[1]),place(t[2])]).map(|h|(h.0,n,h.1))).min_by(|a,b|a.0.total_cmp(&b.0));
            if let Some((s,n,normal))=best {found.push((s,id,start as usize+3*n,normal));}
        }
        found.sort_by(|a,b|a.0.total_cmp(&b.0));
        eprintln!("PICK {at:?}: {} placements",found.len());
        for &(s,id,tri,n) in found.iter().take(9) {
            let m=&self.rows[id];
            let k=m[15] as usize;
            let size:Vec<u32>=(k..k+(m[22] as usize).max(1)).filter_map(|k|g.batches.get(k)).map(|b|(b[1]+b[2])/3).collect();
            let v=&g.v[g.ix[tri] as usize];
            // Texels per metre here: the page's side by the corners of the picture and of the face.
            let side=g.pages.get(v[3] as usize).map_or(0.,|p|match p[0] as i32 {0=>128.,1=>512.,2=>1280.,_=>0.});
            let face:Vec<(V,[f32;2])>=(0..3).map(|j|{let p=&g.v[g.ix[tri+j] as usize];
                (std::array::from_fn(|r|(0..3).map(|c|m[4*r+c]*p[c]).sum::<f32>()+m[4*r+3]),[p[4],p[5]])}).collect();
            let (e,f)=(cross(sub(face[1].0,face[0].0),sub(face[2].0,face[0].0)),[0,1].map(|j|[face[1].1[j]-face[0].1[j],face[2].1[j]-face[0].1[j]]));
            let dense=side*((f[0][0]*f[1][1]-f[0][1]*f[1][0]).abs()/dot(e,e).sqrt().max(1e-9)).sqrt();
            let point:V=std::array::from_fn(|i|eye[i]+d[i]*s);
            let piece=self.pal.iter().find(|p|*p.1==id).map(|p|*p.0);
            let key=self.layers.values().flatten().find(|p|*p.1==id).map(|p|*p.0);
            eprintln!("PICK   depth {s:.2} at {point:.2?} normal {n:.2?} id {id} {} pal {piece:?} place,mesh,piece {key:?} shown {} replaced by {:?} batch {k} triangles {size:?} from {:.0} {:.0} page {} of {side}, {dense:.0} texels a metre, uv {:.3?} box {:.1?} {:.1?}",
                class[id],self.picked(id),self.replaced.get(&id),m[20],m[21],v[3],&v[4..6],&m[12..15],&m[16..19]);
            let why=self.layers.iter().find_map(|(name,l)|l.iter().find(|p|*p.1==id).map(|p|(name,p.0.0)))
                .and_then(|(name,j)|self.order.iter().position(|n|n==name).and_then(|i|self.routes.get(i)).and_then(|r|r.get(j)));
            // Everything of this body within 30 cm of its first surface.
            let place=|i:u32|->V {let p=&g.v[i as usize];std::array::from_fn(|r|(0..3).map(|c|m[4*r+c]*p[c]).sum::<f32>()+m[4*r+3])};
            let Some(&[start,a,b,_])=g.batches.get(k) else{continue};
            let mut near:Vec<String>=Vec::new();
            for (n,t) in g.ix[start as usize..(start+a+b) as usize].chunks_exact(3).enumerate() {
                let Some((z,nn))=hit(eye,d,[place(t[0]),place(t[1]),place(t[2])]) else{continue};
                if (z-s).abs()>0.3 {continue;}
                near.push(format!("{z:.4} m page {} face {n}{} normal {nn:.2?} corners {:.3?}",g.v[t[0] as usize][3],if 3*n>=a as usize {" cut"} else {""},t.iter().map(|&i|place(i)).collect::<Vec<_>>()));
            }
            near.sort();
            eprintln!("PICK     route {why:?} {}",near.join(" | "));
        }
    }
    /// The picture coordinates of the game's own pieces in the packet against those of the game's mesh, corner by corner.
    pub(super) fn corners(&self,layers:&crate::viewer::gpu::p5::LayerSet,s:&crate::viewer::Scene) {
        let g=&self.kept;
        if g.v.is_empty() || g.layers.is_some() {return;}
        let mut sum=[0usize;3];
        for &(tie,piece) in layers.tie_pieces() {
            let (Some(&id),Some(r))=(self.pal.get(&piece),s.tie_vranges.get(tie)) else{continue};
            let m=&self.rows[id];
            let own=&s.tie_verts[r[0].clone()];
            let base=&s.tie_base[r[0].clone()];
            let Some(&[start,a,b,_])=g.batches.get(m[15] as usize) else{continue};
            let ix:std::collections::BTreeSet<u32>=g.ix[start as usize..(start+a+b) as usize].iter().copied().collect();
            let mut bad=0;
            for i in ix {
                let v=&g.v[i as usize];
                let p:V=std::array::from_fn(|r|(0..3).map(|c|m[4*r+c]*v[c]).sum::<f32>()+m[4*r+3]);
                let near:Vec<[f32;2]>=base.iter().zip(own).filter(|(b,_)|dot(sub(**b,p),sub(**b,p))<1e-5).map(|(_,o)|o.uv).collect();
                let off=near.iter().map(|u|{let d=[u[0]-v[4],u[1]-v[5]];d.iter().map(|x|(x-x.round()).abs()).fold(0.,f32::max)}).fold(f32::MAX,f32::min);
                sum[if near.is_empty() {2}else if off<0.002 {0}else{1}]+=1;
                if near.is_empty() || off>=0.002 {bad+=1;}
            }
            if bad>0 && id<400 {eprintln!("CORNERS id {id} tie {tie}: {bad} others");}
        }
        eprintln!("CORNERS same, other, no corner there: {sum:?}");
        // The ground of the level: same place within 2 mm.
        let key=|p:V|p.map(|x|(x*250.).round() as i32);
        let mut at:std::collections::HashMap<[i32;3],Vec<[f32;2]>>=Default::default();
        for v in s.world_verts.iter().chain(&s.tfrag_verts) {at.entry(key(v.pos)).or_default().push(v.uv);}
        let ties:std::collections::HashSet<usize>=layers.tie_pieces().iter().map(|p|p.1).collect();
        let mut sum=[0usize;3];
        for (_,&id) in self.pal.iter().filter(|p|!ties.contains(p.0)) {
            let m=&self.rows[id];
            let Some(&[start,a,b,_])=g.batches.get(m[15] as usize) else{continue};
            let ix:std::collections::BTreeSet<u32>=g.ix[start as usize..(start+a+b) as usize].iter().copied().collect();
            for i in ix {
                let v=&g.v[i as usize];
                let p:V=std::array::from_fn(|r|(0..3).map(|c|m[4*r+c]*v[c]).sum::<f32>()+m[4*r+3]);
                let k=key(p);
                let near:Vec<[f32;2]>=(0..27).filter_map(|n|at.get(&[k[0]+n%3-1,k[1]+n/3%3-1,k[2]+n/9-1])).flatten().copied().collect();
                let off=near.iter().map(|u|[u[0]-v[4],u[1]-v[5]].iter().map(|x|(x-x.round()).abs()).fold(0.,f32::max)).fold(f32::MAX,f32::min);
                sum[if near.is_empty() {2}else if off<0.002 {0}else{1}]+=1;
                if matches!(id,86|207) && (p[2]-112.).abs()<0.3 {eprintln!("CORNER {id} {p:.3?} page {} uv {:.4?} the game's {near:.4?}",v[3],&v[4..6]);}
            }
        }
        eprintln!("CORNERS of the ground: same, other, no corner there: {sum:?}");
    }
}
