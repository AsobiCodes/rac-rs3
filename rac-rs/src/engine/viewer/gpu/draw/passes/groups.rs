//! RAC_GPU_PASSES + fx_laps=3. Partition the entire sprite list without
//! reordering, duplicating or splitting a draw. Repeated labels add into
//! one gpupass row. A lap is an interval, so even gaps between the groups
//! selected under pressure need a timestamp before the next named group.
use super::{Vertex, lap};
use crate::viewer::passtime;
use wgpu::RenderPass;

type Run = (bool, bool, u32, u32, u32);
type Matrix = [[f32; 4]; 4];
const LIMIT: usize = 96;

pub(super) fn wanted() -> bool {
	let field = crate::viewer::framecsv::FIELD.load(std::sync::atomic::Ordering::Relaxed);
	let from = crate::devtune::f32("fx_from", 1700.) as u64;
	let to = crate::devtune::f32("fx_to", 2175.) as u64;
	(from..=to).contains(&field)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
	Plate(u8),
	Other(&'static str),
}

#[derive(Clone, Copy)]
struct Group {
	start: usize,
	end: usize,
	kind: Kind,
	area: f32,
	focus: &'static str,
}

impl Group {
	fn stamp(&self, pass: &mut RenderPass<'_>) {
		passtime::lap_with(pass, || match self.kind {
			Kind::Plate(k) => format!("fx plate {k}{}", self.focus),
			Kind::Other(kind) => format!("fx {kind}{}", self.focus),
		});
	}
}

// A ranking aid only, never a draw predicate. Sum the clipped screen
// bounding boxes of all quads (including the duplicated last corner of a
// layer triangle). A near-plane crossing can cover the entire screen.
fn area(verts: &[Vertex], m: &Matrix) -> f32 {
	let mut low = [1f32; 2];
	let mut high = [-1f32; 2];
	let mut ahead = 0;
	for v in verts {
		let [x, y, z] = v.pos;
		let clip = |r: usize| x*m[0][r] + y*m[1][r] + z*m[2][r] + m[3][r];
		let w = clip(3);
		if !(w > 0.) { continue; }
		ahead += 1;
		for axis in 0..2 {
			let q = (clip(axis) / w).clamp(-1., 1.);
			low[axis] = low[axis].min(q);
			high[axis] = high[axis].max(q);
		}
	}
	match ahead {
		0 => 0.,
		4 => (high[0]-low[0]) * (high[1]-low[1]),
		_ => 4.,
	}
}

fn kind(v: &Vertex, additive: bool) -> Kind {
	let [m, _, _, tag] = v.light;
	if (tag == -16. || tag == -17.) && m > 0. && m == m as u8 as f32 {
		Kind::Plate(m as u8)
	} else if tag == -5. {
		Kind::Other("surface")
	} else if additive {
		Kind::Other("add")
	} else {
		Kind::Other("over")
	}
}

fn classify((line, additive, _, first, count): Run, all: &[Vertex], m: &Matrix) -> (Kind, f32) {
	if line { return (Kind::Other("line"), 0.); }
	let from = first as usize / 6 * 4;
	let to = from + count as usize / 6 * 4;
	let Some(vs) = all.get(from..to).filter(|s| !s.is_empty() && first % 6 == 0 && count % 6 == 0) else {
		return (Kind::Other("unknown"), 0.);
	};
	let mut group = kind(&vs[0], additive);
	if !vs.iter().all(|v| kind(v, additive) == group) { group = Kind::Other("mixed"); }
	(group, vs.chunks_exact(4).map(|quad| area(quad, m)).sum())
}

// One small scratch vector for the diagnostic frame, compacted in place.
// Preserve the first run, largest estimated overdraw and longest sprite
// run as singletons. A coincident peak is counted exactly once.
fn partition(runs: &[Run], all: &[Vertex], m: &Matrix, limit: usize) -> Vec<Group> {
	let mut list = Vec::with_capacity(runs.len());
	let (mut peak, mut most) = (0, 0);
	let (mut max_area, mut max_count) = (0., 0);
	for (i, &run) in runs.iter().enumerate() {
		let (kind, area) = classify(run, all, m);
		if area > max_area { max_area = area; peak = i; }
		if !run.0 && run.4 > max_count { max_count = run.4; most = i; }
		list.push(Group { start: i, end: i + 1, kind, area, focus: "" });
	}
	let mut n = 0;
	for i in 0..list.len() {
		let mut g = list[i];
		g.focus = if i == peak && max_area > 0. { " max" }
			else if i == most && max_count > 0 { " most" }
			else if i == 0 { " first" } else { "" };
		if n > 0 && g.focus.is_empty() && list[n-1].focus.is_empty() && g.kind == list[n-1].kind {
			list[n-1].end = g.end;
			list[n-1].area += g.area;
		} else {
			list[n] = g;
			n += 1;
		}
	}
	list.truncate(n);
	if n > limit {
		// At most K named groups and K+1 spill intervals. Sort only
		// metadata, then put the chosen groups back in drawing order.
		let keep = limit.saturating_sub(1) / 2;
		list.select_nth_unstable_by(keep, |a, b| a.focus.is_empty().cmp(&b.focus.is_empty())
			.then_with(|| b.area.total_cmp(&a.area)).then(a.start.cmp(&b.start)));
		list.truncate(keep);
		list.sort_unstable_by_key(|g| g.start);
	}
	list
}

pub(super) fn record<'a>(pass: &mut RenderPass<'a>, runs: &[Run], all: &[Vertex], m: &Matrix,
	mut draw: impl FnMut(&mut RenderPass<'a>, &[Run])) {
	let limit = LIMIT.min(passtime::room_for_fx());
	if limit <= 1 {
		draw(pass, runs);
		if limit != 0 { lap(pass, "fx spill"); }
		return;
	}
	let mut cursor = 0;
	for group in partition(runs, all, m, limit) {
		if cursor < group.start {
			draw(pass, &runs[cursor..group.start]);
			lap(pass, "fx spill");
		}
		draw(pass, &runs[group.start..group.end]);
		group.stamp(pass);
		cursor = group.end;
	}
	if cursor < runs.len() {
		draw(pass, &runs[cursor..]);
		lap(pass, "fx spill");
	}
}
