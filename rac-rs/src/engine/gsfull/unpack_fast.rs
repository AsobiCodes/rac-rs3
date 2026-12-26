//! UNPACK without mask and without fill vectors, modes 0 and 1: the same result as `unpack_core`, one SSE step per vector. Every other
//! case, and a source shorter than the vectors need, is refused (false): the caller goes on with `unpack_core`.
use std::arch::x86_64::*;

pub(super) fn have() -> bool {
    static H: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *H.get_or_init(|| std::arch::is_x86_feature_detected!("sse4.1"))
}

#[allow(clippy::too_many_arguments)]
#[inline]
pub(super) fn unpack(src: &[u32], cmd: u32, imm: u32, num: u32, base: usize, cl: u32, wl: u32, mode: u32, row: &[u32; 4], mem: &mut [[u32; 4]]) -> bool {
    let (vn, vl) = ((cmd >> 2) & 3, cmd & 3);
    let (cl, wl) = (cl.max(1) as usize, wl.max(1) as usize);
    let n = num as usize;
    if cmd & 0x10 != 0 || wl > cl || mode > 1 || vl == 3 || mem.len() != 1024 || !have() {
        return false;
    }
    let bytes = (vn as usize + 1) * (4 >> vl);
    if src.len() * 4 < n * bytes {
        return false;
    }
    let row = if mode == 1 { *row } else { [0; 4] };
    // SAFETY: SSE4.1 is there; the source holds n * bytes bytes (`load` reads no byte past its end); `mem` has 1024 qwords.
    unsafe {
        let s = src.as_ptr().cast::<u8>();
        let end = src.len() * 4;
        match (vl, imm & 0x4000 != 0) {
            (0, _) => go::<0, false>(s, end, vn, bytes, n, base, cl, wl, row, mem),
            (1, false) => go::<1, false>(s, end, vn, bytes, n, base, cl, wl, row, mem),
            (1, true) => go::<1, true>(s, end, vn, bytes, n, base, cl, wl, row, mem),
            (_, false) => go::<2, false>(s, end, vn, bytes, n, base, cl, wl, row, mem),
            (_, true) => go::<2, true>(s, end, vn, bytes, n, base, cl, wl, row, mem),
        }
    }
    true
}

#[allow(clippy::too_many_arguments)]
#[target_feature(enable = "sse4.1")]
unsafe fn go<const VL: u32, const USN: bool>(s: *const u8, end: usize, vn: u32, bytes: usize, n: usize, base: usize, cl: usize, wl: usize, row: [u32; 4], mem: &mut [[u32; 4]]) {
    unsafe {
        let r = _mm_loadu_si128(row.as_ptr().cast());
        let full = 16usize >> VL; // bytes one load takes
        let (mut a, mut cyc, mut at) = (base & 0x3ff, 0usize, 0usize);
        for _ in 0..n {
            let mut tmp = [0u8; 16];
            let p = if at + full <= end {
                s.add(at)
            } else {
                std::ptr::copy_nonoverlapping(s.add(at), tmp.as_mut_ptr(), (end - at).min(16));
                tmp.as_ptr()
            };
            let v = match VL {
                0 => _mm_loadu_si128(p.cast()),
                1 => {
                    let x = _mm_loadl_epi64(p.cast());
                    if USN { _mm_cvtepu16_epi32(x) } else { _mm_cvtepi16_epi32(x) }
                }
                _ => {
                    let x = _mm_cvtsi32_si128(p.cast::<i32>().read_unaligned());
                    if USN { _mm_cvtepu8_epi32(x) } else { _mm_cvtepi8_epi32(x) }
                }
            };
            let v = match vn {
                0 => _mm_shuffle_epi32::<0>(v),
                1 => _mm_shuffle_epi32::<0x44>(v),
                _ => v,
            };
            let v = _mm_add_epi32(v, r);
            let d = mem.get_unchecked_mut(a).as_mut_ptr().cast::<__m128i>();
            _mm_storeu_si128(d, if vn == 2 { _mm_blend_epi16::<0xc0>(v, _mm_loadu_si128(d)) } else { v });
            at += bytes;
            cyc += 1;
            a = if cyc == wl {
                cyc = 0;
                (a + 1 + cl - wl) & 0x3ff
            } else {
                (a + 1) & 0x3ff
            };
        }
    }
}
