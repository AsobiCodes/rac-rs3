//! The game's bubbles in the sea behind a window (viewer/sea_air.rs): each at its place, with two smaller ones that go round it.
//! `RAC_TUNE=bay_air=1` = on; bay_air_size = how large against the game's value.
use super::backend::{aperture::PortalBasis,portal::{Portal,AIR}};

/// Metres from the window's middle up to which a bubble is drawn: the water swallows it beyond.
const FAR:f32=45.;

pub(super) fn fill(q:&wgpu::Queue,water:&Portal,basis:&PortalBasis) {
    if crate::devtune::f32("bay_air",0.)<0.5 {water.set_air(q,&[]);return;}
    let size=crate::devtune::f32("bay_air_size",8.)/basis.units_per_metre;
    let mut out:Vec<[f32;4]>=Vec::new();
    for a in crate::viewer::sea_air::get() {
        let p=basis.to_local([a[0],a[1],a[2]]);
        let r=(a[3]*size).clamp(0.01,0.3);
        if !p.iter().all(|v|v.is_finite()) || p.iter().map(|v|v*v).sum::<f32>()>FAR*FAR || out.len()+3>AIR {continue;}
        out.push([p[0],p[1],p[2],r]);
        // The size is a bubble's own for life: it tells the small ones where to stand, and its height how far they have turned.
        let s=a[3]*7919.;
        for (k,part) in [(0.,0.45),(2.4,0.28)] {
            let turn=s+k+p[2]*1.7;
            let away=r*(1.7+0.9*(s*0.37+k).sin());
            out.push([p[0]+turn.cos()*away,p[1]+turn.sin()*away,p[2]-r*(0.8+1.1*(s*0.71+k).cos()),r*part]);
        }
    }
    water.set_air(q,&out);
}
