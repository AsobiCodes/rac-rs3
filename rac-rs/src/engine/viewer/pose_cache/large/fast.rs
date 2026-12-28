//! SSE2 only. The same three ordered joint contributions as packed::vertex,
//! including the zero accumulator. Shell corners omit the normal entirely.
use super::{fits, len, packed, skin, SPLIT_MIN};
use super::super::{Done, Form, MobyClass, Posed, lean::Shell};
use crate::viewer::profile;
use rac_formats::{anim, mobies::Skin};
use rayon::prelude::*;
use std::arch::x86_64::*;
use std::sync::Arc;
mod batch;
pub(in crate::viewer::pose_cache) mod quads;
pub(in crate::viewer::pose_cache) mod rows;

pub(in crate::viewer::pose_cache) fn enabled(c: &MobyClass, form: &Form) -> bool {
    len(c) >= 256 && (c.scale / 1024.).is_normal()
        && crate::devtune::f32("pose_fast", 0.) > 0.5
        && crate::devtune::f32("pose_columns", 1.) > 0.5
        && (form.is_none() || crate::devtune::f32("shell_positions", 1.) > 0.5)
}

// SAFETY: all intrinsics here use registers and baseline x86-64 features.
// An __m128 has exactly the four f32 lanes copied out below.
#[inline(always)]
fn xyz(a: __m128) -> [f32; 3] {
    let [x, y, z, _] = unsafe { std::mem::transmute::<__m128, [f32; 4]>(a) };
    [x, y, z]
}

#[inline(always)]
fn quantise(a: __m128, unit: f32) -> [f32; 3] {
    xyz(quantised_lanes(a, unit))
}

#[inline(always)]
fn quantised_lanes(a: __m128, unit: f32) -> __m128 {
    unsafe {
        let scale = _mm_set1_ps(unit);
        let x = _mm_div_ps(a, scale);
        // As in anim::vu0_quantise: saturating truncation to i32, then the
        // low 16 bits interpreted as signed. CVTT gives INT_MIN for NaN
        // and either overflow. Its low half is already zero for NaN and
        // negative overflow. Positive overflow requires 0xffff instead.
        let high = _mm_cmpge_ps(x, _mm_set1_ps(2147483648.));
        let words = _mm_or_si128(_mm_cvttps_epi32(x), _mm_castps_si128(high));
        let signed = _mm_srai_epi32::<16>(_mm_slli_epi32::<16>(words));
        _mm_mul_ps(_mm_cvtepi32_ps(signed), scale)
    }
}

#[inline(always)]
fn vertex(p: &[f32; 3], n: &[f32; 3], s: &Skin, cols: &[packed::Columns], unit: f32) -> ([f32; 3], [f32; 3]) {
    let (a, b) = packed::weighted::<true>(p, n, s, cols);
    let [x, y, z] = xyz(b);
    let length = (x*x + y*y + z*z).sqrt();
    let normal = if length > 0. {
        unsafe { xyz(_mm_div_ps(b, _mm_set1_ps(length))) }
    } else { *n };
    (quantise(a, unit), normal)
}

pub(in crate::viewer::pose_cache) fn pose(c: &MobyClass, mats: &[[f32; 12]], form: &Form,
    spare: Option<Posed>, serial: bool, shell_buffer: Option<Vec<[f32; 3]>>) -> Done {
    let n = len(c);
    // Skin indices are bytes. Metal packets still use the original palette.
    let palette = || packed::palette(&mats[..mats.len().min(256)]);
    let unit = c.scale / 1024.;
    if let Some(f) = form && spare.as_ref().is_some_and(|s| fits(s, n)) {
        if let Some(plan) = &f.corners.quads {
            let _span = profile::span("pose_quads");
            let small_extra = shell_buffer.is_some() && f.extra.rows.len() <= 4096;
            let shell = plan.bend(mats, unit, serial, shell_buffer);
            let (mut pos, mut normals) = spare.unwrap();
            if !f.extra.at.is_empty() {
                let cols = palette();
                if small_extra {
                    // This fits one existing Rayon grain. Write the same
                    // sparse vertices directly into the exclusive body.
                    for (&i, (p, n, s)) in f.extra.at.iter().zip(&f.extra.rows) {
                        (pos[i], normals[i]) = vertex(p, n, s, &cols, unit);
                    }
                } else {
                    let extra = f.extra.map(serial, |(p, n, s)| vertex(p, n, s, &cols, unit));
                    for (&i, (p, n)) in f.extra.at.iter().zip(extra) {
                        pos[i] = p;
                        normals[i] = n;
                    }
                }
            }
            return (Arc::new((pos, normals)), Some((f.clone(), Arc::new(shell))));
        }
        let cols = palette();
        let shell = if f.corners.rows.len() >= 256 && crate::devtune::f32("pose_batch", 0.) > 0.5 {
            batch::shell(&f.corners.rows, &cols, unit, serial)
        } else {
            let pts = f.corners.map(serial, |(p, normal, s)| {
                quantise(packed::weighted::<false>(p, normal, s, &cols).0, unit)
            });
            Shell::from_points(pts)
        };
        // Keep the existing extra-vertex scatter and untouched rows.
        let posed = skin(c, mats, spare, Some(f), serial);
        return (Arc::new(posed), Some((f.clone(), Arc::new(shell))));
    }

    let cols = palette();
    let (mut pos, mut normals) = spare.unwrap_or_default();
    let split = n >= SPLIT_MIN && crate::devtune::f32("pose_split", 1.) >= 0.5;
    if pos.len() >= n && normals.len() >= n && crate::devtune::f32("pose_batch", 0.) > 0.5 {
        // Exclusive spare. Drop the old metal suffix before appending
        // this pose's metal packets through the ordinary evaluator.
        pos.truncate(n);
        normals.truncate(n);
        batch::write(c, &cols, unit, &mut pos, &mut normals, split);
    } else if split {
        let _span = profile::span("pose_large");
        c.mesh.positions.par_iter().zip(&c.normals).zip(&c.skin)
            .with_min_len(4096)
            .map(|((p, normal), s)| vertex(p, normal, s, &cols, unit))
            .unzip_into_vecs(&mut pos, &mut normals);
    } else {
        pos.clear();
        normals.clear();
        pos.reserve(n);
        normals.reserve(n);
        for ((p, normal), s) in c.mesh.positions.iter().zip(&c.normals).zip(&c.skin) {
            let (p, normal) = vertex(p, normal, s, &cols, unit);
            pos.push(p);
            normals.push(normal);
        }
    }
    // With no matching spare, all vertices were just bent. Gather shell
    // corners in form order instead of evaluating their joints twice.
    let shell = form.as_ref().map(|f| {
        let mut pts = shell_buffer.filter(|v| v.len() == f.corners.at.len()).unwrap_or_default();
        pts.clear();
        pts.extend(f.corners.at.iter().map(|&i| pos[i]));
        (f.clone(), Arc::new(Shell::from_points(pts)))
    });
    if !c.metal.is_empty() {
        let (p, normal) = anim::skin_metal(c, mats);
        pos.extend(p);
        normals.extend(normal);
    }
    (Arc::new((pos, normals)), shell)
}
