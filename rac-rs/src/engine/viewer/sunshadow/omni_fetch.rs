//! RAC_TUNE omni_fetch=2. Count the final indirect commands after face
//! culling, opacity checks and merging. Each run issues one multi-draw.
use super::{Scratch, Src};

#[derive(Default)]
struct Counts {
	calls: usize,
	draws: u64,
	tris: u64,
}

pub(super) fn report(faces: usize, sc: &Scratch) {
	let mut streamed = Counts::default();
	let mut regular = Counts::default();
	for &(_, src, offset, n) in &sc.runs {
		let counts = match src {
			Src::ActorStream | Src::PropStream => &mut streamed,
			Src::Props | Src::PropsCut => &mut regular,
			_ => continue,
		};
		let start = offset as usize / 20;
		counts.calls += 1;
		counts.draws += u64::from(n);
		for row in &sc.args[start..start + n as usize] {
			counts.tris += u64::from(row[0] / 3) * u64::from(row[1]);
		}
	}
	eprintln!("omni_fetch faces={faces} ready={} stream_calls={} stream_draws={} stream_tris={} regular_calls={} regular_draws={} regular_tris={}",
		sc.posed.active, streamed.calls, streamed.draws, streamed.tris, regular.calls, regular.draws, regular.tris);
}
