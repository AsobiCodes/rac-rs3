//! Intersect the existing lamp masks with conservative per-depth bounds.
//! Direction reconstruction in the opaque program uses horizontal FOV for
//! both axes. Pool reflections and non-orthonormal views keep the old masks.
use super::{Camera, DynamicLight, GRID, dot};
mod reach;

pub(super) struct Grid {
    x: [[f32;2];16],
    y: [[f32;2];9],
    depth: [[f32;2];24],
    flash_reach: bool,
}

fn views<const N:usize>(scale:f32, jitter:f32, size:f32) -> [[f32;2];N] {
    // Include pixel-centre displacement, integer tile edges and jitter.
    let pad = (jitter.abs()+2.0)*2.0/size;
    std::array::from_fn(|i| [
        ((i as f32)*2.0/N as f32-1.0-pad)*scale,
        ((i+1) as f32*2.0/N as f32-1.0+pad)*scale,
    ])
}

impl Grid {
    pub(super) fn new(c: Camera) -> Option<Self> {
        let v = [c.right,c.up,c.forward];
        let (w,h) = crate::extent::get();
        if w<128 || h<128 || !c.eye.iter().all(|p|p.abs()<32768.) ||
            !c.jitter.iter().all(|p|p.abs()<4.) {return None;}
        for a in 0..3 {
            for b in a..3 {
                let x=dot(v[a],v[b])-if a==b {1.} else {0.};
                if !(x.abs()<0.00005) {return None;}
            }
        }
        let sx=c.tan_half[0];
        let sy=sx*h as f32/w as f32;
        if !(sx>0. && sx<4. && sy>0. && sy<4.) {return None;}
        Some(Self {
            flash_reach: reach::enabled(),
            x:views(sx,c.jitter[0],w as f32),
            y:views(sy,c.jitter[1],h as f32),
            depth:std::array::from_fn(|k| {
                let z=2.0f32.powf((k as f32-6.)*0.5);
                [if k==0 {0.} else {z*0.998},if k+1==GRID[2] {f32::INFINITY} else {z*1.417}]
            }),
        })
    }

    pub(super) fn sphere(&self,c:Camera,s:&DynamicLight,p:[f32;3])->Option<Ball> {
        if !s.position.iter().chain(&s.half_segment).all(|p|p.abs()<32768.)
            || !(s.radius>0. && s.radius<8192.) {return None;}
        let centre=[dot(c.right,p),-dot(c.up,p),dot(c.forward,p)];
        let half=[c.right,c.up,c.forward].map(|v|dot(v,s.half_segment).abs());
        // A small basis error scales with the distance. The fixed margin
        // covers roundoff of both endpoint operations in world coordinates.
        let pad=0.1+0.002*(centre[2].abs()+half[2]+s.radius);
        // Only narrow the opaque cell test. Retain the original radius in
        // the roundoff margin, broad ranges and all shader inputs.
        let radius=if self.flash_reach {reach::radius(s)} else {s.radius};
        let radius=radius+pad;
        Some(Ball{centre,half,radius})
    }
}

pub(super) struct Ball {centre:[f32;3],half:[f32;3],radius:f32}
fn gap(interval:[f32;2],p:f32,r:f32)->f32{
    (interval[0]-p-r).max(p-r-interval[1]).max(0.)
}
fn project(v:[f32;2],a:f32,b:f32)->[f32;2]{
    [(v[0]*a).min(v[0]*b),(v[1]*a).max(v[1]*b)]
}
impl Ball {
    // The box of the view cell encloses all its receivers, the box of the
    // segment contains all its sample points. Reject only a strict gap.
    pub(super) fn footprint(&self, g:&Grid,layer:usize) -> Option<([f32;16],[f32;9],f32)> {
        let [x,y,z]=self.centre;
        let [u,v,w]=self.half;
        let a=g.depth[layer][0].max(z-w-self.radius);
        let b=g.depth[layer][1].min(z+w+self.radius);
        if a>b {return None;}
        let dz=gap([a,b],z,w);
        let xs=g.x.map(|h|{let dx=gap(project(h,a,b),x,u); dx*dx});
        let ys=g.y.map(|h|{let dy=gap(project(h,a,b),y,v); dy*dy});
        Some((xs,ys,self.radius*self.radius-dz*dz))
    }
}
