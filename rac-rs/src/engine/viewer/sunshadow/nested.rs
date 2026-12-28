//! A farther sun cascade is sampled only when every nearer one rejects
//! the receiver. Bound a caster by an infinite light-space column. The
//! column includes the complete filter footprint. Clip its possible
//! receivers to an enlarged camera pyramid and keep both depth ends.
//! No assumption that the receiver lies on or behind the caster: metal
//! visibility can also ask for a depth in front of it.
use super::{Cascade, dot3};

#[derive(Clone, Copy)]
pub(super) struct Window {
    // Inward unit planes from the current jittered clip matrix.
    planes: [[f32; 4]; 4],
}

impl Window {
    pub(super) fn new(m: [[f32; 4]; 4]) -> Option<Self> {
        let mut planes = [[0.; 4]; 4];
        for (i,p) in planes.iter_mut().enumerate() {
            let axis = i/2;
            let sign = if i&1==0 {1.} else {-1.};
            // Widen 5% for projection jitter, smoke and reduced grids.
            let v: [f32; 4] = std::array::from_fn(|j| 1.05*m[j][3]+sign*m[j][axis]);
            let len = (v[0]*v[0]+v[1]*v[1]+v[2]*v[2]).sqrt();
            if !(len > 1e-5) || !v.iter().all(|x|x.is_finite()) { return None; }
            *p = v.map(|x|x/len);
        }
        Some(Self { planes })
    }
}

pub(super) struct Covered<'a> {
    window: Window,
    earlier: &'a [Cascade],
    pad: f32,
    reach: f32,
}

impl<'a> Covered<'a> {
    pub(super) fn new(window: Window, cascades: &'a [Cascade], k: usize) -> Option<Self> {
        if k == 0 { return None; }
        let current = &cascades[k];
        if current.eye.is_some() || !(0.0..1.0).contains(&current.texel) || super::grow::texels()[k]>2. { return None; }
        // The 0.6-world-unit thin-shadow test, PCF/bilinear footprint,
        // edge and roundoff. Tile extrema only short-circuit exact PCF.
        // The far cascade is never read by metal ("SKYVIS_REACH" + 0.4).
        Some(Self { window, earlier: &cascades[..k],
            pad: 1.25+8.*current.texel, reach: if k<super::NEAR {14.} else {1.} })
    }

    pub(super) fn contains(&self, pos:[f32;3], radius:f32) -> bool {
        if !radius.is_finite() || radius < 0. || !pos.iter().all(|x| x.abs()<16384.) { return false; }
        let [x,y,d] = self.earlier[0].basis;
        let (cx,cy,cz) = (dot3(pos,x), dot3(pos,y), dot3(pos,d));
        let r = radius+self.pad;
        let mut lo = f32::NEG_INFINITY;
        let mut hi = f32::INFINITY;
        // A sample lies within r of pos + t*d. If even the most
        // inward such point is outside a plane, no sample is possible.
        for &[a,b,c,h] in &self.window.planes {
            let plane = [a,b,c];
            let above = dot3(plane,pos)+h+r+self.reach;
            let slope = dot3(plane,d);
            if slope > 0.001 { lo = lo.max(-above/slope); }
            if slope < -0.001 { hi = hi.min(-above/slope); }
        }
        if !lo.is_finite() || !hi.is_finite() || hi < lo { return false; }
        self.earlier.iter().rev().any(|e| {
            let limit = 0.975*e.r-r;
            let margin = 1.+2.*e.texel;
            e.eye.is_none() && (cx-e.c[0]).abs()<limit && (cy-e.c[1]).abs()<limit
                && cz+lo > e.z[0]+margin && cz+hi < e.z[1]-margin
        })
    }
}
