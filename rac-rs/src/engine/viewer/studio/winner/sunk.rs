//! Far scenery of our own (`cliff.flag`) runs on under and through the level: a cliff behind a hill comes out of the ceiling of the cave in that
//! hill. Outside nobody sees such faces, inside they hang in the room, and the original has nothing there. Every face of it that the level's own
//! pieces shut in on all sides is taken out when a map is read. RAC_TUNE cliff_sunk=0: they stay.
use super::backend::Data;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
type V = [f32; 3];

/// Metres a ray looks for a wall.
const FAR: f32 = 60.;
/// Metres of a cell of the grid.
const CELL: f32 = 6.;
/// Of the 14 ways (6 along the axes, 8 across) so many must end at a wall.
const SHUT: usize = 11;

fn sub(a: V, b: V) -> V { std::array::from_fn(|i| a[i] - b[i]) }
fn dot(a: V, b: V) -> f32 { a[0] * b[0] + a[1] * b[1] + a[2] * b[2] }
fn cross(a: V, b: V) -> V { [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]] }

/// The level's own triangles by cells.
struct Walls { tris: Vec<[V; 3]>, cells: HashMap<[i32; 3], Vec<u32>> }
impl Walls {
	fn new(tris: Vec<[V; 3]>) -> Self {
		let mut cells: HashMap<[i32; 3], Vec<u32>> = HashMap::new();
		for (n, t) in tris.iter().enumerate() {
			let lo: [i32; 3] = std::array::from_fn(|i| (t.iter().map(|p| p[i]).fold(f32::MAX, f32::min) / CELL).floor() as i32);
			let hi: [i32; 3] = std::array::from_fn(|i| (t.iter().map(|p| p[i]).fold(f32::MIN, f32::max) / CELL).floor() as i32);
			// A sky or a sea sheet is no wall of a room, and would fill a million cells.
			if (0..3).any(|i| hi[i] - lo[i] > 40) { continue; }
			for x in lo[0]..=hi[0] { for y in lo[1]..=hi[1] { for z in lo[2]..=hi[2] { cells.entry([x, y, z]).or_default().push(n as u32); } } }
		}
		Self { tris, cells }
	}
	/// Something of the level within `FAR` metres of `o` along the unit vector `d`.
	fn ends(&self, o: V, d: V) -> bool {
		let mut c: [i32; 3] = std::array::from_fn(|i| (o[i] / CELL).floor() as i32);
		let step = d.map(|x| if x >= 0. { 1 } else { -1 });
		let gap: V = std::array::from_fn(|i| if d[i].abs() < 1e-6 { f32::INFINITY } else { CELL / d[i].abs() });
		let mut next: V = std::array::from_fn(|i| if gap[i].is_infinite() { f32::INFINITY } else {
			((c[i] + i32::from(step[i] > 0)) as f32 * CELL - o[i]) / d[i] });
		loop {
			if let Some(l) = self.cells.get(&c) && l.iter().any(|&n| self.hit(n, o, d)) { return true; }
			let i = (0..3).min_by(|&a, &b| next[a].total_cmp(&next[b])).unwrap_or(0);
			if next[i] > FAR { return false; }
			next[i] += gap[i];
			c[i] += step[i];
		}
	}
	fn hit(&self, n: u32, o: V, d: V) -> bool {
		let [a, b, c] = self.tris[n as usize];
		let (e, f) = (sub(b, a), sub(c, a));
		let p = cross(d, f);
		let det = dot(e, p);
		if det.abs() < 1e-9 { return false; }
		let t = sub(o, a);
		let u = dot(t, p) / det;
		let q = cross(t, e);
		let v = dot(d, q) / det;
		let s = dot(f, q) / det;
		u >= 0. && v >= 0. && u + v <= 1. && s > 0.02 && s < FAR
	}
	fn shuts(&self, o: V) -> bool {
		// Nearly every face of a far cliff has the open sky above it and is done here. A little off the axis: no ray runs along an edge.
		let up = [0.013, 0.017, 0.99977];
		if !self.ends(o, up) { return false; }
		let k = 1. / 3f32.sqrt();
		let ways = [[0.017, 0.013, -0.99977], [0.99977, 0.017, 0.013], [-0.99977, 0.013, 0.017], [0.013, 0.99977, 0.017], [0.017, -0.99977, 0.013]]
			.into_iter().chain((0..8).map(|n| std::array::from_fn(|i| if n >> i & 1 == 0 { k } else { -k })));
		1 + ways.filter(|&d| self.ends(o, d)).count() >= SHUT
	}
}

struct Row([f32; 24]);
impl Row {
	fn at(&self, p: V) -> V { std::array::from_fn(|r| (0..3).map(|c| self.0[4 * r + c] * p[c]).sum::<f32>() + self.0[4 * r + 3]) }
}

/// `pages`: those of the far scenery.
pub(super) fn cut(g: &mut Data, pages: &[Range<usize>]) -> Option<()> {
	if pages.is_empty() || crate::devtune::f32("cliff_sunk", 1.) < 0.5 { return Some(()); }
	let began = std::time::Instant::now();
	let rows: Vec<Row> = g.get("instances")?.chunks_exact(96).map(|r| Row(bytemuck::pod_read_unaligned(r))).collect();
	let batches: Vec<[u32; 4]> = g.get("batches")?.chunks_exact(16).map(bytemuck::pod_read_unaligned).collect();
	let ix: Vec<u32> = g.get("indices")?.chunks_exact(4).map(bytemuck::pod_read_unaligned).collect();
	let v = g.get("vertices")?;
	// Place and page of a vertex.
	let point = |i: u32| -> Option<[f32; 4]> { Some(bytemuck::pod_read_unaligned(v.get(i as usize * 32..i as usize * 32 + 16)?)) };
	let faces = |k: usize| -> Option<Range<usize>> { let b = batches.get(k)?; Some(b[0] as usize..(b[0] + b[1] + b[2]) as usize) };
	let own: HashSet<usize> = std::str::from_utf8(g.get("instances.tsv")?).ok()?.lines().skip(1).filter_map(|l| {
		let mut w = l.split_whitespace();
		let id = w.next()?.parse().ok()?;
		(w.next()? == "PAL").then_some(id)
	}).collect();
	let mut tris = Vec::new();
	for r in own.iter().filter_map(|&id| rows.get(id)).filter(|r| r.0[23] >= 0.) {
		for t in ix.get(faces(r.0[15] as usize)?)?.chunks_exact(3) {
			let [a, b, c] = [point(t[0])?, point(t[1])?, point(t[2])?].map(|p| r.at([p[0], p[1], p[2]]));
			tris.push([a, b, c]);
		}
	}
	if tris.is_empty() { return Some(()); }
	let walls = Walls::new(tris);
	// Every batch of the far scenery with the places it stands at: a face goes only if it is shut in at all of them.
	let mut uses: HashMap<usize, Vec<usize>> = HashMap::new();
	for (id, r) in rows.iter().enumerate() {
		for k in r.0[15] as usize..r.0[15] as usize + (r.0[22] as usize).max(1) {
			let first = faces(k).and_then(|f| ix.get(f)?.first().copied()).and_then(point);
			if first.is_some_and(|p| pages.iter().any(|s| s.contains(&(p[3] as usize)))) { uses.entry(k).or_default().push(id); }
		}
	}
	let list: Vec<(usize, Vec<usize>)> = uses.into_iter().collect();
	let next = std::sync::atomic::AtomicUsize::new(0);
	let threads = std::thread::available_parallelism().map_or(4, |n| n.get() / 2).clamp(1, 12);
	let (rows, ix_all, walls) = (&rows, &ix, &walls);
	let gone: Vec<usize> = std::thread::scope(|s| {
		let jobs: Vec<_> = (0..threads).map(|_| s.spawn(|| {
			let mut mine = Vec::new();
			while let Some((k, ids)) = list.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
				let Some(range) = faces(*k) else { continue };
				let Some(all) = ix_all.get(range.clone()) else { continue };
				for (n, t) in all.chunks_exact(3).enumerate() {
					let (Some(a), Some(b), Some(c)) = (point(t[0]), point(t[1]), point(t[2])) else { continue };
					let mid: V = std::array::from_fn(|i| (a[i] + b[i] + c[i]) / 3.);
					// The middle, and halfway from there to each corner: a face half in the rock goes with its larger part.
					let probes = [mid, mid, mid, mid].into_iter().zip([None, Some(a), Some(b), Some(c)])
						.map(|(m, p)| p.map_or(m, |p| std::array::from_fn(|i| 0.5 * (m[i] + p[i]))));
					let probes: Vec<V> = probes.collect();
					if ids.iter().all(|&id| probes.iter().filter(|&&p| walls.shuts(rows[id].at(p))).count() >= 2) { mine.push(range.start + 3 * n); }
				}
			}
			mine
		})).collect();
		jobs.into_iter().flat_map(|j| j.join().unwrap_or_default()).collect()
	});
	let faces_all: usize = list.iter().filter_map(|(k, _)| Some(faces(*k)?.len() / 3)).sum();
	let out = g.get_mut("indices")?;
	for &at in &gone {
		// A face without area: the counts of the batch stay as they are.
		let first: [u8; 4] = out[4 * at..4 * at + 4].try_into().ok()?;
		for k in 1..3 { out[4 * (at + k)..4 * (at + k) + 4].copy_from_slice(&first); }
	}
	eprintln!("winner: far scenery inside the level: {} of {faces_all} faces taken out, {} walls, {} ms", gone.len(), walls.tris.len(), began.elapsed().as_millis());
	Some(())
}

#[cfg(test)]
mod tests {
	use super::*;
	/// A box of 12 triangles.
	fn room(lo: V, hi: V) -> Vec<[V; 3]> {
		let p = |n: usize| -> V { std::array::from_fn(|i| if n >> i & 1 == 0 { lo[i] } else { hi[i] }) };
		[[0, 1, 3, 2], [4, 5, 7, 6], [0, 1, 5, 4], [2, 3, 7, 6], [0, 2, 6, 4], [1, 3, 7, 5]].iter()
			.flat_map(|q| [[p(q[0]), p(q[1]), p(q[2])], [p(q[0]), p(q[2]), p(q[3])]]).collect()
	}
	#[test]
	fn inside_a_cave_and_beside_it() {
		let w = Walls::new(room([0., 0., 0.], [30., 40., 20.]));
		assert!(w.shuts([10., 11., 12.]));
		assert!(!w.shuts([10., 11., 22.]), "on the roof");
		assert!(!w.shuts([-5., 11., 12.]), "in front of it");
		// Only a roof over it: a cliff under a bridge stays.
		let bridge = Walls::new(room([0., 0., 20.], [30., 40., 21.]));
		assert!(!bridge.shuts([10., 11., 12.]));
	}
}
