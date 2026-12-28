//! Packed XYZ positions. No input alignment or fourth vertex component
//! required. The scalar tail and unusual local points still use world().
use super::{Arc, Body, Matrix, Point, Row, Triangle, sound, stream};
#[cfg(all(target_arch = "x86_64", not(target_feature = "avx")))]
use super::super::world;

pub(super) fn same_faces(old: &[Triangle], input: &[(u32, Triangle)], base: u32) -> bool {
    // Drop the texture words and compare the complete ordered local triples.
    // No wrapping addition of untrusted indices. The cached triples were
    // validated at this exact base before the row became reusable.
    if let Some((a, b)) = old.first().zip(input.first())
        && a.map(|i| i - base) != b.1 { return false; }
    let (a, tail) = old.as_chunks::<8>();
    let (b, rest) = input.as_chunks::<8>();
    let mut diff = [0u32; 12];
    for (a, b) in a.iter().zip(b) {
        for j in 0..12 {
            let i = j / 3;
            let k = j % 3;
            diff[j] |= ((a[i][k] - base) ^ b[i].1[k]) | ((a[i + 4][k] - base) ^ b[i + 4].1[k]);
        }
    }
    diff == [0; 12] && tail.iter().zip(rest).all(|(a, b)| a.map(|i| i - base) == b.1)
}

// Preserve mesh order while validating four complete triangles at a
// time. Invalid input returns to the ordinary per-face filter.
pub(super) fn append(body: &Body<'_>, base: u32, tri: &mut Vec<Triangle>) -> bool {
    let count = body.points.len() as u32;
    let start = tri.len();
    let (groups, rest) = body.faces.as_chunks::<4>();
    let mut invalid = [0u32; 12];
    for group in groups {
        let local = group.map(|(_, f)| f);
        for i in 0..12 {
            invalid[i] |= u32::from(local[i / 3][i % 3] >= count);
        }
        tri.extend_from_slice(&local.map(|f| f.map(|i| i.wrapping_add(base))));
    }
    if invalid != [0; 12] || rest.iter().any(|(_, f)| f.iter().any(|&i| i >= count)) {
        tri.truncate(start);
        return false;
    }
    tri.extend(rest.iter().map(|(_, f)| f.map(|i| i + base)));
    true
}

// The contiguous path can use SIMD. Ordered sampling gathers only the
// requested corners, never the older positions between them.
pub(super) fn gather(dst: &mut [Point], body: &Body<'_>) {
    if let Some(at) = body.points.samples {
        for (out, &i) in dst.iter_mut().zip(at) { *out = body.points.all[i]; }
    } else {
        dst.copy_from_slice(body.points.all);
    }
}

// Failure goes straight to the ordinary append, truncating this row
// before any potentially partial destination can be used again.
pub(super) fn refresh(row: &mut Row, dst: &mut [Point], body: &Body<'_>, matrix: Matrix) -> bool {
    if body.local {
        if body.points.same(dst) {
            return matrix == row.matrix || local(dst, body);
        }
        gather(dst, body);
        if !local(dst, body) { return false; }
    } else {
        let Some(source) = row.source.as_mut() else { return false };
        if matrix == row.matrix && body.points.same(source) { return true; }
        // Gather samples exactly once, in the order used by the shell.
        // Snapshot updates must never overwrite the other allocation.
        if let Some(unique) = Arc::get_mut(source) {
            gather(unique, body);
        } else {
            *source = body.points.snapshot();
        }
        if !transform(dst, source, body) { return false; }
    }
    row.version = crate::viewer::pose_cache::new_token();
    true
}

pub(super) fn local(points: &[Point], body: &Body<'_>) -> bool {
    #[cfg(all(target_arch = "x86_64", not(target_feature = "avx")))]
    if simd::bounded(points.as_flattened()) { return true; }
    sound(points, &body.rows, &body.origin)
}

pub(super) fn transform(dst: &mut [Point], src: &[Point], body: &Body<'_>) -> bool {
    #[cfg(all(target_arch = "x86_64", not(target_feature = "avx")))]
    if src.len() >= 16 { return simd::transform(dst, src, body); }
    stream::transform(dst, src, body)
}

#[cfg(all(target_arch = "x86_64", not(target_feature = "avx")))]
mod simd {
    use super::{Body, Point, world};
    use std::arch::x86_64::*;

    // Compare magnitudes by integer order, including all non-finite bit
    // patterns above 450. No horizontal reduction inside the loop.
    pub(super) fn bounded(values: &[f32]) -> bool {
        let (groups, rest) = values.as_chunks::<16>();
        // SAFETY: SSE2 is baseline on x86-64. Offsets 0,4,8,12 each
        // name a complete four-float vector in a sixteen-float group.
        unsafe {
            let mut bad = [_mm_setzero_si128(); 4];
            let mask = _mm_set1_epi32(i32::MAX);
            let limit = _mm_set1_epi32(450f32.to_bits() as i32);
            for g in groups {
                for j in 0..4 {
                    let v = _mm_loadu_si128(g.as_ptr().add(4 * j).cast());
                    let over = _mm_cmpgt_epi32(_mm_and_si128(v, mask), limit);
                    bad[j] = _mm_or_si128(bad[j], over);
                }
            }
            bad.iter().all(|&b| _mm_movemask_epi8(b) == 0)
                && rest.iter().all(|v| v.abs() <= 450.)
        }
    }

    pub(super) fn transform(dst: &mut [Point], src: &[Point], body: &Body<'_>) -> bool {
        let (input, rest) = src.as_chunks::<4>();
        let (output, tail) = dst.as_chunks_mut::<4>();
        // SAFETY: three unaligned vectors at offsets 0,4,8 cover exactly
        // four XYZ points. No read or write extends into the next group.
        unsafe {
            let limit = _mm_set1_ps(1e5);
            let mask = _mm_castsi128_ps(_mm_set1_epi32(i32::MAX));
            let mut valid = [_mm_castsi128_ps(_mm_set1_epi32(-1)); 3];
            for (g, o) in input.iter().zip(output) {
                let p = g.as_flattened().as_ptr();
                let a = _mm_loadu_ps(p);         // x0 y0 z0 x1
                let b = _mm_loadu_ps(p.add(4));  // y1 z1 x2 y2
                let c = _mm_loadu_ps(p.add(8));  // z2 x3 y3 z3
                let yz = _mm_shuffle_ps::<0b01_00_10_01>(a, b);
                let xy = _mm_shuffle_ps::<0b10_01_11_10>(b, c);
                let x = _mm_shuffle_ps::<0b10_00_11_00>(a, xy);
                let y = _mm_shuffle_ps::<0b11_01_10_00>(yz, xy);
                let z = _mm_shuffle_ps::<0b11_00_11_01>(yz, c);
                // Keep world()'s addition order, including the origin first.
                let [x, y, z] = [0, 1, 2].map(|j| {
                    let mut q = _mm_set1_ps(body.origin[j]);
                    q = _mm_add_ps(q, _mm_mul_ps(x, _mm_set1_ps(body.rows[0][j])));
                    q = _mm_add_ps(q, _mm_mul_ps(y, _mm_set1_ps(body.rows[1][j])));
                    q = _mm_add_ps(q, _mm_mul_ps(z, _mm_set1_ps(body.rows[2][j])));
                    valid[j] = _mm_and_ps(valid[j], _mm_cmple_ps(_mm_and_ps(q, mask), limit));
                    q
                });
                let zx = _mm_shuffle_ps::<0b11_01_10_00>(z, x); // z0 z2 x1 x3
                let a = _mm_shuffle_ps::<0b10_00_01_00>(_mm_unpacklo_ps(x, y), zx);
                let b = _mm_shuffle_ps::<0b01_00_11_10>(_mm_unpacklo_ps(y, z), _mm_unpackhi_ps(x, y));
                let c = _mm_shuffle_ps::<0b11_10_11_01>(zx, _mm_unpackhi_ps(y, z));
                let p = o.as_flattened_mut().as_mut_ptr();
                _mm_storeu_ps(p, a);
                _mm_storeu_ps(p.add(4), b);
                _mm_storeu_ps(p.add(8), c);
            }
            if valid.iter().any(|&v| _mm_movemask_ps(v) != 15) { return false; }
        }
        for (q, p) in tail.iter_mut().zip(rest) { *q = world(p, &body.rows, &body.origin); }
        tail.as_flattened().iter().all(|x| x.abs() <= 1e5)
    }
}
