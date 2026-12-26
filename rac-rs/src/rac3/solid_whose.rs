//! `--solid-scan`, second list (`mN_C.who`): which piece of the disc stands where a body of ours takes walkable floor, so that a place can go
//! into the list of `own_places.rs`. One line a piece: kind, name, middle, size, floor taken, how much of it lies under a roof of the disc's
//! (a tunnel, a door, an arch), how deep, and what else shares the body.
use rac_engine::solid::{grid, plan::Report};
use rac_formats::mesh::Mesh;
use rac_formats::level::Level;
use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;
type V3 = [f32; 3];
/// A roof over the floor lies between these heights.
const ROOF: [f32; 2] = [1.3, 9.];

fn hull(m: &Mesh) -> Option<[V3; 2]> {
	let mut b = [[f32::INFINITY; 3], [f32::NEG_INFINITY; 3]];
	for p in &m.positions { for k in 0..3 { b[0][k] = b[0][k].min(p[k]); b[1][k] = b[1][k].max(p[k]); } }
	(b[0][0] <= b[1][0]).then_some(b)
}
#[derive(Default)]
struct Sum { area: f32, roof: f32, deep: f32, open: Vec<&'static str>, with: Vec<usize>, places: Vec<(V3, f32)> }

pub fn write(l: &Level, raw: &[u8], chunk: usize, bodies: &[rac_engine::solid::Body], r: &Report, out: &str) {
	let whose = rac_engine::viewer::own_shape::whose::take();
	let table = rac_engine::viewer::gpu::p5::own::table(l.id, chunk);
	let blocks = rac_formats::rc2::level::chunk_blocks(raw).unwrap_or_default();
	let terrain = match blocks.get(chunk) { Some(b) if chunk > 0 => rac_formats::rc2::level::terrain_meshes_of(l, b), _ => rac_formats::rc2::level::terrain_meshes(l) }.unwrap_or_default();
	let lights = rac_formats::rc2::gameplay::lights(&l.gameplay).unwrap_or_default();
	let ties = crate::tiecol::placed(l, &lights).map(|t| t.0).unwrap_or_default();
	let mesh = |p: usize| match table.get(p).copied().flatten() { Some((0, i)) => terrain.get(i), Some((1, i)) => ties.get(i).map(|t| &t.lods[0]), _ => None };
	// Roofs of the disc over the taken floors.
	let floor: std::collections::HashSet<[i32; 2]> = r.places.iter().flat_map(|p| p.floor.iter().map(|v| [grid::cell(v[0]), grid::cell(v[1])])).collect();
	let mut high: HashMap<[i32; 2], Vec<f32>> = HashMap::new();
	for m in terrain.iter().chain(ties.iter().map(|t| &t.lods[0])) {
		for f in &m.faces {
			let Some(t) = f.1.iter().map(|&i| m.positions.get(i as usize).copied()).collect::<Option<Vec<V3>>>() else { continue };
			let t = [t[0], t[1], t[2]];
			if (0..2).any(|k| t.iter().any(|p| !p[k].is_finite()) || t.iter().map(|p| p[k]).fold(f32::MIN, f32::max) - t.iter().map(|p| p[k]).fold(f32::MAX, f32::min) > 300.) { continue; }
			grid::columns(&t, |x, y, lo, _| if floor.contains(&[x, y]) { high.entry([x, y]).or_default().push(lo) });
		}
	}
	let covered = |v: &V3| high.get(&[grid::cell(v[0]), grid::cell(v[1])]).is_some_and(|h| h.iter().any(|z| *z > v[2] + ROOF[0] && *z < v[2] + ROOF[1]));
	let mut sums: BTreeMap<usize, Sum> = BTreeMap::new();
	let mut s = String::new();
	for p in &r.places {
		let share = p.floor.iter().filter(|v| covered(v)).count() as f32 / p.floor.len().max(1) as f32;
		let _ = write!(s, "place {:.1?} area {:.2} roof {:.2} deep {:.2}", p.at, p.area, share * p.area, p.depth);
		for (b, n) in &p.bodies {
			let row = bodies[*b as usize].id as usize;
			let pieces = whose.get(&row).cloned().unwrap_or_default();
			let _ = write!(s, " | {row} {n} {pieces:?}");
			for q in &pieces {
				let e = sums.entry(*q).or_default();
				let a = *n as f32 * 0.01;
				e.area += a; e.roof += a * share; e.deep = e.deep.max(p.depth); e.places.push((p.at, a));
				for o in &pieces { if o != q && !e.with.contains(o) { e.with.push(*o); } }
			}
		}
		s.push('\n');
	}
	for (at, why, b) in &r.opened {
		for q in b.iter().filter_map(|b| whose.get(&(bodies[*b as usize].id as usize))).flatten() { sums.entry(*q).or_default().open.push(why); }
		let _ = writeln!(s, "open {at:.1?} {why}");
	}
	for (q, e) in &mut sums {
		let kind = table.get(*q).copied().flatten();
		let m = mesh(*q);
		let h = m.and_then(hull).unwrap_or_default();
		let mid: V3 = std::array::from_fn(|k| 0.5 * (h[0][k] + h[1][k]));
		e.places.sort_by(|a, b| b.1.total_cmp(&a.1));
		let _ = writeln!(s, "piece {q}\t{kind:?}\t{}\tmid {:.3} {:.3} {:.3}\tsize {:.1} {:.1} {:.1}\tarea {:.2}\troof {:.2}\tdeep {:.2}\topen {:?}\twith {:?}\tat {:.1?}", m.map_or("-", |m| &m.name).replace(char::is_whitespace, "_"),
			mid[0], mid[1], mid[2], h[1][0] - h[0][0], h[1][1] - h[0][1], h[1][2] - h[0][2], e.area, e.roof, e.deep, e.open, e.with, e.places.iter().take(3).collect::<Vec<_>>());
	}
	let _ = std::fs::write(format!("{out}/m{}_{chunk}.who", l.id), s);
}
