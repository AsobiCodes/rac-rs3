//! Conservative exclusions for the installed Lush indexed submeshes.
//! Only applies to the built-in blade and leaf position equations.
use super::{VegInst, VegVertex};
use super::super::VegU;

#[derive(Clone, Copy, Default)]
pub(super) struct Bounds {
    root: f32, xy: f32, z: f32, width: f32, h2: f32,
    leaf: f32, flutter: f32, collapses: bool,
}

fn len2([x, y]: [f32; 2]) -> f32 { (x*x + y*y).sqrt() }

impl Bounds {
    // A blade samples at ia.xy + yaw(root * ib.x). Bound both components
    // of every rotated root, independent of trig rounding and of the wind.
    pub(super) fn clear_of_burn(&self, i: &VegInst, u: &VegU) -> bool {
        let [_, cx, cy, half] = u.burn.map[1];
        let [x, y, _, _] = i.a;
        let s = i.b[0];
        if u.burn.jh[0] != 0. || !(half > 0. && x.abs() < 8192. && y.abs() < 8192.
            && (0.0..=32.).contains(&s)) { return false; }
        let reach = half + 2. * self.root * s + 0.125;
        (x-cx).abs() > reach || (y-cy).abs() > reach
    }

    pub(super) fn indexed(v: &[VegVertex], ids: &[u32]) -> Self {
        let mut b = Self { collapses: true, ..Self::default() };
        for tri in ids.chunks_exact(3) {
            let root = v[tri[0] as usize].root.map(f32::to_bits);
            for &id in tri {
                let p = &v[id as usize];
                let [x, y, z] = p.pos;
                b.collapses &= p.root.map(f32::to_bits) == root;
                b.root = b.root.max(len2(p.root));
                b.xy = b.xy.max(len2([x, y]));
                b.z = b.z.max(z.abs());
                b.width = b.width.max(len2(p.side)*p.uv[0].abs());
                b.h2 = b.h2.max(p.uv[1]*p.uv[1]);
                b.leaf = b.leaf.max((x*x + y*y + z*z).sqrt());
                b.flutter = b.flutter.max(p.col[3].abs());
            }
        }
        b
    }
}

pub(super) struct Frame<'a> {
    vp: &'a [[f32; 4]; 4], eye: [f32; 3],
    norm: [f32; 4], bias: f32, wind: f32, widen: f32,
    fade: [[f32; 2]; 2],
    log: bool, clipped: usize, faded: usize, tris: usize,
}

// The camera-space quantities already evaluated for tier selection.
// Retain the original squared distance as well as its rounded square root.
#[derive(Clone, Copy)]
pub(super) struct Projection {
    pub d2: f32, pub d: f32, pub w: f32, pub xy: [f32;2],
}

pub(super) fn enabled() -> bool {
    (crate::devtune::f32("plant_clip", 0.) >= 0.5 || crate::devtune::f32("plant_trim", 0.) > 0.5)
        && std::env::var_os("RAC_WGSL_DIR").is_none()
        && std::env::var_os("RAC_E28_TAP").is_none()
}

impl<'a> Frame<'a> {
    pub(super) fn new(vp: &'a [[f32; 4]; 4], eye: [f32; 3], u: &VegU,
                      draws: &[(u32,u32,u32)]) -> Option<Self> {
        // Never shorten the list across motion::CAP (packed shader selection).
        if draws.iter().map(|d| d.2 as usize).sum::<usize>() > 32768 { return None; }
        let fade = [[u.f[0], u.f[1]], [u.l[0], u.l[1]]];
        if !fade.iter().all(|&[a,b]| a >= 0. && b >= a + 0.1 && b <= 1024.)
            || !eye.iter().chain(vp.iter().flatten()).chain(&u.t).all(|x| x.abs() <= 65536.)
            || !(u.k[1].abs() <= 32.) { return None; }
        let norm = std::array::from_fn(|r| (vp[0][r].powi(2) + vp[1][r].powi(2) + vp[2][r].powi(2)).sqrt());
        let bias = vp[3].iter().fold(0f32, |a,x| a.max(x.abs()));
        // gust and flutter factors <= 1, plus the 0.2 crosswind.
        let wind = 1.25*len2([u.t[1],u.t[2]])*u.t[3].abs();
        Some(Self { vp, eye, norm, bias, wind, widen: u.k[1].abs(), fade,
            log: crate::devtune::f32("plant_clip", 0.) >= 1.5, clipped: 0, faded: 0, tris: 0 })
    }

    pub(super) fn skip(&mut self, i: &VegInst, b: &Bounds, leaf: bool, tris: usize,
                       cached: Option<&Projection>) -> bool {
        let [x,y,z,yaw] = i.a;
        let [s,h,rank,phase] = i.b;
        let [sx,sy,sz,marker] = i.d;
        let size = x.abs() + y.abs() + z.abs();
        if !(size < 65536. && yaw.abs() <= 7. && phase.abs() <= 7.
            && s >= 0. && s <= 32. && rank >= 0. && rank <= 1.) { return false; }
        if leaf {
            if !(0.5..=2.).contains(&(sx*sx + sy*sy + sz*sz)) { return false; }
        } else if !(marker <= 0.5 && marker.is_finite() && h >= 0. && h <= 32.
            && sx.abs() + sy.abs() <= 32. && b.z <= 2.) { return false; }
        let [full,end] = self.fade[leaf as usize];
        let d2 = cached.map_or_else(|| (x-self.eye[0]).powi(2) + (y-self.eye[1]).powi(2)
            + (z-self.eye[2]).powi(2), |p| p.d2);
        // Invert veg_fade, allowing 25 cm for distance and fade rounding.
        // f=0 leaves only the root term on blades. All three positions
        // must coincide in each triangle, including any flower petals.
        // vs_veg_leaf scales the whole offset, including wind and flutter,
        // by zero when f == 0. Unlike blades there is no separate root.
        // Its lens smoothstep also returns zero up to 0.6 m.
        let whole_leaf = leaf && cached.is_some();
        if (whole_leaf && (s == 0. || d2 < 0.35*0.35))
            || ((b.collapses || whole_leaf) && d2 > (end - rank*(end-full)/1.1 + 0.25).powi(2)) {
            self.faded += 1;
            self.tris += tris;
            return true;
        }

        // world_clip rebuilds only z. The homogeneous side tests and w
        // use the unmodified matrix rows for every vertex.
        let m = self.vp;
        let row = |r:usize| m[0][r]*x + m[1][r]*y + m[2][r]*z + m[3][r];
        let w = cached.map_or_else(|| row(3), |p| p.w);
        if w <= 0.25 && (cached.is_none() || w >= -0.25) { return false; }
        let xy = cached.map_or_else(|| [row(0).abs(), row(1).abs()], |p| p.xy);
        let outside = [xy[0]-w, xy[1]-w];
        if outside[0] <= 0. && outside[1] <= 0. { return false; }
        let extent = if leaf {
            // Rolled orthonormal basis, flutter along n and wind in XY.
            s * (b.leaf + (0.18*self.wind + 0.036)*b.flutter)
        } else {
            // f, touch.z and camera shrink <= 1.  Wind per metre also
            // bounds the sag by h*wind^2/2 (denominator >= actual height).
            let wind = self.wind*b.h2;
            let d = cached.map_or_else(||d2.sqrt(), |p|p.d);
            let widen = 1. + (d+0.25-full*0.5).max(0.)/full.max(1.)*self.widen;
            // Both |sin(t*z)| and |1-cos(t*z)| <= |t*z|. Allow an extra
            // metre per metre of height for trig rounding at t > 0.001.
            let bend = b.z + 1.;
            let xy = b.root*s + b.width*widen + h*(b.xy + wind + bend);
            let dz = 0.03 + h*(bend + 0.5*wind*wind) + len2([sx,sy])*xy;
            len2([xy,dz])
        };
        // Include slack for normalisation, yaw and position arithmetic,
        // then guard the projection against cancellation at large origins.
        let radius = extent*1.05 + 0.05;
        let bound = |r:usize| self.norm[r]*radius +
            0.00002*(self.bias + self.norm[r]*(size + radius) + 1.);
        let dw = bound(3);
        // A triangle with every w strictly negative cannot reach any
        // point satisfying -w <= x <= w. Keep all eye-plane straddlers.
        let behind = cached.is_some() && w < -(dw + 0.25);
        if !behind && (w <= dw + 0.25 || !(outside[0] > dw+bound(0) || outside[1] > dw+bound(1))) {
            return false;
        }
        self.clipped += 1;
        self.tris += tris;
        true
    }

    pub(super) fn report(&self, n: usize) {
        if self.log {
            eprintln!("veg: plant_clip {n} candidates, {} outside, {} collapsed, {} triangles skipped",
                      self.clipped, self.faded, self.tris);
        }
    }
}
