//! A body of the packet that lacks a material of its layer: either that part was lost on the way (then the layer draws the body), or the
//! body was made anew and other pictures cover the same place (then the new body stands, and the layer's older one must stay out). Told
//! apart by the surface: the part counts as covered when the packet's body has surface where the missing material was.
use super::super::super::{Draft,Matrix};
type V=[f32;3];
fn sub(a:V,b:V)->V {std::array::from_fn(|i|a[i]-b[i])}
fn dot(a:V,b:V)->f32 {a[0]*b[0]+a[1]*b[1]+a[2]*b[2]}
fn cross(a:V,b:V)->V {[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
fn area(t:&[V;3])->f32 {let c=cross(sub(t[1],t[0]),sub(t[2],t[0]));dot(c,c).sqrt()*0.5}
fn placed(m:&Matrix,p:V)->V {std::array::from_fn(|r|(0..3).map(|c|m[4*r+c]*p[c]).sum::<f32>()+m[4*r+3])}
/// The largest part that is kept for the question, in triangles, and how near counts as the same place, in metres.
const LARGE:usize=1000;
const NEAR:f32=0.15;
/// Places on the surface of a body, evenly by area, and its whole area.
#[derive(Default)]
pub(in crate::viewer) struct Skin {pub at:Vec<V>,pub area:f32,
    /// Its lowest and highest vertex colour.
    pub tint:[[u8;4];2],
    /// Every picture of its cut part is on its solid part too.
    pub whole:bool}
impl Skin {
    pub(in crate::viewer) fn of(tris:impl Iterator<Item=[V;3]>+Clone)->Self {
        const N:usize=192;
        let whole=tris.clone().map(|t|area(&t)).sum::<f32>();
        if !(whole>0.) || !whole.is_finite() {return Self::default();}
        let (mut at,mut sum)=(Vec::with_capacity(N),0.);
        for t in tris {
            sum+=area(&t);
            while at.len()<N && (at.len() as f32+0.5)/N as f32*whole<=sum {
                let k=at.len() as f32;
                let (mut a,mut b)=((k*0.754_877_7).fract(),(k*0.569_840_3).fract());
                if a+b>1. {(a,b)=(1.-a,1.-b);}
                at.push(std::array::from_fn(|i|t[0][i]+(t[1][i]-t[0][i])*a+(t[2][i]-t[0][i])*b));
            }
        }
        Self{at,area:whole,tint:[[0;4];2],whole:false}
    }
}
/// Per part and span: its triangles, none for a large one or for light and glass (nothing opaque can stand for these).
pub(super) type Spans=Vec<Vec<(usize,Vec<[V;3]>)>>;
pub(super) fn spans(d:&Draft)->Spans {
    d.parts.iter().map(|p|p.spans.iter().map(|(m,r)|{
        let plain=!d.mats[*m].glow && d.mats[*m].gain[3]>=1. && r.len()<=3*LARGE;
        let list=if plain {d.indices[r.start as usize..r.end as usize].chunks_exact(3).map(|t|[t[0],t[1],t[2]].map(|i|d.vertices[i as usize].pos)).collect()} else {Vec::new()};
        (*m,list)
    }).collect()).collect()
}
fn beside(q:V,t:&[V;3],n:V)->bool {
    let s=dot(sub(q,t[0]),n);
    s.abs()<NEAR && (0..3).all(|k|{let e=sub(t[(k+1)%3],t[k]);dot(cross(n,e),sub(q,t[k]))>-0.02*dot(e,e).sqrt()})
}
/// Is there surface of the packet's body where the materials it lacks were?
pub(super) fn covered(part:&[(usize,Vec<[V;3]>)],lacks:&dyn Fn(usize)->bool,skin:&Skin,row:&[f32;24],place:&Matrix)->bool {
    if skin.at.is_empty() {return false;}
    let own:Matrix=std::array::from_fn(|i|row[i]);
    let at:Vec<V>=skin.at.iter().map(|&p|placed(&own,p)).collect();
    // Metres squared of one place.
    let size=(0..3).map(|r|own[4*r].powi(2)).sum::<f32>();
    let each=skin.area*size/at.len() as f32;
    part.iter().filter(|(m,_)|lacks(*m)).all(|(_,list)|{
        if list.is_empty() {return false;}
        let world:Vec<([V;3],V)>=list.iter().filter_map(|t|{
            let t=t.map(|p|placed(place,p));
            let n=cross(sub(t[1],t[0]),sub(t[2],t[0]));
            let l=dot(n,n).sqrt();
            (l>1e-10).then(||(t,n.map(|x|x/l)))
        }).collect();
        let hope=world.iter().map(|(t,_)|area(t)).sum::<f32>()/each;
        let found=at.iter().filter(|q|world.iter().any(|(t,n)|beside(**q,t,*n))).count() as f32;
        found>=3. && found>=0.5*hope
    })
}
