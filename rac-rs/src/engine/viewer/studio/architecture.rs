//! Round continuous sweeps in the near scenery. Every UV copy of a geometric
//! edge follows one chord, even where a flat cap meets the curved wall.
//! Preserve the original hierarchy, material boundaries and live colour slots.
use rac_formats::{
	mesh::Mesh,
	ties::{LitTie, TieSlot},
};
use std::array::from_fn;
use std::collections::HashMap;
type V = [f32; 3];
type Edge = (usize, usize);
fn pair(a: usize, b: usize) -> Edge {
	(a.min(b), a.max(b))
}
fn add(a: V, b: V) -> V {
	from_fn(|i| a[i] + b[i])
}
fn sub(a: V, b: V) -> V {
	from_fn(|i| a[i] - b[i])
}
fn mul(a: V, w: f32) -> V {
	a.map(|x| x * w)
}
fn dot(a: V, b: V) -> f32 {
	a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn unit(v: V) -> V {
	mul(v, dot(v, v).max(1.0e-20).sqrt().recip())
}
fn flat(p: V, q: V, r: V) -> V {
	let (a, b) = (sub(q, p), sub(r, p));
	unit(from_fn(|i| a[(i + 1) % 3] * b[(i + 2) % 3] - a[(i + 2) % 3] * b[(i + 1) % 3]))
}
/// Support planes at one physical location. Count each direction once
/// regardless of split diagonals, strip winding and duplicated UVs.
#[derive(Default)]
struct Planes(Vec<V>);
impl Planes {
	fn push(&mut self, n: V) {
		if self.0.len() < 18 && !self.0.iter().any(|&v| dot(v, n).abs() > 0.9993) {
			self.0.push(n);
		}
	}
	fn at(&self, n: V) -> Option<V> {
		let mut v = n;
		let mut s = 0;
		for &plane in &self.0 {
			let k = dot(n, plane);
			if k.abs() > 0.456 && k.abs() < 0.9985 {
				v = add(v, mul(plane, k.signum()));
				s += 1;
			}
		}
		(s > 0 && s <= 5).then(|| unit(v))
	}
}
/// Use the circular sagitta along the curved component of a chord.
/// Long, shallow diagonals on cylindrical walls need the same offset as
/// the end rings. Only accept neighbors straddling this face, excluding
/// bevels and one-sided changes at a panel perimeter.
fn arc(n: V, d: V, na: V, nb: V, scale: f32) -> Option<V> {
	let axis = unit(add(na, nb));
	if dot(axis, n) < 0.975 || dot(na, nb) < 0.421 {
		return None;
	}
	let (u, v) = (-dot(d, na), dot(d, nb));
	if u * v <= 0. || (u - v).abs() > 0.49 * (u + v).abs() {
		return None;
	}
	let len2 = dot(d, d);
	if !(0.00055..950.).contains(&len2) {
		return None;
	}
	let bend = dot(nb, axis);
	let offset = (u + v) / (4. * (1. + bend));
	if offset.abs() < 0.00048 || offset * offset > 0.027 * len2 {
		return None;
	}
	Some(mul(axis, offset.clamp(-0.089, 0.089) * scale))
}
pub(in crate::viewer) struct Detail {
	pub mesh: Mesh,
	pub morph: Vec<V>,
	pub slots: Vec<TieSlot>,
}
fn locate(m: &Mesh) -> (Vec<usize>, Vec<Planes>) {
	let mut keys = HashMap::<[i32; 3], usize>::with_capacity(m.positions.len());
	let by_id: Vec<_> = m
		.positions
		.iter()
		.map(|p| {
			let k = p.map(|x| (x * 4096.).round() as i32);
			let len = keys.len();
			*keys.entry(k).or_insert(len)
		})
		.collect();
	let mut planes: Vec<Planes> = (0..keys.len()).map(|_| Planes::default()).collect();
	for &(_, ids) in &m.faces {
		let [a, b, c] = ids.map(|i| m.positions[i as usize]);
		let n = flat(a, b, c);
		if dot(n, n) < 0.99 {
			continue;
		}
		for i in ids {
			planes[by_id[i as usize]].push(n)
		}
	}
	(by_id, planes)
}
fn curves(m: &Mesh, ids: &[usize], planes: &[Planes], scale: f32) -> HashMap<Edge, V> {
	let mut adjust = HashMap::<Edge, V>::new();
	for &(_, face) in &m.faces {
		let p = face.map(|k| m.positions[k as usize]);
		let n = flat(p[0], p[1], p[2]);
		let keys = face.map(|k| ids[k as usize]);
		let gradients = keys.map(|i| planes[i].at(n));
		for (i, j) in [(0, 1), (1, 2), (2, 0)] {
			let (Some(a), Some(b)) = (gradients[i], gradients[j]) else {
				continue;
			};
			let Some(v) = arc(n, sub(p[j], p[i]), a, b, scale) else { continue };
			adjust
				.entry(pair(keys[i], keys[j]))
				.and_modify(|e| {
					// Incompatible arcs between two distinct walls mustn't be
					// given a random preference dictated by material order.
					if dot(*e, v) <= 0. {
						*e = [0.; 3];
					} else if dot(*e, *e) < dot(v, v) {
						*e = v;
					}
				})
				.or_insert(v);
		}
	}
	adjust.retain(|_, e| dot(*e, *e) > 0.);
	adjust
}
impl Detail {
	fn insert(&mut self, (a, b): Edge, shift: V, moving: bool) -> u32 {
		let m = &mut self.mesh;
		let k = m.positions.len() as u32;
		m.positions.push(add(mul(add(m.positions[a], m.positions[b]), 0.5), shift));
		m.uvs.push(from_fn(|i| (m.uvs[a][i] + m.uvs[b][i]) * 0.5));
		m.colours.push(from_fn(|i| (m.colours[a][i] + m.colours[b][i]) * 0.5));
		let base = mul(add(self.morph[a], self.morph[b]), 0.5);
		// The extra sagitta fades to zero as this mesh geomorphs away.
		self.morph.push(if moving { sub(base, shift) } else { base });
		let (x, y) = (self.slots[a].0[0], self.slots[b].0[0]);
		// Direct stream pair, not a three-slot morph. Both vertex writers
		// use the same integer blend of the live endpoint colours.
		self.slots.push(([x, y, usize::MAX], false));
		k
	}
}
/// Bisect selected edges only. Cyclic rotations keep the source winding.
/// With two cuts use the shorter diagonal across the remaining quad.
fn split(m: &mut Mesh, key: u32, f: [u32; 3], h: [Option<u32>; 3]) {
	let count = h.iter().flatten().count();
	let i = match count {
		0 => {
			m.faces.push((key, f));
			return;
		}
		1 => h.iter().position(Option::is_some).unwrap(),
		2 => (h.iter().position(Option::is_none).unwrap() + 1) % 3,
		_ => 0,
	};
	let (j, k) = ((i + 1) % 3, (i + 2) % 3);
	let (a, b, c, x) = (f[i], f[j], f[k], h[i].unwrap());
	let Some(y) = h[j] else {
		m.faces.extend([(key, [a, x, c]), (key, [x, b, c])]);
		return;
	};
	m.faces.push((key, [x, b, y]));
	if let Some(z) = h[k] {
		m.faces.extend([(key, [a, x, z]), (key, [z, y, c]), (key, [x, y, z])]);
	} else {
		let d = |i: u32, j: u32| {
			let v = sub(m.positions[i as usize], m.positions[j as usize]);
			dot(v, v)
		};
		if d(x, c) < d(a, y) {
			m.faces.extend([(key, [x, y, c]), (key, [c, a, x])]);
		} else {
			m.faces.extend([(key, [a, x, y]), (key, [a, y, c])]);
		}
	}
}
fn refine(t: &LitTie, scale: f32, budget: usize) -> Option<Detail> {
	let m = &t.lods[0];
	let len = m.positions.len();
	if m.faces.len() < 6 || len > 55_000 || len < 6 || m.lit.is_some() || !m.normals.is_empty() || !m.strip_phase.is_empty() {
		return None;
	}
	if [m.uvs.len(), m.colours.len(), t.morph[0].len(), t.slots[0].len()]
		.iter()
		.any(|&v| v != len)
		|| t.slots[0].iter().any(|&(v, f)| f || v[0] >= t.cols.len())
	{
		return None;
	}
	let (ids, planes) = locate(m);
	let shifts = curves(m, &ids, &planes, scale);
	if shifts.is_empty() || shifts.len() > budget {
		return None;
	}
	let mut out = Detail {
		mesh: m.clone(),
		morph: t.morph[0].clone(),
		slots: t.slots[0].clone(),
	};
	let moving = out.morph.iter().any(|&v| v != [0.; 3]);
	let mut generated = HashMap::with_capacity(shifts.len());
	out.mesh.faces.clear();
	for &(key, f) in &m.faces {
		let mids = from_fn(|i| {
			let (a, b) = pair(f[i] as usize, f[(i + 1) % 3] as usize);
			let shift = shifts.get(&pair(ids[a], ids[b]))?;
			Some(*generated.entry((a, b)).or_insert_with(|| out.insert((a, b), *shift, moving)))
		});
		split(&mut out.mesh, key, f, mids);
		if generated.len() > budget {
			return None;
		}
	}
	Some(out)
}
pub(in crate::viewer) struct Curves(Vec<Option<Detail>>);
impl Curves {
	pub fn new(data: &[LitTie], scale: f32, mut budget: usize) -> Self {
		if scale <= 0. {
			return Self(Vec::new());
		}
		let mut steps = 0;
		let mut tris = 0;
		let mut count = 0;
		let mut out = Vec::with_capacity(data.len());
		for t in data {
			if budget == 0 {
				break;
			}
			let extra = refine(t, scale, budget);
			if let Some(x) = &extra {
				let added = x.mesh.positions.len() - t.lods[0].positions.len();
				steps += added;
				budget -= added;
				tris += x.mesh.faces.len() - t.lods[0].faces.len();
				count += 1;
			}
			out.push(extra);
		}
		eprintln!(
			"studio: sweeps {count}/{} placements, {steps} new edge samples and {tris} extra faces",
			data.len()
		);
		Self(out)
	}
	pub fn near(&self, id: usize) -> Option<&Detail> {
		self.0.get(id)?.as_ref()
	}
}
