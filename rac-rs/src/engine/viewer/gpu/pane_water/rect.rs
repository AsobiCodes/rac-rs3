//! Bound only rigid, ordinary TAIL_WATER slots. Read this draw's actual
//! records and camera, never the camera used to classify water last frame.
use super::*;
use crate::viewer::{gpuskin, gpu::tail_order::TAIL_WATER};

pub(in crate::viewer::gpu) fn bounds(
    g: &Gpu, scene: &Scene, vp: &[[f32; 4]; 4], dim: wgpu::Extent3d, draws: &[Draw],
) -> Option<[u32; 4]> {
    if draws.is_empty() || scene.props_inst.len() != scene.slot_runs.len()
        || !vp.iter().flatten().all(|v| v.abs() < 65536.)
        || dim.depth_or_array_layers != 1
    {
        return None;
    }
    let mut lo = [1.; 2];
    let mut hi = [-1.; 2];
    let mut expected = 0u64;
    for (s, runs) in scene.slot_runs.iter().enumerate() {
        if scene.tail.group(s) != TAIL_WATER || runs.is_empty() { continue; }
        let rec = scene.props_inst.get(s)?;
        if rec.k[0] != gpuskin::KIND_PROP || rec.k[3] != 0 || g.props_gpu.lean.is(s)
            || !rec.m.iter().chain(&rec.a).all(|x| x.abs() < 16384.)
        {
            return None;
        }
        for &(di, first, n) in runs {
            if n == 0 { continue; }
            let d = scene.props.draws.get(di as usize)?;
            if first < d.start || first.checked_add(n)? > d.start.checked_add(d.count)? { return None; }
            expected += u64::from(n);
        }
        let verts = scene.props_model.get(scene.props_ranges.get(s)?.clone())?;
        if verts.is_empty() { return None; }
        for v in verts {
            project(v.pos, rec, vp, &mut lo, &mut hi)?;
        }
    }
    if expected == 0 || expected != draws.iter().map(|d| u64::from(d.count)).sum::<u64>() {
        return None;
    }
    let axis = |k: usize, n: u32| {
        let pixel = |x: f64| (x + 1.) * 0.5 * f64::from(n);
        let a = (pixel(lo[k]).floor() - 3.).clamp(0., f64::from(n)) as u32;
        let b = (pixel(hi[k]).ceil() + 3.).clamp(0., f64::from(n)) as u32;
        (a, b.saturating_sub(a))
    };
    let (x, w) = axis(0, dim.width);
    let (y, h) = axis(1, dim.height);
    (w > 0 && h > 0 && (w < dim.width || h < dim.height)).then_some([x, y, w, h])
}

// vs_props_pose followed by world_clip. Limit magnitudes, carry a loose
// absolute error through both four-term products (including cancellation)
// and the perspective divide. Positive w makes the projected vertex box
// enclose the entire triangle. The rasterizer gets another three pixels.
fn project(
    p: [f32; 3], rec: &gpuskin::PropInst, vp: &[[f32; 4]; 4],
    lo: &mut [f64; 2], hi: &mut [f64; 2],
) -> Option<()> {
    if !p.iter().all(|x| x.abs() < 16384.) { return None; }
    let mut world = [1.; 4];
    let mut err = [0.; 4];
    for i in 0..3 {
        let mut v = f64::from(rec.m[12+i]);
        let mut mag = v.abs();
        for j in 0..3 {
            let term = f64::from(rec.m[j*4+i]) * f64::from(p[j]) * f64::from(rec.a[0]);
            v += term;
            mag += term.abs();
        }
        if mag > 65536. { return None; }
        world[i] = v;
        err[i] = 0.000002 * (1. + mag);
    }
    let mut clip = [0.; 4];
    let mut span = [0.; 4];
    for i in 0..4 {
        for j in 0..4 {
            let m = f64::from(vp[j][i]);
            clip[i] += m * world[j];
            span[i] += m.abs() * (err[j] + 0.000002 * (1. + world[j].abs()));
        }
    }
    let w = clip[3];
    if w - span[3] <= 0.1 || clip[2] - span[2] <= 0.01 { return None; }
    for k in 0..2 {
        let x = if k == 0 { clip[k] / w } else { -clip[k] / w };
        let pad = (span[k] + x.abs()*span[3]) / (w - span[3]);
        if x.abs() > 8. || pad > 0.25 { return None; }
        lo[k] = lo[k].min(x - pad);
        hi[k] = hi[k].max(x + pad);
    }
    Some(())
}
