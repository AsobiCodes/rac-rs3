//! The round form of a closed glass body (shell.rs). The game draws such a body with few faces; its outline and its highlight show every
//! one of them. Before the packet goes to the card each body gets a finer copy of its surface: every face is divided and its points lie on
//! the ellipsoid the body's own points describe. Where they describe none, the faces are arched between their smooth normals.
//! `closed.rs` points the batch to the copy once the scene has said that the game draws the body closed.
use super::shell::{Body,dot};

/// A corner of the finer surface: place, normal, place across the axis (-1..1; 0,0 = none known).
pub(super) struct Point {pub(super) at:[f32;3],pub(super) normal:[f32;3],pub(super) across:[f32;2]}
type V=[f64;3];
fn wide(a:[f32;3])->V {a.map(f64::from)}
fn mul(m:&[V;3],v:V)->V {std::array::from_fn(|i|(0..3).map(|j|m[i][j]*v[j]).sum())}
fn inner(a:V,b:V)->f64 {(0..3).map(|j|a[j]*b[j]).sum()}
fn unit(a:[f32;3])->[f32;3] {let l=dot(a,a).sqrt();if l>1e-20 {a.map(|x|x/l)} else {[0.,0.,1.]}}
const PARTS:usize=4;

/// (x-c)' M (x-c) = 1, and its three axes, the shortest last.
struct Ellipsoid {c:V,m:[V;3],axes:[V;3]}
impl Ellipsoid {
    /// How far out a place lies: 1 = on it.
    fn reach(&self,p:V)->f64 {let d:V=std::array::from_fn(|j|p[j]-self.c[j]);inner(d,mul(&self.m,d)).max(0.).sqrt()}
    fn point(&self,p:[f32;3],side:[f32;3])->Point {
        let p=wide(p);
        let s=1./self.reach(p).max(1e-6);
        let d:V=std::array::from_fn(|j|(p[j]-self.c[j])*s);
        let g=mul(&self.m,d).map(|x|x as f32);
        let normal=unit(if dot(g,side)<0. {g.map(|x|-x)} else {g});
        let on=|k:usize|inner(d,self.axes[k]) as f32;
        Point{at:std::array::from_fn(|j|(self.c[j]+d[j]) as f32),normal,across:[on(0).clamp(-1.,1.),on(1).clamp(-1.,1.)]}
    }
    fn fit(points:&[V])->Option<Self> {
        if points.len()<12 {return None;}
        let (mut lo,mut hi)=([f64::INFINITY;3],[f64::NEG_INFINITY;3]);
        for p in points {for j in 0..3 {lo[j]=lo[j].min(p[j]);hi[j]=hi[j].max(p[j]);}}
        let mid:V=std::array::from_fn(|j|(lo[j]+hi[j])*0.5);
        let size=(0..3).map(|j|hi[j]-lo[j]).fold(0.,f64::max)*0.5;
        if !(size>1e-6) {return None;}
        let mut keep:Vec<V>=points.iter().map(|p|std::array::from_fn(|j|(p[j]-mid[j])/size)).collect();
        let all=keep.len();
        let mut best=None;
        // Points off the surface (a foot, a flat back) drop out step by step.
        for _ in 0..4 {
            let e=Self::quadric(&keep)?;
            let mut off:Vec<f64>=keep.iter().map(|&p|(e.reach(p)-1.).abs()).collect();
            off.sort_by(f64::total_cmp);
            let limit=(off[off.len()/2]*3.).max(0.02);
            let n=keep.len();
            keep.retain(|&p|(e.reach(p)-1.).abs()<=limit);
            best=Some(e);
            if keep.len()==n || keep.len()*10<all*6 {break;}
        }
        let e=best.filter(|_|keep.len()*10>=all*6)?;
        let scale=1./(size*size);
        let m=e.m.map(|r|r.map(|x|x*scale));
        Some(Self{c:std::array::from_fn(|j|mid[j]+e.c[j]*size),m,axes:e.axes.map(|a|a.map(|x|x/size))})
    }
    fn quadric(points:&[V])->Option<Self> {
        let mut s=[[0f64;10];9];
        for &[x,y,z] in points {
            let r=[x*x,y*y,z*z,2.*x*y,2.*x*z,2.*y*z,x,y,z,1.];
            for i in 0..9 {for j in 0..10 {s[i][j]+=r[i]*r[j];}}
        }
        let small=1e-7*points.len() as f64;
        for (i,r) in s.iter_mut().enumerate() {r[i]+=small;}
        let q=solve(s)?;
        let a=[[q[0],q[3],q[4]],[q[3],q[1],q[5]],[q[4],q[5],q[2]]];
        let c=solve(std::array::from_fn::<[f64;4],3,_>(|i|[a[i][0],a[i][1],a[i][2],-0.5*q[6+i]]))?;
        let k=1.+inner(c,mul(&a,c));
        if !(k.abs()>1e-9) {return None;}
        let m=a.map(|r|r.map(|x|x/k));
        let (value,axes)=eigen(m);
        // Not closed, or so flat a cap that its centre is far away.
        if value.iter().any(|&v|!(v>0.02 && v<2_500.)) {return None;}
        let mut order=[0,1,2];
        order.sort_by(|&i,&j|value[i].total_cmp(&value[j]));
        Some(Self{c,m,axes:order.map(|i|axes[i].map(|x|x*value[i].sqrt()))})
    }
}
/// Gauss with pivots, N rows with the right side as the last column.
fn solve<const N:usize,const M:usize>(mut s:[[f64;M];N])->Option<[f64;N]> {
    for i in 0..N {
        let p=(i..N).max_by(|&a,&b|s[a][i].abs().total_cmp(&s[b][i].abs()))?;
        s.swap(i,p);
        if !(s[i][i].abs()>1e-12) {return None;}
        let row=s[i];
        for (k,r) in s.iter_mut().enumerate().filter(|(k,_)|*k!=i) {
            let f=r[i]/row[i];
            debug_assert!(k<N);
            for j in i..M {r[j]-=f*row[j];}
        }
    }
    Some(std::array::from_fn(|i|s[i][M-1]/s[i][i]))
}
/// Values and unit vectors of a symmetric matrix (Jacobi).
fn eigen(mut a:[V;3])->(V,[V;3]) {
    let mut v=[[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]];
    for _ in 0..12 {
        for (p,q) in [(0,1),(0,2),(1,2)] {
            if a[p][q].abs()<1e-14 {continue;}
            let t=0.5*(2.*a[p][q]).atan2(a[q][q]-a[p][p]);
            let (s,c)=t.sin_cos();
            for r in &mut a {let (x,y)=(r[p],r[q]);r[p]=c*x-s*y;r[q]=s*x+c*y;}
            let (x,y)=(a[p],a[q]);
            a[p]=std::array::from_fn(|j|c*x[j]-s*y[j]);a[q]=std::array::from_fn(|j|s*x[j]+c*y[j]);
            let (x,y)=(v[p],v[q]);
            v[p]=std::array::from_fn(|j|c*x[j]-s*y[j]);v[q]=std::array::from_fn(|j|s*x[j]+c*y[j]);
        }
    }
    ([a[0][0],a[1][1],a[2][2]],v)
}
/// Which piece each corner belongs to: faces that share a place, and pieces that lie inside each other's middle.
fn pieces(tris:&[[usize;3]],at:&[[f32;3]])->Vec<usize> {
    fn root(up:&mut [usize],mut i:usize)->usize {while up[i]!=i {up[i]=up[up[i]];i=up[i];}i}
    let mut up:Vec<usize>=(0..at.len()).collect();
    let mut place=std::collections::HashMap::new();
    for (i,p) in at.iter().enumerate() {
        let key=p.map(|x|(x*4096.).round() as i64);
        let first=*place.entry(key).or_insert(i);
        let (a,b)=(root(&mut up,first),root(&mut up,i));up[b]=a;
    }
    for t in tris {for k in 1..3 {let (a,b)=(root(&mut up,t[0]),root(&mut up,t[k]));up[b]=a;}}
    let mut boxes=std::collections::BTreeMap::<usize,[[f32;3];2]>::new();
    for (i,p) in at.iter().enumerate() {
        let b=boxes.entry(root(&mut up,i)).or_insert([*p,*p]);
        for j in 0..3 {b[0][j]=b[0][j].min(p[j]);b[1][j]=b[1][j].max(p[j]);}
    }
    let list:Vec<_>=boxes.into_iter().collect();
    for (i,(a,x)) in list.iter().enumerate() {
        for (b,y) in &list[..i] {
            let within=|x:&[[f32;3];2],y:&[[f32;3];2]|(0..3).all(|j|{let m=(x[0][j]+x[1][j])*0.5;m>=y[0][j]-1e-4 && m<=y[1][j]+1e-4});
            if within(x,y) || within(y,x) {let (a,b)=(root(&mut up,*a),root(&mut up,*b));up[b]=a;}
        }
    }
    (0..at.len()).map(|i|root(&mut up,i)).collect()
}
/// The finer surface: points and faces. And how many of the pieces are ellipsoids, of how many.
pub(super) fn surface(body:&Body)->(Vec<Point>,Vec<u32>,[usize;2]) {
    let (at,normals)=(body.places(),body.normals());
    let of=pieces(&body.tris,&at);
    let mut groups=std::collections::BTreeMap::<usize,Vec<V>>::new();
    for (i,p) in at.iter().enumerate() {groups.entry(of[i]).or_default().push(wide(*p));}
    let forms:std::collections::BTreeMap<usize,Option<Ellipsoid>>=groups.into_iter().map(|(k,p)|(k,Ellipsoid::fit(&p))).collect();
    let (mut points,mut faces)=(Vec::new(),Vec::new());
    for t in &body.tris {
        let (p,n)=(t.map(|i|at[i]),t.map(|i|normals[i]));
        let side:[f32;3]=std::array::from_fn(|j|n[0][j]+n[1][j]+n[2][j]);
        // A flat back keeps its place: it does not look away from the middle.
        let form=forms[&of[t[0]]].as_ref().filter(|e|{
            let face=wide(body.cross(t));
            let mid:V=std::array::from_fn(|j|p.iter().map(|q|f64::from(q[j])).sum::<f64>()/3.);
            let g=mul(&e.m,std::array::from_fn(|j|mid[j]-e.c[j]));
            inner(face,g).abs()>0.2*(inner(face,face)*inner(g,g)).sqrt()
        });
        // How much each corner belongs to the form. Where the body leaves it (a rim, a foot) the surface goes over to the arch without a step.
        let own=form.map(|e|p.map(|q|{let x=(((e.reach(wide(q))-1.).abs()-0.06)/0.2).clamp(0.,1.) as f32;1.-x*x*(3.-2.*x)}));
        let first=points.len() as u32;
        for i in 0..=PARTS {
            for j in 0..=PARTS-i {
                let w=[(PARTS-i-j) as f32,i as f32,j as f32].map(|x|x/PARTS as f32);
                let q:[f32;3]=std::array::from_fn(|k|(0..3).map(|c|w[c]*p[c][k]).sum());
                let arch=arched(&p,&n,w,q);
                points.push(match (form,own) {
                    (Some(e),Some(own))=>{
                        let (round,k)=(e.point(q,side),dot(own,w));
                        let mix=|a:[f32;3],b:[f32;3]|std::array::from_fn(|j|a[j]+(b[j]-a[j])*k);
                        Point{at:mix(arch.at,round.at),normal:unit(mix(arch.normal,round.normal)),across:round.across}
                    }
                    _=>arch,
                });
            }
        }
        let id=|i:usize,j:usize|first+(i*(PARTS+1)-i*i.saturating_sub(1)/2+j) as u32;
        for i in 0..PARTS {
            for j in 0..PARTS-i {
                faces.extend([id(i,j),id(i+1,j),id(i,j+1)]);
                if i+j+1<PARTS {faces.extend([id(i+1,j),id(i+1,j+1),id(i,j+1)]);}
            }
        }
    }
    (points,faces,[forms.values().filter(|f|f.is_some()).count(),forms.len()])
}
/// A place on the arch over a face: drawn half way onto the planes of its corners' normals.
fn arched(p:&[[f32;3];3],n:&[[f32;3];3],w:[f32;3],q:[f32;3])->Point {
    let mut at=q;
    for c in 0..3 {
        let off:[f32;3]=std::array::from_fn(|k|q[k]-p[c][k]);
        let h=dot(off,n[c]);
        for k in 0..3 {at[k]-=0.6*w[c]*h*n[c][k];}
    }
    Point{at,normal:unit(std::array::from_fn(|k|(0..3).map(|c|w[c]*n[c][k]).sum())),across:[0.;2]}
}
