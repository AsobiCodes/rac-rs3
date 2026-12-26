//! Emissive cores of the optional sprite atlas. The draw owns the color and
//! coordinates. A smoke sprite is a receiver, never a lamp. Collapse the two
//! submitted triangles and nearby flecks before they enter the light grid.
use super::{Cue, Vec3, add, sub, mul, peak};
use super::super::super::gpu::layer_fx::WorldTri;

pub(super) fn source(t: &WorldTri, kind: u8, span: f32, width: f32, a: Vec3, b: Vec3) -> Option<Cue> {
    let tint: Vec3 = std::array::from_fn(|k| (t.col[0][k]+t.col[1][k]+t.col[2][k])/3.);
    let high = peak(tint);
    let alpha = (t.col[0][3]+t.col[1][3]+t.col[2][3])/3.;
    let amp = high*alpha;
    if !(0.035..=12.).contains(&amp) || high <= 0. {return None;}
    let dye = tint.map(|v| (v/high).clamp(0.,1.));
    let long = span > 2.4*width;
    let (color, radius, energy, weight, along) = match kind {
        // Hot cores and blue flamelets can be emitted in dense groups.
        // Match the hue used by the drawn sprite, not the white vertex tint.
        26 | 30 if t.effect && !long => ([1.,0.202,0.041], 2.84,0.26,0.27,false),
        31 if t.effect && !long => ([0.115,0.36,1.], 2.35,0.137,0.139,false),
        50 if !t.effect => (dye,2.38,0.38,0.96,long),
        51 if !t.effect => (if dye[2] > dye[0]*1.3 {dye} else {[1.,0.292,0.052]},2.21,0.37,0.85,long),
        52 if t.effect && dye[2]>1.24*dye[0] => ([0.108,0.27,1.],1.61,0.182,0.224,false),
        53 if !t.effect && long => (dye,2.1,0.165,0.65,true),
        54 if !t.effect => (dye,2.29,0.261,0.71,false),
        55 if t.effect => (dye,1.73,0.17,0.25,false),
        _ => return None,
    };
    let axis = if along {mul(sub(a,b),0.5)} else {[0.;3]};
    let scale = if along {width} else {span.min(width*1.72)};
    let reach = (radius*scale+0.19).clamp(0.55,4.2);
    Some(Cue {
        kind, center:mul(add(a,b),0.5), axis, color, reach,
        size:(0.18*scale).clamp(0.06,0.46), hits:1, gas:false,
        intensity:amp*weight, strength:energy,
    })
}
