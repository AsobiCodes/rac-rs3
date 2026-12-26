//! One lensed aperture with a painted inward flow. No actor integration here.
//! The pack supplies the footprint, phase of contraction and retirement edge.
use super::{
    current::Mode, feed::WfxPoint, look_power::tune,
    parts::{self, At, Card, Light, hash},
    rows::{Cell, Class, Kind, Look, Part, When},
};
use std::sync::OnceLock;

type V = [f32; 3];
struct Source {
    tags: [u8; 3],
    guard: f32,
    violet: V,
}
static SOURCE: OnceLock<Source> = OnceLock::new();

pub(super) fn smooth(old: &WfxPoint, shown: &mut WfxPoint, t: f32) {
    if !SOURCE.get().is_some_and(|s| s.tags[1] == shown.tag) { return; }
    if let (Some(a), Some(b)) = (old.normal, shown.normal.as_mut()) {
        for k in 0..2 { b[k] = a[k] + t * (b[k] - a[k]); }
    }
}

pub fn look(name: &'static str, tags: [u8; 3], guard: f32, lamp: f32, violet: V) -> &'static Look {
    SOURCE.get_or_init(|| Source { tags, guard, violet });
    let part = Part {
        kind: Kind::Filaments {
            mode: Mode::Rift,
            reach: lamp.min(tune("wfx_rift_lamp_m", lamp)),
            gain: tune("wfx_rift_power", 17.),
        },
        when: When::Live, life: 0., class: Class::Sprite, colour: [[1.; 4]; 2],
        tinted: true, size: [1.; 2], additive: false, glow: 1.,
        cell: Cell { layer: 0, first: 0, frames: 1, grid: 1 },
    };
    Box::leak(Box::new(Look { name, parts: Box::leak(Box::new([part])) }))
}

fn distance2(a: V, b: V) -> f32 {
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum()
}

// Negative evidence only. These points cannot identify any packet for removal.
pub(super) fn guard(held: u8, points: &[WfxPoint]) -> impl Fn(V, bool) -> bool + '_ {
    let source = SOURCE.get().filter(|s| (held == s.tags[0] || points.iter().any(|p| s.tags.contains(&p.tag)))
        && tune("wfx_rift_suppress", 0.) < 0.5);
    move |centre, hand| source.is_some_and(|s| hand && held == s.tags[0] || points.iter().any(|p| {
        s.tags.contains(&p.tag) && (distance2(centre, p.pos) <= s.guard * s.guard
            || p.to.is_some_and(|b| distance2(centre, b) <= s.guard * s.guard))
    }))
}

// The shared vertex and fragment shaders have the same slots in all mounted
// grades. Insert before the other material substitutions so their text survives.
pub(super) fn shader(src: std::borrow::Cow<'static, str>) -> std::borrow::Cow<'static, str> {
    let mut s = src.replacen("o.fb.w = rim;", "o.fb.w = rim; o.fb = rift_card(c, kind, o.fb);", 1)
        .replacen("var tex = vec4<f32>(0.0);",
            "if i.k.z == 14.0 || (i.k.z == K_SEG && i.fb.z == 41.) {
        return rift_air(i, max(length(gx),length(gy))/max(0.001,i.cell.z));
    }
    var tex = vec4<f32>(0.0);", 1);
    s.push_str(concat!("\n", include_str!("rift.wgsl")));
    s.into()
}

// Split the painting by measured arc length. The five previous PAL positions
// are the path, not a velocity extrapolation or a row of past apertures.
fn wake(mut p: Part, at: &At<'_>, width: f32, time: f32, ink: [f32; 4], out: &mut Vec<Card>) {
    let Some(last) = at.to else { return };
    let mut path = [(at.pos, 0.); 6];
    let mut n = 1;
    let mut length = 0.;
    let direction: V = std::array::from_fn(|k| last[k] - at.pos[k]);
    for &pos in std::iter::once(&last).chain(at.hist.iter()) {
        // Redraws can include the current unblended head at hist[0].
        if n <= 2 && (0..3).map(|k| (pos[k]-last[k])*direction[k]).sum::<f32>() < 0. { continue; }
        let d = distance2(path[n-1].0, pos).sqrt();
        if d <= 0.001 { continue; }
        length += d;
        path[n] = (pos, length);
        n += 1;
        if n == path.len() { break; }
    }
    if length <= 0.001 { return; }
    p.size = [width * (23. / 36.); 2];
    p.class = Class::Trail;
    p.additive = true;
    for pair in path[..n].windows(2) {
        let [(a,u),(b,v)] = [pair[0],pair[1]];
        let mut c = parts::segment(&p, a, b, time, ink, 0., 1.);
        c.g[0] = -41.;
        c.f[..2].copy_from_slice(&[u/length, v/length]);
        out.push(c);
    }
}

pub(super) fn emit(p: Part, at: &At<'_>, time: f32, seed: u32, out: &mut Vec<Card>, lights: &mut Vec<Light>) {
    let Kind::Filaments { reach, gain, .. } = p.kind else { return };
    let Some([r, peak, end]) = at.normal else { return };
    let Some(source) = SOURCE.get() else { return };
    if r <= 0. || peak <= 0. { return; }
    let width = 2. * r * tune("wfx_rift_aperture", 0.94).min(1.);
    if width <= 0. { return; }
    let rgb: V = std::array::from_fn(|k| at.rgb[k]);
    // Shift only chromatic light. Neutral hot strands remain white at every level.
    let [x,y,z]: V = std::array::from_fn(|k| 1. + rgb[k] - source.violet[k]);
    let ink = [x,y,z,tune("wfx_rift_light", 1.)];
    let moving = at.to.is_some() && end == 0.;
    if moving { wake(p, at, width, time, ink, out); }
    let mut head = parts::base(&p, 14, at.pos, time, ink, 0.);
    // The full black radius is .206 of the measured card width. The margins
    // are for the shoulders and wisps only. End uses the same optical scale.
    head.m[2..].fill(3.2 * width);
    head.b[..3].copy_from_slice(&[r/peak, end, if moving { 1. } else { 0. }]);
    head.g[0] = hash(seed, 41) * std::f32::consts::TAU;
    out.push(head);
    lights.push(Light {
        pos: at.pos, seg: [0.; 3], rgb: rgb.map(|v| v * gain * (1. + 0.34 * end)),
        reach, born: time, life: 0., shape: Default::default(),
    });
}
