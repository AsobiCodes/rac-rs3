//! A query for scenery can only contribute if the closest static triangle
//! has hit flag 0x800. Bound that set, not just the objects in the camera.
//! Nothing is removed from the room or from the shadow/reflection queries.
use std::collections::HashMap;
use std::sync::Arc;
type V = [f32; 3];
type Box3 = [V; 2];
mod window;

#[derive(Clone)]
pub(in crate::viewer::studio) struct Marked {
    count: usize,
    bits: Arc<[u32]>,
}

#[derive(Clone)]
pub(in crate::viewer::studio) struct Regions {
    pub(in crate::viewer::studio) marked: Marked,
    boxes: Arc<[Box3]>,
}

impl Regions {
    pub(super) fn project(&self, camera: super::backend::Camera, dims: (u32,u32), report: bool) -> [f32;2] {
        window::project(&self.boxes,camera,dims,report)
    }

    pub(super) fn read(points: &[u8], hits: &[u8]) -> Option<Self> {
        if crate::devtune::f32("primary_span", 0.) < 0.5 || hits.len() % 16 != 0 { return None; }
        let count = hits.len() / 16;
        let mut bits = vec![0u32; count.div_ceil(32)];
        for (i, attr) in hits.chunks_exact(16).enumerate() {
            if attr[13] & 8 != 0 { bits[i >> 5] |= 1 << (i & 31); }
        }
        Marked { count, bits: bits.into() }.rebuild(points)
    }

    /// The sign of a component of the view ray picks the corresponding
    /// half-space. Work in padded boxes and keep a full metre of slack for
    /// the camera, normalized direction, intersection and coplanar tolerance.
    /// Two exactly representable 24-bit integers fit the existing frame.
    pub(super) fn words(&self, eye: V, report: bool) -> [f32; 2] {
        if !eye.iter().all(|a| a.abs() <= 16384.) { return [0.; 2]; }
        let _span = crate::viewer::profile::span("primary_bounds");
        let mut sq = [128.0f32 * 128.; 8];
        for &[lo, hi] in self.boxes.iter() {
            let mut distance = 0.;
            let mut signs = 255u8;
            for k in 0..3 {
                let (l, h) = (lo[k] - eye[k], hi[k] - eye[k]);
                let d = l.max(-h).max(0.);
                distance += d * d;
                let positive = [0xaa, 0xcc, 0xf0][k];
                if l > 0.5 { signs &= positive; }
                if h < -0.5 { signs &= !positive; }
            }
            if distance >= 128. * 128. { continue; }
            while signs != 0 {
                let i = signs.trailing_zeros() as usize;
                sq[i] = sq[i].min(distance);
                signs &= signs - 1;
            }
        }
        let half = sq.map(|d| (((d.sqrt() - 1.).max(0.) * 0.5) as u32).min(63));
        if report && crate::viewer::profile::on() {
            eprintln!("scenery: {} primary bounds, min metres by octant {:?}",self.boxes.len(),half.map(|x| 2*x));
        }
        [0,4].map(|s| (half[s] | half[s+1]<<6 | half[s+2]<<12 | half[s+3]<<18) as f32)
    }
}

impl Marked {
    // Moved scenery publishes new points with the original attribute indices.
    // Rebuild on the existing room worker, using exactly that new triangle soup.
    pub(in crate::viewer::studio) fn rebuild(self, points: &[u8]) -> Option<Regions> {
        if self.count.checked_mul(36)? != points.len() { return None; }
        let mut boxes = HashMap::<[i32; 3], Box3>::new();
        for (word, &used) in self.bits.iter().enumerate() {
            let mut set = used;
            while set != 0 {
                let i = word * 32 + set.trailing_zeros() as usize;
                set &= set - 1;
                let p: [[f32; 3]; 3] = bytemuck::pod_read_unaligned(&points[36*i..36*i+36]);
                if !cfg!(target_endian="little") || !p.as_flattened().iter().all(|a| a.abs() <= 16384.) {
                    return None;
                }
                // A bin is only a way of coalescing nearby boxes. Its actual
                // extents include every corner, even for long, thin faces.
                let bin = p[0].map(|v| (v / 8.).floor() as i32);
                let [lo, hi] = boxes.entry(bin).or_insert([p[0]; 2]);
                for v in p {
                    for j in 0..3 {
                        lo[j] = lo[j].min(v[j]);
                        hi[j] = hi[j].max(v[j]);
                    }
                }
                if boxes.len() > 16384 { return None; }
            }
        }
        Some(Regions { marked: self, boxes: boxes.into_values().collect() })
    }
}
