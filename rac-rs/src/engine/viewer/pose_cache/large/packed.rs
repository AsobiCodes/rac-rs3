use std::arch::x86_64::*;
use rac_formats::mobies::Skin;
pub(super) type Columns = [__m128; 4];

pub(super) fn palette(mats: &[[f32;12]]) -> Vec<Columns> {
    mats.iter().map(|m| std::array::from_fn(|i| {
        // SSE2 is a baseline feature on x86-64. No unaligned source loads.
        unsafe { _mm_setr_ps(m[i], m[i+4], m[i+8], 0.) }
    })).collect()
}

#[inline(always)]
pub(super) fn weighted<const NORMALS: bool>(p:&[f32;3], n:&[f32;3], s:&Skin, mats:&[Columns]) -> (__m128,__m128) {
    // All operations are register-only SSE. No reassociation or approximate
    // reciprocal: the PAL fixed-point conversion is sensitive at boundaries.
    unsafe {
        let mut a = _mm_setzero_ps();
        let mut b = a;
        for k in 0..3 {
            if s.weights[k] == 0. { continue; }
            let Some(m) = mats.get(s.joints[k] as usize) else { continue };
            let w = _mm_set1_ps(s.weights[k]);
            let dot = |v:&[f32;3]| _mm_add_ps(
                _mm_add_ps(_mm_mul_ps(m[0],_mm_set1_ps(v[0])),_mm_mul_ps(m[1],_mm_set1_ps(v[1]))),
                _mm_mul_ps(m[2],_mm_set1_ps(v[2])));
            a = _mm_add_ps(a,_mm_mul_ps(w,_mm_add_ps(dot(p),m[3])));
            if NORMALS { b = _mm_add_ps(b,_mm_mul_ps(w,dot(n))); }
        }
        (a,b)
    }
}

#[inline(always)]
pub(super) fn vertex(p:&[f32;3], n:&[f32;3], s:&Skin, mats:&[Columns], unit:f32)
    -> ([f32;3],[f32;3]) {
    let (a,b) = weighted::<true>(p,n,s,mats);
    let (a,b) = unsafe {
        (std::mem::transmute::<__m128,[f32;4]>(a),std::mem::transmute::<__m128,[f32;4]>(b))
    };
    let len = (b[0]*b[0]+b[1]*b[1]+b[2]*b[2]).sqrt();
    ([a[0],a[1],a[2]].map(|x| ((x/unit) as i32 as i16) as f32 * unit),
     if len>0. { [b[0],b[1],b[2]].map(|x| x/len) } else { *n })
}
