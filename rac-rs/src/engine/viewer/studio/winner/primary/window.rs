//! Conservative screen-space coverage of every tagged triangle. Use the
//! very same camera and pixel jitter as the query shader. A box crossing
//! an edge contributes to both sides, even if none of its corners is on screen.
use super::{Box3, V};
use super::super::backend::Camera;

fn dot(a: V, b: V) -> f32 { a[0]*b[0]+a[1]*b[1]+a[2]*b[2] }
fn cross(a: V, b: V) -> V {
    [a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]
}

// A ray is forward + right*x - up*y. Work in its dual basis to avoid
// assuming the camera axes are exactly perpendicular. Ratios cancel det.
struct Plane { n: V, abs: V }
impl Plane {
    fn new(n: V) -> Self { Self { n, abs:n.map(f32::abs) } }
    fn span(&self, centre: V, radius: V) -> (f32,f32) {
        let c=dot(self.n,centre);
        let d=dot(self.abs,radius);
        (c-d,c+d)
    }
}

fn edges<const N: usize>(v: V, z: V, tan: f32, size: f32, width: f32, offset: f32) -> [Plane;N] {
    std::array::from_fn(|i| {
        let t=(size*(i as f32/(N-1) as f32-0.5)-offset)*(2.*tan/width);
        Plane::new(std::array::from_fn(|j| v[j]-t*z[j]))
    })
}

pub(super) fn project(boxes: &[Box3], cam: Camera, dims:(u32,u32), report: bool) -> [f32;2] {
    let _span=crate::viewer::profile::span("primary_bounds");
    let (w,h)=(dims.0 as f32,dims.1 as f32);
    let tan=cam.tan_half[0];
    let (r,u,f)=(cam.right,cam.up,cam.forward);
    let down=u.map(|v|-v);
    let d=cross(r,down);
    let det=dot(f,d);
    if !(0.5..=2.).contains(&det.abs()) || !(0.005..=8.).contains(&tan) || w<16. || h<16.
        || !cam.jitter.iter().all(|v|v.abs()<=8.) || !cam.eye.iter().all(|v|v.abs()<=16384.)
        || !r.iter().chain(&u).chain(&f).all(|v|v.abs()<=2.) { return [0.;2]; }
    let signed=|p:V|p.map(|v|v*det.signum());
    let z=signed(d);
    let front=Plane::new(z);
    let x=edges::<5>(signed(cross(down,f)),z,tan,w,w,cam.jitter[0]);
    let y=edges::<3>(signed(cross(f,r)),z,tan,h,w,cam.jitter[1]);
    let mut near=[631.*631.;8];
    for &[lo,hi] in boxes {
        let low:V=std::array::from_fn(|k|lo[k]-cam.eye[k]);
        let high:V=std::array::from_fn(|k|hi[k]-cam.eye[k]);
        let closest=std::array::from_fn(|k|low[k].max(-high[k]).max(0.));
        let distance=dot(closest,closest);
        // Longest possible primary query has a reach of 572 metres.
        if distance>=631.*631. {continue;}
        let centre=std::array::from_fn(|k|(low[k]+high[k])*0.5);
        // Include slack for fp32 subtraction, camera arithmetic and jitter.
        let radius=std::array::from_fn(|k|(high[k]-low[k])*0.5+0.5);
        if front.span(centre,radius).1<0. || x[0].span(centre,radius).1<0.
            || x[4].span(centre,radius).0>0. || y[0].span(centre,radius).1<0.
            || y[2].span(centre,radius).0>0. {continue;}
        let rows=y[1].span(centre,radius);
        let mut start=0;
        let mut end=4;
        for i in 1..4 {
            let (a,b)=x[i].span(centre,radius);
            if a>0. {start=i;}
            if b<0. {end=i;break;}
        }
        for i in start..end {
            if rows.0<=0. { near[i]=f32::min(near[i],distance); }
            if rows.1>=0. { near[i+4]=f32::min(near[i+4],distance); }
        }
    }
    // Round down and subtract a metre for normalisation, coplanar ties
    // and intersection tolerances. Four 6-bit values fit each f32 exactly.
    let bins=near.map(|v|(((v.sqrt()-1.).max(0.)*0.1) as u32).min(63));
    if report && crate::viewer::profile::on() {
        eprintln!("scenery: {} primary bounds, min metres per region {:?}",boxes.len(),bins.map(|b|10*b));
    }
    [0,4].map(|s| -((bins[s]|bins[s+1]<<6|bins[s+2]<<12|bins[s+3]<<18) as f32))
}
