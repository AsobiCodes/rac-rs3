//! [b73 F] R3-LIQUID-FLICKER: liquid batches the game builds around its own camera, re-cut for the camera the PC draws.
//!
//! The PC draws the world with another camera (frame smoothing's blend, the late look, the Modern camera hand's preview, which runs
//! up to 3 fields of turn AHEAD of the game's camera). Drawn as sent, such a plane stops short of the leading side during a fast
//! turn and the band without it jumps every field: the flicker. Here a batch is found camera-built (between two fields it moves in
//! the world but keeps its place in its own camera's frame: `Fit`) and re-cut for the shown camera (`refit`): every vertex keeps
//! its direction in the batch camera's frame, now seen from the shown camera, on the same plane; S / T follow the plane, so a
//! world-anchored texture stays put. Water with its own edges never moves in the world, so it is never touched. Opt-in: only a
//! pack that calls `Fit::note` / `refit` changes (R&C3); every game's program-10 water carries the camera (`WaterBatch::cam`).

use super::water::{WVert, WaterBatch};
use std::collections::HashSet;

type V3 = [f32; 3];

/// Least world move (m) of a batch between two fields that counts as moving.
const MOVED: f32 = 0.3;
/// Most change of a camera-built batch's centre in its own camera's frame between two fields, as a part of its distance.
const KEPT_IN_VIEW: f32 = 0.05;
/// A re-cut vertex lands at most this many times as far from the shown eye as it was from the batch's (else the batch stays).
const MOST_STRETCH: f32 = 4.0;

/// A camera without roll: eye and unit forward (the world's z is up, as in every R&C game).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cam {
    pub eye: V3,
    pub fwd: V3,
}

impl Cam {
    /// The camera a batch was built for, from its own transform (`WaterBatch::cam`): the eye is where X, Y and W are 0, forward is
    /// the W row's direction AS IS: its sign is the program's (R&C3 level 7: W grows backwards, the W row's yaw is the shown
    /// view's + pi [C: runs b73F_wl1 / wl2]), so `refit` turns it towards the shown camera's. None: no transform or a singular one.
    /// [C, b73F_wl1] Level 7's lava base: eye ~ 8.5 m above the lava, the first vertex at depth 71.0 and 115.2 m from the eye in
    /// every field of a fast turn (fixed in the camera's frame).
    pub fn of_batch(b: &WaterBatch) -> Option<Cam> {
        let m = &b.cam;
        let col = |j: usize| [m[0][j], m[1][j], m[2][j]];
        let eye = solve3([col(0), col(1), col(3)], [-m[3][0], -m[3][1], -m[3][3]])?;
        Some(Cam { eye, fwd: norm(col(3))? })
    }

    /// (forward, level side, rise): the camera's frame without roll. None: forward (nearly) straight up or down.
    fn frame(&self) -> Option<[V3; 3]> {
        let side = norm(cross([0.0, 0.0, 1.0], self.fwd))?;
        Some([self.fwd, side, cross(self.fwd, side)])
    }

    /// `p` in this camera's frame.
    fn local(&self, p: V3) -> Option<V3> {
        let f = self.frame()?;
        let d = sub(p, self.eye);
        Some(f.map(|a| dot(d, a)))
    }
}

/// Which batches of the level are built around the camera (sticky until `clear`: a new level). Key: list place, PRIM, TEX0, ALPHA.
#[derive(Default)]
pub struct Fit {
    built: HashSet<(usize, u64, u64, u64)>,
}

impl Fit {
    pub fn clear(&mut self) {
        self.built.clear();
    }

    /// Two consecutive fields' batches: one that moved at least `MOVED` in the world while its centre kept its place in its own
    /// camera's frame (within `KEPT_IN_VIEW` of its distance) is camera-built from now on. A world-fixed patch never moves; a list
    /// that shifts by one puts another patch at the place, whose centre is elsewhere in the camera's frame.
    pub fn note(&mut self, older: &[WaterBatch], newer: &[WaterBatch]) {
        for (i, (a, b)) in older.iter().zip(newer).enumerate() {
            if a.prim != b.prim || a.tex0 != b.tex0 || a.alpha != b.alpha || self.built.contains(&key(i, b)) {
                continue;
            }
            let (pa, pb) = (centre(&a.verts), centre(&b.verts));
            if len(sub(pa, pb)) < MOVED {
                continue;
            }
            let (Some(ca), Some(cb)) = (Cam::of_batch(a), Cam::of_batch(b)) else { continue };
            let (Some(la), Some(lb)) = (ca.local(pa), cb.local(pb)) else { continue };
            if len(sub(la, lb)) <= KEPT_IN_VIEW * len(la) {
                self.built.insert(key(i, b));
            }
        }
    }

    pub fn built(&self, i: usize, b: &WaterBatch) -> bool {
        self.built.contains(&key(i, b))
    }

    pub fn any(&self) -> bool {
        !self.built.is_empty()
    }
}

fn key(i: usize, b: &WaterBatch) -> (usize, u64, u64, u64) {
    (i, b.prim, b.tex0, b.alpha)
}

/// The camera-built batch `b` re-cut for the shown camera `to`. None (draw `b` as sent): no batch camera, the same camera, not
/// planar, S / T not affine on the plane, or a vertex whose new ray misses the plane in front within `MOST_STRETCH`.
pub fn refit(b: &WaterBatch, to: Cam) -> Option<WaterBatch> {
    let mut from = Cam::of_batch(b)?;
    if dot(from.fwd, to.fwd) < 0.0 {
        // The program's W may grow backwards: both frames must look the same way (a turn of the shown view stays < 90 degrees).
        from.fwd = scale(from.fwd, -1.0);
    }
    if len(sub(from.eye, to.eye)) < 1e-3 && dot(from.fwd, to.fwd) > 1.0 - 1e-7 {
        return None;
    }
    let (n, c) = plane(&b.verts)?;
    let st = Affine::fit(&b.verts, n)?;
    let (fb, ft) = (from.frame()?, to.frame()?);
    let offset = c - dot(n, to.eye);
    let verts = b
        .verts
        .iter()
        .map(|v| {
            let d = sub(v.xyz, from.eye);
            let ray = (0..3).fold([0.0; 3], |r, k| add(r, scale(ft[k], dot(d, fb[k]))));
            let along = dot(n, ray);
            let k = offset / along;
            (along.abs() > 1e-6 && k > 0.0 && k <= MOST_STRETCH).then(|| {
                let p = add(to.eye, scale(ray, k));
                let [s, t] = st.at(p);
                WVert { xyz: p, st: [s, t, 1.0], rgba: v.rgba }
            })
        })
        .collect::<Option<Vec<_>>>()?;
    let mut out = WaterBatch { verts: Vec::new(), ..b.clone() };
    out.verts = verts;
    Some(out)
}

/// The batch's plane (unit normal, offset) from its widest corner pair round the first vertex; None: degenerate or not flat
/// (a vertex more than 2 cm + 0.01 % of its distance off it).
fn plane(v: &[WVert]) -> Option<(V3, f32)> {
    let o = v.first()?.xyz;
    let n = v.windows(2).map(|w| cross(sub(w[0].xyz, o), sub(w[1].xyz, o))).max_by(|a, b| len(*a).total_cmp(&len(*b)))?;
    let n = norm(n)?;
    let c = dot(n, o);
    v.iter().all(|w| (dot(n, w.xyz) - c).abs() <= 0.02 + 1e-4 * len(sub(w.xyz, o))).then_some((n, c))
}

/// S / Q and T / Q as affine maps of the plane's two axes (least squares in f64); None if a vertex is off it (not world-anchored).
struct Affine {
    o: V3,
    axes: [V3; 2],
    s: [f64; 3],
    t: [f64; 3],
}

impl Affine {
    fn fit(v: &[WVert], n: V3) -> Option<Affine> {
        let o = v.first()?.xyz;
        let a1 = norm(cross(n, if n[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] }))?;
        let axes = [a1, cross(n, a1)];
        let pts: Vec<([f64; 3], f64, f64)> = v
            .iter()
            .map(|w| {
                let d = sub(w.xyz, o);
                let q = if w.st[2] != 0.0 { w.st[2] } else { 1.0 };
                ([f64::from(dot(d, axes[0])), f64::from(dot(d, axes[1])), 1.0], f64::from(w.st[0] / q), f64::from(w.st[1] / q))
            })
            .collect();
        let mut m = [[0.0f64; 3]; 3];
        let (mut rs, mut rt) = ([0.0f64; 3], [0.0f64; 3]);
        for (r, s, t) in &pts {
            for i in 0..3 {
                for j in 0..3 {
                    m[i][j] += r[i] * r[j];
                }
                rs[i] += r[i] * s;
                rt[i] += r[i] * t;
            }
        }
        let (s, t) = (solve3_64(m, rs)?, solve3_64(m, rt)?);
        let at = |c: &[f64; 3], r: &[f64; 3]| c[0] * r[0] + c[1] * r[1] + c[2];
        let span = pts.iter().map(|p| p.1.abs().max(p.2.abs())).fold(0.0, f64::max);
        let ok = pts.iter().all(|(r, ps, pt)| (at(&s, r) - ps).abs().max((at(&t, r) - pt).abs()) <= 1e-3 + 1e-4 * span);
        ok.then_some(Affine { o, axes, s, t })
    }

    fn at(&self, p: V3) -> [f32; 2] {
        let d = sub(p, self.o);
        let (x, y) = (f64::from(dot(d, self.axes[0])), f64::from(dot(d, self.axes[1])));
        [(self.s[0] * x + self.s[1] * y + self.s[2]) as f32, (self.t[0] * x + self.t[1] * y + self.t[2]) as f32]
    }
}

fn centre(v: &[WVert]) -> V3 {
    let n = v.len().max(1) as f32;
    scale(v.iter().fold([0.0; 3], |c, w| add(c, w.xyz)), 1.0 / n)
}

/// Rows `a` . x = `r` (f64 inside); None when singular.
fn solve3(a: [V3; 3], r: V3) -> Option<V3> {
    let a64 = a.map(|row| row.map(f64::from));
    solve3_64(a64, r.map(f64::from)).map(|x| x.map(|v| v as f32)).filter(|x| x.iter().all(|v| v.is_finite()))
}

fn solve3_64(a: [[f64; 3]; 3], r: [f64; 3]) -> Option<[f64; 3]> {
    let det = |m: &[[f64; 3]; 3]| m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0]) + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
    let d = det(&a);
    let scale_ = a.iter().flatten().fold(0.0f64, |s, v| s.max(v.abs()));
    if !d.is_finite() || d.abs() <= 1e-12 * scale_.powi(3).max(1e-30) {
        return None;
    }
    Some(std::array::from_fn(|k| {
        let mut m = a;
        for i in 0..3 {
            m[i][k] = r[i];
        }
        det(&m) / d
    }))
}

fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn scale(a: V3, k: f32) -> V3 {
    a.map(|x| x * k)
}

fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn len(a: V3) -> f32 {
    dot(a, a).sqrt()
}

fn norm(a: V3) -> Option<V3> {
    let l = len(a);
    (l.is_finite() && l > 1e-3 * a.iter().fold(0.0f32, |m, x| m.max(x.abs())).max(1e-20)).then(|| scale(a, 1.0 / l))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A camera at `eye` looking along `fwd` (unit) with screen x = side, y = rise, W = depth: the transform the program reads.
    fn cam_rows(eye: V3, fwd: V3) -> [[f32; 4]; 4] {
        let c = Cam { eye, fwd };
        let [f, s, r] = c.frame().unwrap();
        let t = |a: V3| -dot(a, eye);
        [[s[0], r[0], 0.0, f[0]], [s[1], r[1], 0.0, f[1]], [s[2], r[2], 0.0, f[2]], [t(s), t(r), 0.0, t(f)]]
    }

    fn plane_batch(eye: V3, fwd: V3) -> WaterBatch {
        // A flat 30 m square 20..50 m ahead on z = 0, S / T = world / 20 (world-anchored).
        let [f, s, _] = Cam { eye, fwd }.frame().unwrap();
        let ground = |a: f32, b: f32| {
            let p = add(add([eye[0], eye[1], 0.0], scale(norm([f[0], f[1], 0.0]).unwrap(), a)), scale(s, b));
            WVert { xyz: p, st: [p[0] / 20.0, p[1] / 20.0, 1.0], rgba: [128; 4] }
        };
        let verts = vec![ground(20.0, -15.0), ground(20.0, 15.0), ground(50.0, -15.0), ground(50.0, 15.0)];
        WaterBatch { prim: 4, verts, cam: cam_rows(eye, fwd), ..Default::default() }
    }

    #[test]
    fn the_batch_camera_comes_back_from_its_transform() {
        let fwd = norm([0.6, 0.7, -0.3]).unwrap();
        let c = Cam::of_batch(&plane_batch([3.0, -4.0, 10.0], fwd)).unwrap();
        assert!(len(sub(c.eye, [3.0, -4.0, 10.0])) < 1e-3 && dot(c.fwd, fwd) > 0.9999, "{c:?}");
    }

    #[test]
    fn a_turned_view_gets_the_plane_turned_with_its_texture_kept_on_the_world() {
        let (eye, a, b) = ([0.0, 0.0, 10.0], norm([1.0, 0.0, -0.3]).unwrap(), norm([0.0, 1.0, -0.3]).unwrap());
        let batch = plane_batch(eye, a);
        let out = refit(&batch, Cam { eye, fwd: b }).unwrap();
        let want = plane_batch(eye, b);
        for (o, w) in out.verts.iter().zip(&want.verts) {
            assert!(len(sub(o.xyz, w.xyz)) < 1e-3, "{o:?} {w:?}");
            assert!((o.st[0] - o.xyz[0] / 20.0).abs() < 1e-4 && (o.st[1] - o.xyz[1] / 20.0).abs() < 1e-4, "{o:?}");
        }
    }

    #[test]
    fn only_a_batch_that_keeps_its_place_in_its_camera_counts_as_camera_built() {
        let eye = [0.0, 0.0, 10.0];
        let (a, b) = (norm([1.0, 0.0, -0.3]).unwrap(), norm([0.0, 1.0, -0.3]).unwrap());
        let mut fit = Fit::default();
        // World-fixed: the same square seen from a turned camera.
        let fixed = WaterBatch { cam: cam_rows(eye, b), ..plane_batch(eye, a) };
        fit.note(&[plane_batch(eye, a)], &[fixed]);
        assert!(!fit.any());
        fit.note(&[plane_batch(eye, a)], &[plane_batch(eye, b)]);
        assert!(fit.built(0, &plane_batch(eye, b)));
    }
}
