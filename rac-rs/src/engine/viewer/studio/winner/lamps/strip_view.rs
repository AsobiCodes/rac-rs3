//! A tube can consume a slot and still set no bit in the light grid.
//! Keep the backend's padded tile bounds, including the full segment.
use super::DynamicLight;
use crate::viewer::{Camera, projection};

type Axis = [f32; 3];

fn dot(a: Axis, b: Axis) -> f32 {
    a[0]*b[0] + a[1]*b[1] + a[2]*b[2]
}

fn cross(a: Axis, b: Axis) -> Axis {
    [a[1]*b[2]-a[2]*b[1], a[2]*b[0]-a[0]*b[2], a[0]*b[1]-a[1]*b[0]]
}

/// Match flashes::bin on the current camera. Touching a boundary counts
/// as visible here. A false positive costs a slot but cannot lose a ray.
fn reaches_grid(offset: Axis, light: &DynamicLight, axes: [Axis; 3], tan: f32) -> bool {
    let [forward, right, up] = axes;
    let extent = |axis| dot(axis, light.half_segment).abs() + light.radius;
    let z = dot(forward, offset);
    let half = extent(forward);
    if z + half <= 0. { return false; }
    let near = (z - half).max(0.0001);
    let far = (z + half).max(near);
    let overlaps = |axis, scale: f32, tiles: f32| {
        let x = dot(axis, offset);
        let w = extent(axis);
        let lo = ((x-w)/near).min((x-w)/far);
        let hi = ((x+w)/near).max((x+w)/far);
        let edge = scale * (1. + 0.041 / tiles);
        lo <= edge && hi >= -edge
    };
    let (w, h) = scene_winner::extent::get();
    overlaps(right, tan*w as f32/h as f32, 16.) && overlaps(up, tan, 9.)
}

/// Below this share of half the picture's height nobody sees a tube's light. It comes in from nothing up to twice this size.
const SMALLEST: f32 = 0.004;
/// A full list: the tubes just above the largest one left out come in from nothing up to this many times its size.
const SOFT: f32 = 1.5;

/// The tubes this camera sees, largest on the screen first, each with the share of its light. Distance alone never puts one out: it
/// fades in by its size on the screen, and with more tubes than places the smallest ones share the loss, so no lamp switches.
pub(super) fn choose(cam: &Camera, all: &[DynamicLight], capacity: usize) -> Vec<(f32, DynamicLight)> {
    let forward = projection::forward(cam);
    let right = cross(forward, cam.up);
    let length = dot(right, right).sqrt();
    if capacity == 0 || !length.is_finite() || length < 1e-6 || !cam.tan_half.is_finite() || cam.tan_half <= 0. {
        return Vec::new();
    }
    let right = right.map(|v| v/length);
    let axes = [forward, right, cross(right, forward)];
    // tube_far=0: the old list (24 m round the eye, nearest first, no fading), to compare.
    let old = crate::devtune::f32("tube_far", 1.) < 0.5;
    let mut seen: Vec<(f32, DynamicLight)> = all.iter().filter_map(|l| {
        let offset: Axis = std::array::from_fn(|j| l.position[j] - cam.pos[j]);
        if old {
            let d2 = dot(offset, offset);
            return (d2 < 24.*24. && reaches_grid(offset, l, axes, cam.tan_half)).then_some((1. / d2.max(1e-6), *l));
        }
        let vv = dot(l.half_segment, l.half_segment);
        let t = (-dot(offset, l.half_segment) / vv.max(1e-6)).clamp(-1., 1.);
        let near: Axis = std::array::from_fn(|j| offset[j] + t*l.half_segment[j]);
        let size = l.radius / (dot(near, near).sqrt().max(0.1) * cam.tan_half);
        (size > SMALLEST && reaches_grid(offset, l, axes, cam.tan_half)).then_some((size, *l))
    }).collect();
    seen.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
    let cut = seen.get(capacity).map_or(0., |l| l.0);
    seen.truncate(capacity);
    if old {
        seen.iter_mut().for_each(|l| l.0 = 1.);
        return seen;
    }
    let ramp = |v: f32, lo: f32, hi: f32| { let t = ((v-lo)/(hi-lo)).clamp(0., 1.); t*t*(3.-2.*t) };
    for (size, _) in &mut seen {
        let full = if cut > 0. { ramp(*size, cut, cut*SOFT) } else { 1. };
        *size = full * ramp(*size, SMALLEST, SMALLEST*2.);
    }
    seen.retain(|l| l.0 > 0.);
    seen
}
