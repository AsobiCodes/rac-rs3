//! Spark clusters stay attached to the supplied ends. The renderer never
//! generates an extra pellet, extrapolates a ray, or changes the spread.
use super::{paint, parts, Card, Part, V};

pub(super) fn tint(rgb: [f32;4]) -> [f32;4] {
    if rgb[..3].iter().any(|&v| v>0.) { rgb } else { [0.83,0.92,1.,1.] }
}

// Stable while the effect record is interpolated. No clock-dependent jitter.
fn phase(pos: V) -> f32 {
    (pos[0]*2.05 + pos[1]*1.17 + pos[2]*3.57).rem_euclid(std::f32::consts::TAU)
}

pub(super) fn contact(part: &Part, pos: V, time: f32, dye: [f32;4], left: f32, out: &mut Vec<Card>) {
    let c = parts::base(part, 15, pos, time, dye, 0.);
    paint(c, 1., [phase(pos),left], left.sqrt(), out);
}

pub(super) fn eject(part: &Part, pos: V, time: f32, dye: [f32;4], fade: f32, out: &mut Vec<Card>) {
    if fade < 0.012 {return;}
    let mut spark=*part;
    spark.size = [part.size[0]*(1.5+0.5*fade);2];
    let c = parts::base(&spark, 15, pos, time, dye, 0.);
    paint(c, 6., [phase(pos),fade], fade*0.68, out);
}
