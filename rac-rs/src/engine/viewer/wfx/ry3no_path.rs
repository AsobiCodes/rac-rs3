//! G44 needs the current raw sample at index zero. R4 now supplies unblended
//! previous samples, so a redraw never has to read the advancing worker ring.
use super::super::{look_ry3no, track};

#[derive(Default)]
pub(in super::super) struct Path {
	pts: [[f32; 3]; track::HIST],
	n: usize,
}

impl Path {
	pub(in super::super) fn points(&self) -> &[[f32; 3]] { &self.pts[..self.n] }
}

pub(in super::super) fn sample(key: u64, current: [f32; 3], previous: &[[f32; 3]]) -> Option<Path> {
	if !look_ry3no::active((key >> 32) as u8) { return None; }
	let mut path = Path::default();
	let n = previous.len().min(track::HIST - 1);
	path.pts[0] = current;
	path.pts[1..1+n].copy_from_slice(&previous[..n]);
	path.n = n + 1;
	Some(path)
}
