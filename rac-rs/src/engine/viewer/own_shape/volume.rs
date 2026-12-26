//! The baked room light was made with our bodies: behind their walls, where the disc's own wall stands now, it is dark. The points there take
//! the light of the brighter points next to them, step by step, as deep as our bodies stood off the disc's walls.
//! RAC_TUNE original_light = 0 leaves the bake as it is.
use super::{V3, area, state};
use std::collections::HashSet;
/// Cells that say where a wall is (metres), and how deep the light may go behind ours.
const WALL: f32 = 0.5;
const DEEP: f32 = 1.5;
type Cell = [i32; 3];

fn mark(t: &[V3; 3], into: &mut HashSet<Cell>) {
	let long = (0..3).map(|i| { let e = super::sub(t[(i + 1) % 3], t[i]); super::dot(e, e) }).fold(0f32, f32::max).sqrt();
	let n = ((long / 0.4).ceil() as usize).clamp(1, 60);
	for i in 0..=n { for j in 0..=n - i {
		let (u, v) = (i as f32 / n as f32, j as f32 / n as f32);
		into.insert(std::array::from_fn(|k| ((t[0][k] + (t[1][k] - t[0][k]) * u + (t[2][k] - t[0][k]) * v) / WALL).floor() as i32));
	} }
}
fn round(c: &Cell, r: i32) -> impl Iterator<Item = Cell> + '_ {
	(-r..=r).flat_map(move |x| (-r..=r).flat_map(move |y| (-r..=r).map(move |z| [c[0] + x, c[1] + y, c[2] + z])))
}

/// `lights` = the map's light table, `room` = its ray tracing file, `bytes` = the light volume with its header.
pub fn fill(level: usize, lights: &[u8], room: &[u8], bytes: &mut [u8]) {
	if area(level).is_none() || crate::devtune::f32("original_light", 1.) < 0.5 { return; }
	let Some(r) = state().room.clone().filter(|r| r.level == level) else { return };
	let t0 = std::time::Instant::now();
	let row = |i: usize| -> [f32; 4] { std::array::from_fn(|k| lights.get(16 * i + 4 * k..16 * i + 4 * k + 4).map_or(0., |b| f32::from_le_bytes(b.try_into().unwrap()))) };
	let (a, b, shape) = (row(1024), row(1025), row(1026));
	let head: [usize; 3] = std::array::from_fn(|k| u32::from_le_bytes(bytes[4 * k..4 * k + 4].try_into().unwrap()) as usize);
	let bricks = [shape[0] as usize, shape[1] as usize, shape[2] as usize];
	if shape[3] < 0. || a[3] <= 0. || bricks.contains(&0) || bricks[0] * 8 != head[0] || bricks[1] * 8 != head[1] || bricks[2] * 40 != head[2] {
		eprintln!("original shape: map {level}: the room light has another form, left as it is");
		return;
	}
	// Our walls that stand off the disc's.
	let (mut ours, mut disc) = (HashSet::new(), HashSet::new());
	for t in &r.soup { mark(t, &mut disc); }
	let n = (room.len().saturating_sub(16)) / 52;
	for tri in room[16..16 + 36 * n].chunks_exact(36) {
		let t: [V3; 3] = std::array::from_fn(|v| std::array::from_fn(|k| f32::from_le_bytes(tri[12 * v + 4 * k..12 * v + 4 * k + 4].try_into().unwrap())));
		if r.gone(&t) { mark(&t, &mut ours); }
	}
	let mut edge: Vec<Cell> = ours.iter().filter(|c| !round(c, 1).any(|q| disc.contains(&q))).copied().collect();
	let mut dark: HashSet<Cell> = edge.iter().copied().collect();
	for _ in 0..(DEEP / WALL) as usize {
		edge = edge.iter().flat_map(|c| round(c, 1)).filter(|q| dark.insert(*q)).collect();
	}
	let size = b.map(|v| v as i64);
	let brick = |c: [i64; 3]| -> Option<usize> {
		if (0..3).any(|k| c[k] < 0 || c[k] >= size[k]) { return None; }
		(row((size[3] + c[0] + size[0] * (c[1] + c[2] * size[1])) as usize)[2] as usize).checked_sub(1).filter(|&i| i < bricks[0] * bricks[1] * bricks[2])
	};
	// Lattice of all points: six to a cell; a brick has one more on each side, a copy of its neighbour's.
	let texel = |id: usize, i: [usize; 3]| {
		let at = [id % bricks[0], id / bricks[0] % bricks[1], id / (bricks[0] * bricks[1])];
		(at[0] * 8 + i[0]) + head[0] * ((at[1] * 8 + i[1]) + head[1] * (at[2] * 8 + i[2]))
	};
	let find = |g: [i64; 3]| -> Option<usize> { Some(texel(brick(g.map(|v| v.div_euclid(6)))?, g.map(|v| v.rem_euclid(6) as usize + 1))) };
	let slab = head[0] * head[1] * bricks[2] * 8;
	let step = a[3] / 6.;
	let mut points: Vec<(usize, [i64; 3])> = Vec::new();
	let mut cells = Vec::new();
	for z in 0..size[2] { for y in 0..size[1] { for x in 0..size[0] {
		let Some(id) = brick([x, y, z]) else { continue };
		cells.push(([x, y, z], id));
		for w in 0..6i64 { for v in 0..6i64 { for u in 0..6i64 {
			let g = [x * 6 + u, y * 6 + v, z * 6 + w];
			let p: V3 = std::array::from_fn(|k| a[k] + (g[k] as f32 + 0.5) * step);
			if dark.contains(&p.map(|v| (v / WALL).floor() as i32)) { points.push((texel(id, [u as usize + 1, v as usize + 1, w as usize + 1]), g)); }
		} } }
	} } }
	let data = &mut bytes[16..];
	let get = |d: &[u8], i: usize| -> [f32; 20] { std::array::from_fn(|k| f32::from(d[4 * (i + k / 4 * slab) + k % 4])) };
	let force = |v: &[f32; 20]| v[0].max(v[1]).max(v[2]) + 0.15 * v[3];
	let links: Vec<Vec<usize>> = points.iter().map(|(_, g)| (0..6).filter_map(|k| { let mut q = *g; q[k / 2] += if k % 2 == 0 { 1 } else { -1 }; find(q) }).collect()).collect();
	let mut raised = 0;
	for turn in 0..((DEEP / step).ceil() as usize).clamp(1, 10) {
		use rayon::prelude::*;
		let now: &[u8] = data;
		let new: Vec<(usize, [f32; 20])> = points.par_iter().zip(&links).filter_map(|((i, _), l)| {
			let mine = get(now, *i);
			let f = force(&mine);
			let (mut sum, mut k) = ([0f32; 20], 0f32);
			for &q in l { let v = get(now, q); if force(&v) > 1.12 * f + 2. { for j in 0..20 { sum[j] += v[j]; } k += 1.; } }
			(k > 0.).then(|| (*i, std::array::from_fn(|j| mine[j] * 0.08 + 0.92 * sum[j] / k)))
		}).collect();
		if turn == 0 { raised = new.len(); }
		if new.is_empty() { break; }
		for (i, v) in new { for k in 0..20 { data[4 * (i + k / 4 * slab) + k % 4] = (v[k] + 0.5) as u8; } }
	}
	// The outer points of each brick are its neighbours' again.
	for &(c, id) in &cells {
		for w in 0..8i64 { for v in 0..8i64 { for u in 0..8i64 {
			if (1..7).contains(&u) && (1..7).contains(&v) && (1..7).contains(&w) { continue; }
			let Some(from) = find([c[0] * 6 + u - 1, c[1] * 6 + v - 1, c[2] * 6 + w - 1]) else { continue };
			let to = texel(id, [u as usize, v as usize, w as usize]);
			if from != to { for s in 0..5 { data.copy_within(4 * (from + s * slab)..4 * (from + s * slab) + 4, 4 * (to + s * slab)); } }
		} } }
	}
	eprintln!("original shape: map {level}: room light: {} of {} points stood behind our walls, {raised} darker than their neighbours, {:.2} m apart, {:.2} s", points.len(), cells.len() * 216, step, t0.elapsed().as_secs_f32());
}
