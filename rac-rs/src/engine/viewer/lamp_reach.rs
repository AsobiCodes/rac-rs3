//! How far the new scenery stands in front of the game's lit faces. lamp_shine.rs gives such a face (a lamp, an engine) its light back where
//! nothing of the scene hides it; our own body of the same lamp may be some centimetres thicker, and then its own surface hid the light: on,
//! off or half with every movement of the camera, as the two depths lie close together. Measured once a level, when its packet is read: for
//! every patch of joined lit faces the distance to the nearest surface of ours that looks the same way (`measure`). The light then shows as
//! far behind the scene as that and fades out over the same distance again. Written into the patch's vertices (`GlowVert::col[3]`).
//! A surface of ours that turns its front to the face has the lamp before it (the wall it hangs on): it hides it from nobody who may see it, and
//! does not count (lamp_side=0: it does), so no lamp shines through its wall seen from behind.
//! Holds for every lit face of every level. `RAC_TUNE` lamp_reach (default 1; 0 = the older hard limit alone); lamp_reach_log=1: a line for every patch.
use super::retail_glow::GlowVert;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

type V3 = [f32; 3];
/// How far a surface of ours is looked for (metres), before and behind the face.
const FAR: f32 = 0.35;
/// Metres one step of the vertex byte stands for.
pub(super) const STEP: f32 = 0.003;
const CELL: f32 = 0.5;

/// Lit triangles of a level by their middle (centimetres): the reach in metres.
struct Level { level: usize, stamp: u32, of: HashMap<[i32; 3], f32> }
/// The levels read last (two, as lamp_truth.rs). Loader writes, the frame reads.
static READ: Mutex<Vec<Arc<Level>>> = Mutex::new(Vec::new());
static STAMP: AtomicU32 = AtomicU32::new(0);

pub(super) fn on() -> bool { crate::devtune::f32("lamp_reach", 1.) > 0.5 }

fn sub(a: V3, b: V3) -> V3 { std::array::from_fn(|i| a[i] - b[i]) }
fn dot(a: V3, b: V3) -> f32 { a[0] * b[0] + a[1] * b[1] + a[2] * b[2] }
fn cross(a: V3, b: V3) -> V3 { [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]] }
fn unit(t: &[V3; 3]) -> Option<V3> {
	let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
	let l = dot(n, n).sqrt();
	(l > 1e-9 && l.is_finite()).then(|| n.map(|v| v / l))
}
fn key(p: V3, size: f32) -> [i32; 3] { p.map(|v| (v / size).round() as i32) }
fn middle(t: &[V3; 3]) -> V3 { std::array::from_fn(|i| (t[0][i] + t[1][i] + t[2][i]) / 3.) }

/// A place on a lit face, the face's direction, and the nearest surface of ours found so far.
struct Spot { at: V3, n: V3, tri: usize }

/// The patch each triangle belongs to: triangles that share a corner.
fn patches(t: &[[V3; 3]]) -> Vec<usize> {
	fn top(of: &mut [usize], mut i: usize) -> usize {
		while of[i] != i { of[i] = of[of[i]]; i = of[i]; }
		i
	}
	let (mut of, mut seen): (Vec<usize>, HashMap<[i32; 3], usize>) = ((0..t.len()).collect(), HashMap::new());
	for (i, c) in t.iter().enumerate() {
		for p in c {
			let j = *seen.entry(key(*p, 0.005)).or_insert(i);
			let (a, b) = (top(&mut of, i), top(&mut of, j));
			of[a] = b;
		}
	}
	(0..t.len()).map(|i| top(&mut of, i)).collect()
}

/// Distance along the spot's direction to the triangle, if it covers the spot and looks the same way (either side).
fn gap(s: &Spot, t: &[V3; 3], n: V3) -> Option<f32> {
	let c = dot(n, s.n);
	if c.abs() < 0.75 { return None; }
	let d = dot(sub(t[0], s.at), n) / c;
	if d.abs() > FAR { return None; }
	let p: V3 = std::array::from_fn(|i| s.at[i] + s.n[i] * d);
	let side: V3 = std::array::from_fn(|k| dot(cross(sub(t[(k + 1) % 3], t[k]), sub(p, t[k])), n));
	(side.iter().all(|&v| v >= 0.) || side.iter().all(|&v| v <= 0.)).then_some(d.abs())
}

/// The front of a triangle of ours by its corners' own directions; None = they say nothing.
fn front(c: &[&[f32; 8]], m: &[f32; 24]) -> Option<V3> {
	let sum = c.iter().fold([0.; 3], |s: V3, v| { let b = v[7].to_bits().to_le_bytes(); std::array::from_fn(|k| s[k] + f32::from(b[k] as i8)) });
	let n: V3 = std::array::from_fn(|r| m[4 * r] * sum[0] + m[4 * r + 1] * sum[1] + m[4 * r + 2] * sum[2]);
	(dot(sum, sum) > 3600. && dot(n, n) > 0.).then_some(n)
}
/// The spot stands clearly before the triangle's front.
fn before(at: V3, t: &[V3; 3], front: V3) -> bool { dot(sub(at, t[0]), front) > 0.01 * dot(front, front).sqrt() }

/// The near forms of all placements near a lit face against its spots. Nearest distance by spot, `FAR` = nothing found.
fn nearest(data: &scene_winner::Data, spots: &[Spot]) -> Option<Vec<f32>> {
	let get = |k: &str| data.get(k).map(|b| &b[..]);
	let v: &[[f32; 8]] = bytemuck::try_cast_slice(get("vertices")?).ok()?;
	let ix: &[u32] = bytemuck::try_cast_slice(get("indices")?).ok()?;
	let batches: &[[u32; 4]] = bytemuck::try_cast_slice(get("batches")?).ok()?;
	let rows: Vec<[f32; 24]> = get("instances")?.chunks_exact(96).map(bytemuck::pod_read_unaligned).collect();
	let mut grid: HashMap<[i32; 3], Vec<u32>> = HashMap::new();
	for (i, s) in spots.iter().enumerate() { grid.entry(key(s.at, CELL)).or_default().push(i as u32); }
	let out: Vec<AtomicU32> = spots.iter().map(|_| AtomicU32::new(FAR.to_bits())).collect();
	// The cells a box reaches; a large one is answered from the list of cells instead of being walked through.
	let cells = |lo: V3, hi: V3, found: &mut Vec<[i32; 3]>| {
		found.clear();
		let (a, b) = (key(lo.map(|v| v - FAR), CELL), key(hi.map(|v| v + FAR), CELL));
		let many = (0..3).map(|i| (b[i] - a[i] + 1).max(0) as u64).product::<u64>();
		if many > grid.len() as u64 {
			found.extend(grid.keys().filter(|k| (0..3).all(|i| k[i] >= a[i] && k[i] <= b[i])));
		} else {
			for x in a[0]..=b[0] { for y in a[1]..=b[1] { for z in a[2]..=b[2] {
				if grid.contains_key(&[x, y, z]) { found.push([x, y, z]); }
			} } }
		}
	};
	let next = AtomicUsize::new(0);
	let side = crate::devtune::f32("lamp_side", 1.) > 0.5;
	let threads = std::thread::available_parallelism().map_or(4, |n| n.get() / 2).clamp(1, 12);
	let work = || {
		let mut found = Vec::new();
		while let Some(m) = rows.get(next.fetch_add(1, Relaxed)) {
			if !(m[23] >= 0.) || !m[12..19].iter().all(|v| v.is_finite()) { continue; }
			cells([0, 1, 2].map(|i| m[12 + i] - m[16 + i]), [0, 1, 2].map(|i| m[12 + i] + m[16 + i]), &mut found);
			if found.is_empty() { continue; }
			let Some([start, solid, cut, _]) = batches.get(m[15] as usize).map(|b| b.map(|x| x as usize)) else { continue };
			for t in ix.get(start..(start + solid + cut).min(ix.len())).unwrap_or(&[]).chunks_exact(3) {
				let Some(c) = t.iter().map(|&i| v.get(i as usize)).collect::<Option<Vec<_>>>() else { continue };
				let p: [V3; 3] = std::array::from_fn(|k| std::array::from_fn(|r| m[4 * r] * c[k][0] + m[4 * r + 1] * c[k][1] + m[4 * r + 2] * c[k][2] + m[4 * r + 3]));
				let ends = |f: fn(f32, f32) -> f32| -> V3 { std::array::from_fn(|i| f(f(p[0][i], p[1][i]), p[2][i])) };
				let (lo, hi) = (ends(f32::min), ends(f32::max));
				if !lo.iter().chain(&hi).all(|v| v.is_finite()) { continue; }
				cells(lo, hi, &mut found);
				if found.is_empty() { continue; }
				let Some(n) = unit(&p) else { continue };
				let front = if side { front(&c, m) } else { None };
				for &i in found.iter().filter_map(|k| grid.get(k)).flatten() {
					if front.is_some_and(|f| before(spots[i as usize].at, &p, f)) { continue; }
					if let Some(d) = gap(&spots[i as usize], &p, n) {
						// Bits of positive floats keep their order.
						out[i as usize].fetch_min(d.to_bits(), Relaxed);
					}
				}
			}
		}
	};
	std::thread::scope(|s| for _ in 0..threads { s.spawn(work); });
	Some(out.into_iter().map(|d| f32::from_bits(d.into_inner())).collect())
}

/// On the loader, when the level's packet lies in memory. `lit` = the triangles of the level file that glow.
pub(super) fn measure(level: usize, data: &scene_winner::Data) {
	let Some(lit) = super::lamp_truth::lit(level) else { return };
	if !on() || lit.is_empty() { return; }
	let began = std::time::Instant::now();
	let of = patches(&lit);
	let mut spots = Vec::new();
	for (i, t) in lit.iter().enumerate() {
		let Some(n) = unit(t) else { continue };
		for w in [[1. / 3.; 3], [0.6, 0.2, 0.2], [0.2, 0.6, 0.2], [0.2, 0.2, 0.6]] {
			spots.push(Spot { at: std::array::from_fn(|k| (0..3).map(|c| w[c] * t[c][k]).sum()), n, tri: i });
		}
	}
	let Some(near) = nearest(data, &spots) else { return };
	let mut by: HashMap<usize, (Vec<f32>, usize, V3)> = HashMap::new();
	for (s, &d) in spots.iter().zip(&near) {
		let e = by.entry(of[s.tri]).or_insert((Vec::new(), 0, s.at));
		e.1 += 1;
		if d < FAR { e.0.push(d); }
	}
	let log = crate::devtune::f32("lamp_reach_log", 0.) > 0.5;
	// Nine of ten places of the patch: one stray surface beside it does not count for all.
	let reach: HashMap<usize, f32> = by.into_iter().map(|(k, (mut d, all, at))| {
		d.sort_unstable_by(f32::total_cmp);
		let r = if d.len() * 10 < all * 3 { 0. } else { d[(d.len() - 1) * 9 / 10] };
		if log { eprintln!("lamp reach: level {level} patch at {:.1},{:.1},{:.1}: {} of {all} places, {:.1} cm", at[0], at[1], at[2], d.len(), r * 100.); }
		(k, r)
	}).collect();
	let map: HashMap<[i32; 3], f32> = lit.iter().enumerate().filter_map(|(i, t)| Some((key(middle(t), 0.01), *reach.get(&of[i])?))).collect();
	let far = reach.values().filter(|&&r| r > 0.03).count();
	eprintln!("lamp reach: level {level}: {} lit faces in {} patches, {far} more than 3 cm inside the new scenery, {:.0} ms", lit.len(), reach.len(), began.elapsed().as_secs_f64() * 1000.);
	let Ok(mut r) = READ.lock() else { return };
	r.retain(|x| x.level != level);
	if r.len() > 1 { r.remove(0); }
	r.push(Arc::new(Level { level, stamp: STAMP.fetch_add(1, Relaxed) + 1, of: map }));
}

/// The number of the level's measurement; 0 = none.
pub(super) fn stamp(level: usize) -> u32 { READ.lock().ok().and_then(|r| r.iter().find(|x| x.level == level).map(|x| x.stamp)).unwrap_or(0) }

/// Writes the reach into the faces, which stand at their place in the level file.
pub(super) fn write(level: usize, faces: &mut [GlowVert]) {
	let Some(l) = READ.lock().ok().and_then(|r| r.iter().find(|x| x.level == level).cloned()) else { return };
	for t in faces.chunks_exact_mut(3) {
		let k = key(middle(&[t[0].pos, t[1].pos, t[2].pos]), 0.01);
		// The same face read twice may fall on both sides of a cell's edge.
		let r = l.of.get(&k).copied().or_else(|| (0..27).find_map(|c| l.of.get(&[k[0] + c % 3 - 1, k[1] + c / 3 % 3 - 1, k[2] + c / 9 - 1]).copied())).unwrap_or(0.);
		for v in t { v.col[3] = v.col[3] & 0x80 | (r / STEP).ceil().clamp(0., 126.) as u8; }
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	#[test]
	fn a_disc_behind_a_thicker_body_reaches_through_it_only() {
		let s = Spot { at: [0.; 3], n: [0., 1., 0.], tri: 0 };
		let wall = |y: f32| [[-1., y, -1.], [1., y, -1.], [0., y, 1.]];
		for (y, want) in [(0.1, Some(0.1)), (-0.2, Some(0.2)), (0.5, None)] {
			let t = wall(y);
			let d = gap(&s, &t, unit(&t).unwrap());
			assert!(match (d, want) { (Some(a), Some(b)) => (a - b as f32).abs() < 1e-5, (None, None) => true, _ => false }, "{y}: {d:?}");
		}
		assert_eq!(patches(&[wall(0.), wall(0.), wall(3.)]), vec![0, 0, 2]);
		// A wall behind the lamp looks at it; the lamp's own body around it looks away.
		assert!(before(s.at, &wall(-0.2), [0., 1., 0.]) && !before(s.at, &wall(0.1), [0., 1., 0.]));
	}
}
