//! Interleave consecutive positions and normals into the writer's existing
//! allocation. Only the CPU packing changes. The owner still selects runs,
//! acquires the view and drops it before the next write.
use super::{PoseEntry, PoseJob, entry};
use std::arch::x86_64::*;
use wgpu::WriteOnly;

const SIZE: usize = std::mem::size_of::<PoseEntry>();
const PAIR: usize = 2 * SIZE;
const _: () = assert!(PAIR == 48);

pub(super) fn jobs(mut rest: WriteOnly<'_, [u8]>, jobs: &[PoseJob<'_>]) {
	let _span = crate::viewer::profile::span("pw_fill");
	for j in jobs {
		let (dst, tail) = rest.split_at(j.n.checked_mul(SIZE).expect("pose byte count"));
		rest = tail;
		let (positions, p_tail) = j.ps[..j.n].as_chunks::<2>();
		let (normals, n_tail) = j.ns[..j.n].as_chunks::<2>();
		let (mut pairs, mut last) = dst.split_at(positions.len().checked_mul(PAIR).expect("pose pairs"));
		let start = pairs.as_raw_element_ptr().as_ptr();
		for (i, (p, n)) in positions.iter().zip(normals).enumerate() {
			// SAFETY: SSE2 is baseline on x86-64, and this module is
			// excluded from AVX builds. Each source array is six f32s.
			// The loads overlap, covering lanes 0..4 and 2..6 exactly.
			// split_at reserved PAIR bytes per iteration. Unaligned
			// stores cover those 48 bytes once, without ever creating
			// a reference to or reading the uninitialized destination.
			unsafe {
				let p = p.as_ptr().cast::<f32>();
				let n = n.as_ptr().cast::<f32>();
				let p0 = _mm_loadu_ps(p);         // p0 p1 p2 p3
				let p2 = _mm_loadu_ps(p.add(2));  // p2 p3 p4 p5
				let n0 = _mm_loadu_ps(n);         // n0 n1 n2 n3
				let n2 = _mm_loadu_ps(n.add(2));  // n2 n3 n4 n5
				let a = _mm_movelh_ps(p0, _mm_unpacklo_ps(p2, n0));
				let b = _mm_shuffle_ps::<0b10_01_10_01>(n0, p2);
				let c = _mm_movehl_ps(n2, _mm_unpackhi_ps(p2, n0));
				let out = start.add(i * PAIR);
				_mm_storeu_ps(out.cast(), a);          // p0 p1 p2 n0
				_mm_storeu_ps(out.add(16).cast(), b);  // n1 n2 p3 p4
				_mm_storeu_ps(out.add(32).cast(), c);  // p5 n3 n4 n5
			}
		}
		if let ([p], [n]) = (p_tail, n_tail) {
			last.copy_from_slice(bytemuck::bytes_of(&entry(p, n)));
		}
	}
}
