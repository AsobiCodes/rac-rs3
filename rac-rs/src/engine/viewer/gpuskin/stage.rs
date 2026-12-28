//! Write a consecutive pose run into the existing staging allocation.
//! Only disjoint byte ranges cross threads. The render thread owns the
//! view and drops it in its original place after all ranges are filled.
use super::{PoseEntry, PoseJob, entry};
use rayon::prelude::*;
use wgpu::WriteOnly;

const SIZE: usize = std::mem::size_of::<PoseEntry>();
const BLOCK: usize = 4096;
const BYTES: usize = BLOCK * SIZE;

pub(super) fn enabled(bytes: usize) -> bool {
	bytes >= 1024 * SIZE && crate::devtune::f32("pose_stage", 0.) > 0.5
}

pub(super) fn fill(dst: WriteOnly<'_, [u8]>, jobs: &[PoseJob<'_>]) {
	let _pack = crate::viewer::profile::span("pw_pack");
	let first = jobs[0].base;
	if dst.len() < 4 * BYTES || crate::viewer::bgpool::local_frame_threads() < 2 {
		range(dst, jobs, first);
		return;
	}

	// WriteOnly<[u8; BYTES]> is a movable exclusive write handle. This
	// vector holds one handle per block, never a copy of the pose data.
	let (blocks, tail) = dst.into_chunks::<BYTES>();
	let start = first + blocks.len() * BLOCK;
	let blocks: Vec<_> = blocks.into_iter().collect();
	blocks.into_par_iter().enumerate().for_each(|(i, block)| {
		range(block.into(), jobs, first + i * BLOCK);
	});
	if !tail.is_empty() { range(tail, jobs, start); }
}

// A block may begin inside one job, cover several more and stop partway
// through the next. Include the same short clean gaps as pose_runs.
fn range(mut dst: WriteOnly<'_, [u8]>, jobs: &[PoseJob<'_>], mut at: usize) {
	let skip = jobs.partition_point(|j| j.base + j.n <= at);
	for j in &jobs[skip..] {
		let from = at - j.base;
		let n = (j.n - from).min(dst.len() / SIZE);
		let (here, rest) = dst.split_at(n * SIZE);
		pack(here, &j.ps[from..from+n], &j.ns[from..from+n]);
		dst = rest;
		if dst.is_empty() { return; }
		at += n;
	}
	assert!(dst.is_empty());
}

// Position and normal are copied verbatim, including signed zeros and
// payloads. Group four consecutive records per write_iter length check.
#[inline]
fn pack(dst: WriteOnly<'_, [u8]>, ps: &[[f32; 3]], ns: &[[f32; 3]]) {
	let rows = dst.into_chunks::<SIZE>().0;
	let (four, tail) = rows.into_chunks::<4>();
	let (p, pt) = ps.as_chunks::<4>();
	let (n, nt) = ns.as_chunks::<4>();
	four.write_iter(p.iter().zip(n).map(|(p, n)| {
		std::array::from_fn(|i| bytemuck::cast::<PoseEntry, [u8; SIZE]>(entry(&p[i], &n[i])))
	}));
	tail.write_iter(pt.iter().zip(nt).map(|(p, n)| bytemuck::cast::<PoseEntry, [u8; SIZE]>(entry(p, n))));
}
