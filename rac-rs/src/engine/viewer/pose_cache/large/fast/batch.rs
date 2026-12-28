//! Overwrite owned contiguous outputs in place. The joint accumulator
//! still sees one vertex at a time. Only independent normal lengths and
//! divisions share an SSE2 instruction across four vertices.
use super::{MobyClass, Shell, packed, quantise, quantised_lanes, vertex, xyz};
use crate::viewer::pose_cache::lean::Row;
use rayon::prelude::*;
use std::arch::x86_64::*;

type Point = [f32; 3];
const GRAIN: usize = 4096;

// SAFETY: this module is gated like fast.rs (x86-64 without AVX).
// All intrinsics work on registers using baseline SSE2 or earlier.
#[inline(always)]
pub(super) fn transpose([a, b, c, d]: [__m128; 4]) -> [__m128; 4] {
    unsafe {
        let ab = _mm_unpacklo_ps(a, b);
        let cd = _mm_unpacklo_ps(c, d);
        let ef = _mm_unpackhi_ps(a, b);
        let gh = _mm_unpackhi_ps(c, d);
        [_mm_movelh_ps(ab, cd), _mm_movehl_ps(cd, ab),
         _mm_movelh_ps(ef, gh), _mm_movehl_ps(gh, ef)]
    }
}

#[inline(always)]
fn normalize(rows: [__m128; 4], source: &[Point]) -> [Point; 4] {
    unsafe {
        let [x, y, z, _] = transpose(rows);
        let xy = _mm_add_ps(_mm_mul_ps(x, x), _mm_mul_ps(y, y));
        let length = _mm_sqrt_ps(_mm_add_ps(xy, _mm_mul_ps(z, z)));
        let good = _mm_cmpgt_ps(length, _mm_setzero_ps());
        let mask = _mm_movemask_ps(good);
        // Keep invalid lanes out of the divide, then restore their exact
        // source normals, including signed zeros and NaN payloads.
        let divisor = _mm_or_ps(_mm_and_ps(good, length), _mm_andnot_ps(good, _mm_set1_ps(1.)));
        let cols = [_mm_div_ps(x, divisor), _mm_div_ps(y, divisor), _mm_div_ps(z, divisor), _mm_setzero_ps()];
        let mut normals = transpose(cols).map(xyz);
        if mask != 15 {
            for i in 0..4 {
                if mask & (1 << i) == 0 { normals[i] = source[i]; }
            }
        }
        normals
    }
}

struct Inputs<'a> {
    class: &'a MobyClass,
    palette: &'a [packed::Columns],
    unit: f32,
}

impl Inputs<'_> {
    fn range(&self, first: usize, pos: &mut [Point], normals: &mut [Point]) {
        let range = first..first + pos.len();
        let p = &self.class.mesh.positions[range.clone()];
        let n = &self.class.normals[range.clone()];
        let skin = &self.class.skin[range];
        let count = pos.len() / 4 * 4;
        for i in (0..count).step_by(4) {
            let rows = std::array::from_fn(|k| {
                let j = i + k;
                let (a, b) = packed::weighted::<true>(&p[j], &n[j], &skin[j], self.palette);
                pos[j] = quantise(a, self.unit);
                b
            });
            normals[i..i+4].copy_from_slice(&normalize(rows, &n[i..i+4]));
        }
        for i in count..pos.len() {
            (pos[i], normals[i]) = vertex(&p[i], &n[i], &skin[i], self.palette, self.unit);
        }
    }
}

pub(super) fn write_rows(class: &MobyClass, palette: &[packed::Columns], unit: f32,
    first: usize, pos: &mut [Point], normals: &mut [Point]) {
    Inputs { class, palette, unit }.range(first, pos, normals);
}

pub(super) fn write(class: &MobyClass, palette: &[packed::Columns], unit: f32,
    pos: &mut [Point], normals: &mut [Point], split: bool) {
    let inputs = Inputs { class, palette, unit };
    if split {
        let _span = crate::viewer::profile::span("pose_large");
        pos.par_chunks_mut(GRAIN).zip(normals.par_chunks_mut(GRAIN)).enumerate()
            .for_each(|(i, (p, n))| inputs.range(i * GRAIN, p, n));
    } else {
        inputs.range(0, pos, normals);
    }
}

// Reach is the maximum of squared lengths, starting at positive zero.
// Every lane keeps that seed on NaN (second operand of MAXPS), so the
// chunk maximum is finite or positive infinity, never NaN or minus zero.
pub(super) fn corners(rows: &[Row], dst: &mut [Point], cols: &[packed::Columns], unit: f32) -> f32 {
    let count = rows.len() / 4 * 4;
    let point = |(p, n, s): &Row| quantised_lanes(packed::weighted::<false>(p, n, s, cols).0, unit);
    let mut best = unsafe { _mm_setzero_ps() };
    for i in (0..count).step_by(4) {
        let q = std::array::from_fn(|k| point(&rows[i + k]));
        dst[i..i+4].copy_from_slice(&q.map(xyz));
        let [x, y, z, _] = transpose(q);
        unsafe {
            let xy = _mm_add_ps(_mm_mul_ps(x, x), _mm_mul_ps(y, y));
            best = _mm_max_ps(_mm_add_ps(xy, _mm_mul_ps(z, z)), best);
        }
    }
    let lanes = unsafe { std::mem::transmute::<__m128, [f32; 4]>(best) };
    let mut far = lanes.into_iter().fold(0f32, f32::max);
    for i in count..rows.len() {
        let p = xyz(point(&rows[i]));
        dst[i] = p;
        far = far.max(p[0] * p[0] + p[1] * p[1] + p[2] * p[2]);
    }
    far
}

pub(super) fn shell(rows: &[Row], cols: &[packed::Columns], unit: f32, serial: bool) -> Shell {
    let mut pts = vec![[0.; 3]; rows.len()];
    let far = if serial || rows.len() < 2 * GRAIN {
        corners(rows, &mut pts, cols, unit)
    } else {
        rows.par_chunks(GRAIN).zip(pts.par_chunks_mut(GRAIN))
            .map(|(src, dst)| corners(src, dst, cols, unit))
            .reduce(|| 0., f32::max)
    };
    Shell { pts, reach: far.sqrt() }
}
