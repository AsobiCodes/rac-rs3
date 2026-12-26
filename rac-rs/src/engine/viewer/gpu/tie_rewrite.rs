//! Select a rewrite once per batch. A direct colour stream is independent of
//! the geometry morph factor. Only a three-slot vertex needs the VU blends.
use super::*;
use crate::viewer::tiegpu::Job;
use std::ops::Range;

const SMALL_BATCH: usize = 512;

thread_local! {
	static FAT: std::cell::RefCell<Vec<[f32; 4]>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Tiny streams can cost more to dispatch than to fill. Bound the total bytes
/// of the batch, so many small objects still take the compute path together.
pub(super) fn route(scene: &mut Scene, jobs: &mut [Job], check: bool, queue: &GatedQueue) {
	let Some(g) = scene.tie_gpu.as_mut() else { return };
	let mut budget = SMALL_BATCH;
	let small = !check
		&& jobs.iter().all(|&(i, l, ..)| {
			let n = scene.tie_vranges[i][l].len();
			if n > budget || !scene.tie_tris[i][l].is_empty() {
				return false;
			}
			budget -= n;
			true
		});
	// Refresh eligibility before choosing a writer. Even an offscreen
	// relight can invalidate the layout or the previous colour domain.
	g.flush_caps(queue, &scene.tie_cols);
	for job in jobs {
		let fat = scene.tie_fat[job.0][job.1];
		*job = if small { g.cpu_job(*job, fat) } else { g.route(*job, fat, check) };
	}
}

// A curved render edge has two colour sources and an unused third slot.
#[inline]
fn direct(cols: &[[f32;4]], [x,y,z]:[usize;3])->[f32;4] {
	let c=cols[x];
	if z==usize::MAX {
		return std::array::from_fn(|k|((c[k].floor()+cols[y][k].floor())*0.5).floor());
	}
	[c[0].floor(),c[1].floor(),c[2].floor(),c[3]]
}

pub(super) fn cpu(scene: &mut Scene, jobs: &[Job], check: bool) -> Vec<Range<usize>> {
	let sel: Vec<_> = jobs.iter().filter(|j| check || !j.5).collect();
	if sel.is_empty() {
		return Vec::new();
	}
	let ranges: Vec<_> = sel.iter().map(|j| scene.tie_vranges[j.0][j.1].clone()).collect();
	let _span = profile::span("ct_rewrite");
	let (base, morph, slots, cols, qdep, tri, tris) = (
		&scene.tie_base,
		&scene.tie_morph,
		&scene.tie_slots,
		&scene.tie_cols,
		&scene.tie_qdep,
		&scene.tie_tri,
		&scene.tie_tris,
	);
	let rewrite = |k: usize, off: usize, verts: &mut [Vertex]| {
		let (i, lod, q, moved, all, _) = *sel[k];
		let at = ranges[k].start + off;
		// A nonempty triple table is the authoritative indication of a
		// blended vertex. A mesh with direct colours can still morph.
		if !check && tris[i][lod].is_empty() {
			for (d, v) in verts.iter_mut().enumerate() {
				let j = at + d;
				if moved && (all || qdep[j]) {
					v.pos = ties::morphed(base[j], morph[j], q);
				}
				// A stale colour stream, first use or GPU-to-CPU transition
				// always sets all. Otherwise this range already has its RGB.
				if all {
					let c = direct(&cols[i],slots[j].0);
					v.colour = [c[0] / 128.0, c[1] / 128.0, c[2] / 128.0, -2.0];
				}
			}
			return;
		}
		// Preserve the original mixed path and the independent CPU reference
		// when the GPU comparison diagnostic is enabled.
		let tc = ties::TieColours::new(&cols[i], q);
		FAT.with_borrow_mut(|fat| {
			fat.clear();
			fat.extend(tris[i][lod].iter().map(|&t| tc.colour((t, true))));
			for (d, v) in verts.iter_mut().enumerate() {
				let j = at + d;
				if !all && !qdep[j] {
					continue;
				}
				if moved {
					v.pos = ties::morphed(base[j], morph[j], q);
				}
				let c = if slots[j].1 { fat[tri[j] as usize] } else { direct(&cols[i],slots[j].0) };
				v.colour = [c[0] / 128.0, c[1] / 128.0, c[2] / 128.0, -2.0];
			}
		});
	};
	if ranges.iter().map(Range::len).sum::<usize>() <= SMALL_BATCH {
		for (k, r) in ranges.iter().enumerate() {
			rewrite(k, 0, &mut scene.tie_verts[r.clone()]);
		}
	} else {
		super::scene_build::par_chunked(&mut scene.tie_verts, &ranges, rewrite);
	}
	if check {
		return ranges.into_iter().zip(sel).filter_map(|(r, j)| (!j.5).then_some(r)).collect();
	}
	ranges
}
