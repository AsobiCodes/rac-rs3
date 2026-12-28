//! Prepare on the existing form worker. Each packet shares a sequence of
//! active joints. Each lane retains its own point, weights and output index.
//! Keep scatter local to a single worker's contiguous destination slice.
use super::{Shell, batch::transpose, quantised_lanes, xyz};
use crate::viewer::pose_cache::lean::Row;
use rayon::prelude::*;
use std::arch::x86_64::*;

const STEP: usize = 4096;
type Point = [f32; 3];

#[repr(C, align(16))]
struct Quad {
    p: [[f32; 4]; 3],
    w: [[f32; 4]; 3],
    at: [u16; 4],
    joints: [u8; 3],
    count: u8,
}

pub(in crate::viewer::pose_cache) struct Plan {
    chunks: Vec<Vec<Quad>>,
    len: usize,
}

impl Plan {
    pub(in crate::viewer::pose_cache) fn new(rows: &[Row]) -> Self {
        let mut open = crate::fxhash::FxMap::<u32, (usize, usize)>::default();
        let chunks = rows.chunks(STEP).map(|src| {
            open.clear();
            let mut quads = Vec::with_capacity(src.len().div_ceil(4) + 32);
            for (i, (p, _, skin)) in src.iter().enumerate() {
                let mut joints = [0; 3];
                let mut weights = [0.; 3];
                let mut count = 0;
                for k in 0..3 {
                    if skin.weights[k] == 0. { continue; }
                    joints[count] = skin.joints[k];
                    weights[count] = skin.weights[k];
                    count += 1;
                }
                let key = u32::from_le_bytes([joints[0], joints[1], joints[2], count as u8]);
                let (index, lane) = open.entry(key).or_insert((0, 4));
                if *lane == 4 {
                    // Partial packets repeat the first lane. Identical stores
                    // and max contributions stay inside this chunk.
                    *index = quads.len();
                    *lane = 1;
                    quads.push(Quad {
                        p: (*p).map(|x| [x; 4]), w: weights.map(|x| [x; 4]),
                        at: [i as u16; 4], joints, count: count as u8,
                    });
                } else {
                    let q = &mut quads[*index];
                    for j in 0..3 {
                        q.p[j][*lane] = p[j];
                        q.w[j][*lane] = weights[j];
                    }
                    q.at[*lane] = i as u16;
                    *lane += 1;
                }
            }
            quads
        }).collect();
        Self { chunks, len: rows.len() }
    }

    pub(super) fn bend(&self, mats: &[[f32; 12]], unit: f32, serial: bool,
        spare: Option<Vec<Point>>) -> Shell {
        // new() assigns a lane to every source index, including zero-joint
        // rows. Padding repeats an existing lane, so all destinations are
        // overwritten before publication and no old coordinate contributes.
        let mut pts = spare.filter(|v| v.len() == self.len)
            .unwrap_or_else(|| vec![[0.; 3]; self.len]);
        let far = if serial || self.len < 2 * STEP {
            self.chunks.iter().zip(pts.chunks_mut(STEP))
                .map(|(src, dst)| bend_chunk(src, dst, mats, unit)).fold(0., f32::max)
        } else {
            self.chunks.par_iter().zip(pts.par_chunks_mut(STEP))
                .map(|(src, dst)| bend_chunk(src, dst, mats, unit)).reduce(|| 0., f32::max)
        };
        Shell { pts, reach: far.sqrt() }
    }
}

#[inline(always)]
fn lanes(a: [f32; 4]) -> __m128 {
    // All four lanes have the same size and representation as the source.
    unsafe { std::mem::transmute::<[f32; 4], __m128>(a) }
}

fn bend_chunk(src: &[Quad], dst: &mut [Point], mats: &[[f32; 12]], unit: f32) -> f32 {
    // SSE2 baseline, register operations only. Each dot and each ordered
    // weighted add follows packed::weighted, including the zero accumulator.
    unsafe {
        let zero = _mm_setzero_ps();
        let mut best = zero;
        for q in src {
            let [px, py, pz] = q.p.map(lanes);
            let mut acc = [zero; 3];
            for k in 0..q.count as usize {
                let Some(m) = mats.get(q.joints[k] as usize) else { continue };
                let w = lanes(q.w[k]);
                for r in 0..3 {
                    let x = _mm_mul_ps(_mm_set1_ps(m[4*r]), px);
                    let y = _mm_mul_ps(_mm_set1_ps(m[4*r+1]), py);
                    let z = _mm_mul_ps(_mm_set1_ps(m[4*r+2]), pz);
                    let dot = _mm_add_ps(_mm_add_ps(x, y), z);
                    let t = _mm_add_ps(dot, _mm_set1_ps(m[4*r+3]));
                    acc[r] = _mm_add_ps(acc[r], _mm_mul_ps(w, t));
                }
            }
            let [x, y, z] = acc.map(|v| quantised_lanes(v, unit));
            let xy = _mm_add_ps(_mm_mul_ps(x, x), _mm_mul_ps(y, y));
            best = _mm_max_ps(_mm_add_ps(xy, _mm_mul_ps(z, z)), best);
            for (idx, v) in q.at.into_iter().zip(transpose([x, y, z, zero])) {
                dst[idx as usize] = xyz(v);
            }
        }
        std::mem::transmute::<__m128, [f32; 4]>(best).into_iter().fold(0., f32::max)
    }
}
