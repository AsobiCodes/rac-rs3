//! Fixed-size DETAIL01 records after the common header and size checks.
//! Share only unbound data. The current class still supplies all face keys.
use super::{Face, MobyClass, Point, Skin, dot, figure_uv, sane};
use rayon::prelude::*;
use std::sync::atomic::{AtomicBool, Ordering};

pub(super) fn enabled() -> bool { crate::devtune::f32("form_fast", 0.) > 0.5 }

pub(super) fn point(bytes: &[u8; 48], bound: f32, joints: usize, figure: bool) -> Option<Point> {
    let v = bytemuck::pod_read_unaligned::<[u32; 12]>(bytes).map(u32::from_le);
    let read = |i: usize| f32::from_bits(v[i]);
    let p = [read(0), read(1), read(2)];
    let n = [read(3), read(4), read(5)];
    let uv = [read(6), read(7)];
    let weights = [read(9), read(10), read(11)];
    let [a, b, d, _] = v[8].to_le_bytes();
    let s = Skin { joints: [a, b, d], weights };
    // Ordered bounds reject non-finite values, including NaNs.
    sane(p.iter().all(|v| v.abs() <= bound) && n.iter().all(|v| v.abs() <= 1.005))?;
    sane(if figure { figure_uv(uv) } else { uv.iter().all(|v| v.abs() <= 45.) })?;
    sane(s.joints.iter().all(|&x| (x as usize) < joints) &&
        weights.iter().all(|&x| (0.0..=1.01).contains(&x)))?;
    sane((weights.iter().sum::<f32>() - 1.).abs() < 0.02 && dot(n, n) > 0.1)?;
    Some(Point { p, n, uv, s })
}

fn limits(c: &MobyClass, corners: [u32; 3]) -> [(f32, f32); 2] {
    [0, 1].map(|k| {
        let of = corners.map(|v| c.mesh.uvs.get(v as usize).map_or(f32::MAX, |u| u[k]));
        let (lo, hi) = of.iter().fold((f32::MAX, f32::MIN), |(l, h), &v| (l.min(v), h.max(v)));
        (lo - 0.04, hi + 0.04)
    })
}

pub(super) fn parse(c: &MobyClass, data: &[u8], n: usize, bound: f32, figure: bool)
    -> Option<(Vec<Point>, Vec<Face>, f32)>
{
    let (verts, faces) = data.split_at(n * 48);
    let records = verts.as_chunks::<48>().0;
    let joints = c.joints.max(1);
    let mut points = Vec::with_capacity(n);
    let parallel = crate::viewer::bgpool::local_frame_threads() >= 2 && n >= 16384;
    if parallel {
        // Use the existing render workers only. A speculative reader stays serial.
        let invalid = AtomicBool::new(false);
        records.par_iter().with_min_len(4096).map(|p| {
            point(p, bound, joints, figure).unwrap_or_else(|| {
                invalid.store(true, Ordering::Relaxed);
                Point { p: [0.; 3], n: [0.; 3], uv: [0.; 2], s: Skin { joints: [0; 3], weights: [0.; 3] } }
            })
        }).collect_into_vec(&mut points);
        if invalid.into_inner() { return None; }
    } else {
        for p in records { points.push(point(p, bound, joints, figure)?); }
    }

    let (tri, kept) = triangles(c, faces, n, |v| points[v].uv)?;
    Some((points, tri, kept))
}

fn read_faces(c: &MobyClass, rows: &[[u8; 16]], n: usize, uv: &impl Fn(usize) -> [f32; 2],
    mut push: impl FnMut(Face)) -> Option<(u32, u32)>
{
    let (mut looked, mut kept) = (0u32, 0u32);
    let mut last = None;
    let mut range = [(0., 0.); 2];
    for bytes in rows {
        let [slot, a, b, d] = bytemuck::pod_read_unaligned::<[u32; 4]>(bytes).map(u32::from_le);
        let corners = c.mesh.faces.get(slot as usize)?.1;
        let f = [a, b, d];
        sane(f.iter().all(|&i| (i as usize) < n))?;
        push((slot, f));
        let at = [0, 1].map(|k| f.iter().map(|&v| uv(v as usize)[k]).sum::<f32>() / 3.);
        if at[0] > -9. && at[1] > -9. {
            if last != Some(slot) {
                range = limits(c, corners);
                last = Some(slot);
            }
            looked += 1;
            kept += u32::from((0..2).all(|k| (range[k].0..=range[k].1).contains(&at[k])));
        }
    }
    Some((looked, kept))
}

// The only reduction across faces is a pair of integer counts. Each
// triangle uses the same three ordered float additions and original UVs.
pub(super) fn triangles(c: &MobyClass, faces: &[u8], n: usize, uv: impl Fn(usize) -> [f32; 2] + Sync)
    -> Option<(Vec<Face>, f32)>
{
    let records = faces.as_chunks::<16>().0;
    let mut tri = Vec::with_capacity(records.len());
    let (looked, kept) = if records.len() >= 8192 && super::prime::parallel() {
        const STEP: usize = 4096;
        tri.resize(records.len(), (0, [0; 3]));
        records.par_chunks(STEP).zip(tri.par_chunks_mut(STEP)).map(|(rows, out)| {
            let mut dest = out.iter_mut();
            read_faces(c, rows, n, &uv, |face| *dest.next().unwrap() = face)
        }).try_reduce(|| (0, 0), |(la, ka), (lb, kb)| Some((la + lb, ka + kb)))?
    } else {
        read_faces(c, records, n, &uv, |face| tri.push(face))?
    };
    Some((tri, if looked == 0 { 1. } else { kept as f32 / looked as f32 }))
}

// One linear pass over interleaved points instead of four cold scans.
pub(super) fn install(c: &mut MobyClass, points: &[Point], label: f32) {
    let mesh = &mut c.mesh;
    mesh.positions.clear();
    mesh.normals.clear();
    mesh.uvs.clear();
    c.skin.clear();
    mesh.positions.reserve_exact(points.len());
    mesh.normals.reserve_exact(points.len());
    mesh.uvs.reserve_exact(points.len());
    c.skin.reserve_exact(points.len());
    for v in points {
        mesh.positions.push(v.p);
        mesh.normals.push(v.n);
        mesh.uvs.push([label + v.uv[0], v.uv[1]]);
        c.skin.push(v.s);
    }
}
