//! Cuts the weapon's own installed shape into the pieces a clip moves: every triangle against the planes of its piece, the cut closed
//! with a flat face. The same points always give the same cut, so neighbouring pieces meet without a gap.
use super::clip::{Piece, Plane, Table, LOOK_LEFT_OUT};
use super::pose::{cross, dot};
use std::collections::HashMap;

/// A corner as the cut keeps it (weapon frame).
#[derive(Clone, Copy, Debug)]
pub struct Corner {
	pub p: [f32; 3],
	pub n: [f32; 3],
	pub uv: [f32; 2],
	/// Centimetres to the three edges of the weapon's own face where it bends: outward positive, inward negative, no bend = `FLAT`.
	pub bend: [f32; 3],
}

pub const FLAT: f32 = 9.;

#[derive(Clone, Copy, Debug)]
pub struct Tri {
	pub c: [Corner; 3],
	/// The face's texture key; None = the face of a cut.
	pub key: Option<u32>,
	/// Which cut of its piece this face closes, from 1 on; 0 = the weapon's own face.
	pub cut: u8,
}

/// One weapon as the game has it. `points` and `normals` are turned into the weapon frame by `Source::new`.
pub struct Source {
	points: Vec<[f32; 3]>,
	/// Per face and corner.
	normals: Vec<[[f32; 3]; 3]>,
	uvs: Vec<[f32; 2]>,
	faces: Vec<(u32, [u32; 3])>,
	names: Vec<u8>,
	/// Per face and edge (the one across from the corner): 1 bends outward, -1 inward, 0 flat.
	bends: Vec<[i8; 3]>,
}

/// The mesh's own axes to the weapon frame (x to the muzzle, y left, z up).
pub fn frame([x, y, z]: [f32; 3]) -> [f32; 3] {
	[-y, -z, x]
}

impl Source {
	/// `tables`: the clip's known forms of this weapon. None = another form is installed: this clip was not made for it.
	pub fn new(points: &[[f32; 3]], normals: &[[f32; 3]], uvs: &[[f32; 2]], faces: &[(u32, [u32; 3])], tables: &[Table]) -> Option<Self> {
		if points.len() != normals.len() || points.len() != uvs.len() || faces.iter().any(|f| f.1.iter().any(|&i| i as usize >= points.len())) {
			return None;
		}
		let stamp = super::clip::stamp(points, faces.iter().map(|f| f.1));
		let t = tables.iter().find(|t| t.stamp == stamp && t.triangles == faces.len())?;
		let points: Vec<[f32; 3]> = points.iter().map(|&p| frame(p)).collect();
		let bends = bends(&points, faces);
		let own: Vec<[f32; 3]> = normals.iter().map(|&p| frame(p)).collect();
		Some(Self { bends, normals: crisp(&points, &own, faces), points, uvs: uvs.to_vec(), faces: faces.to_vec(), names: t.names() })
	}

	fn tri(&self, i: usize) -> Tri {
		let (key, f) = self.faces[i];
		let p = f.map(|k| self.points[k as usize]);
		let bend = |corner: usize| std::array::from_fn(|e| match self.bends[i][e] {
			0 => FLAT,
			_ if corner != e => 0.,
			s => f32::from(s) * height(p, e) * 100.,
		});
		Tri { c: std::array::from_fn(|n| Corner { p: p[n], n: self.normals[i][n], uv: self.uvs[f[n] as usize], bend: bend(n) }), key: Some(key), cut: 0 }
	}

	pub fn len(&self) -> usize {
		self.faces.len()
	}

	/// Every triangle of the weapon, uncut.
	pub fn all(&self) -> impl Iterator<Item = Tri> + '_ {
		(0..self.faces.len()).map(|i| self.tri(i))
	}

	/// All triangles that some piece can take (the left out ones are never seen from outside).
	pub fn whole(&self) -> impl Iterator<Item = Tri> + '_ {
		(0..self.faces.len()).filter(|&i| self.names[i] != LOOK_LEFT_OUT).map(|i| self.tri(i))
	}
}

fn minus(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
	std::array::from_fn(|k| a[k] - b[k])
}

/// The normals of every face's corners. Where the model rounds a real edge over (its normal leans more than 28 degrees from the face), the
/// face gets the mean of its neighbours within 38 degrees: a flat front ring or rim is then lit as one, with a clean edge.
fn crisp(points: &[[f32; 3]], own: &[[f32; 3]], faces: &[(u32, [u32; 3])]) -> Vec<[[f32; 3]; 3]> {
	let unit = |v: [f32; 3]| v.map(|x| x / dot(v, v).sqrt().max(1e-14));
	let wide: Vec<[f32; 3]> = faces.iter().map(|(_, f)| {
		let p = f.map(|i| points[i as usize]);
		cross(minus(p[1], p[0]), minus(p[2], p[0]))
	}).collect();
	let place = |i: u32| points[i as usize].map(|x| (x * 2e4).round() as i32);
	let mut round: HashMap<[i32; 3], Vec<u32>> = HashMap::with_capacity(points.len());
	for (i, (_, f)) in faces.iter().enumerate() {
		for &c in f {
			round.entry(place(c)).or_default().push(i as u32);
		}
	}
	faces.iter().enumerate().map(|(i, (_, f))| {
		let flat = unit(wide[i]);
		f.map(|c| {
			let n = own[c as usize];
			let lean = dot(unit(n), flat);
			if lean.abs() > 0.883 || dot(wide[i], wide[i]) < 1e-20 {
				return n;
			}
			let mut sum = [0f32; 3];
			for &k in &round[&place(c)] {
				let w = wide[k as usize];
				if dot(unit(w), flat) > 0.788 {
					sum = std::array::from_fn(|a| sum[a] + w[a]);
				}
			}
			// Some models turn their faces the other way round than their normals.
			unit(sum).map(|x| if lean < 0. { -x } else { x })
		})
	}).collect()
}

/// How far corner `e` stands from the edge across from it.
fn height(p: [[f32; 3]; 3], e: usize) -> f32 {
	let (a, b) = (p[(e + 1) % 3], p[(e + 2) % 3]);
	let (n, l) = (cross(minus(b, a), minus(p[e], a)), minus(b, a));
	(dot(n, n) / dot(l, l).max(1e-14)).sqrt()
}

/// Where two faces meet at more than about 25 degrees the metal is worn (outward) or dirty (inward).
fn bends(points: &[[f32; 3]], faces: &[(u32, [u32; 3])]) -> Vec<[i8; 3]> {
	let mut places: HashMap<[i32; 3], u32> = HashMap::with_capacity(points.len());
	let at: Vec<u32> = points.iter().map(|p| {
		let n = places.len() as u32;
		*places.entry(p.map(|x| (x * 2e4).round() as i32)).or_insert(n)
	}).collect();
	let normal = |f: &[u32; 3]| {
		let p = f.map(|i| points[i as usize]);
		let n = cross(minus(p[1], p[0]), minus(p[2], p[0]));
		n.map(|x| x / dot(n, n).sqrt().max(1e-14))
	};
	let mut meet: HashMap<(u32, u32), Vec<(u32, u8)>> = HashMap::with_capacity(faces.len() * 2);
	for (i, (_, f)) in faces.iter().enumerate() {
		for e in 0..3 {
			let (a, b) = (at[f[(e + 1) % 3] as usize], at[f[(e + 2) % 3] as usize]);
			if a != b {
				meet.entry((a.min(b), a.max(b))).or_default().push((i as u32, e as u8));
			}
		}
	}
	let mut out = vec![[0i8; 3]; faces.len()];
	for m in meet.values() {
		let &[(i, e), (j, g)] = &m[..] else { continue };
		let (a, b) = (&faces[i as usize].1, &faces[j as usize].1);
		let (n, k) = (normal(a), normal(b));
		if !(-0.9..0.9).contains(&dot(n, k)) {
			continue;
		}
		let over = dot(n, minus(points[b[usize::from(g)] as usize], points[a[(usize::from(e) + 1) % 3] as usize]));
		let s = if over < 0. { 1 } else { -1 };
		out[i as usize][usize::from(e)] = s;
		out[j as usize][usize::from(g)] = s;
	}
	out
}

/// A cut line has this many metres of room for the same point.
const SAME: f32 = 2e-5;
/// Nearer to a plane than this: on it.
const ON: f32 = 1e-6;

/// The piece cut out, its cuts closed.
pub fn piece(src: &Source, p: &Piece, axis_z: f32) -> Vec<Tri> {
	let mut t: Vec<Tri> = (0..src.faces.len()).filter(|&i| p.names.contains(&src.names[i])).map(|i| src.tri(i)).collect();
	// The sides first: what is left of a tube then has one closed outline across the barrel.
	let mut order: Vec<&Plane> = p.planes.iter().collect();
	order.sort_by_key(|q| if q.kind == 0 { 1 } else { 0 });
	for (k, q) in order.into_iter().enumerate() {
		t = cut(&t, q, Some(axis_z));
		for t in t.iter_mut().filter(|t| t.key.is_none() && t.cut == 0) {
			t.cut = k as u8 + 1;
		}
	}
	lips(&mut t, axis_z);
	t
}

fn depth(q: &Plane, p: [f32; 3]) -> f32 {
	let d = dot([p[0] - q.at[0], p[1] - q.at[1], p[2] - q.at[2]], q.n);
	if d.abs() < ON { 0. } else { d }
}

fn less(a: &Corner, b: &Corner) -> bool {
	a.p < b.p
}

/// The point between two corners on the plane; the same whichever corner comes first.
fn between(a: &Corner, da: f32, b: &Corner, db: f32) -> Corner {
	let (a, da, b, db) = if less(a, b) { (a, da, b, db) } else { (b, db, a, da) };
	let k = da / (da - db);
	let m = |x: f32, y: f32| x + (y - x) * k;
	Corner { p: std::array::from_fn(|i| m(a.p[i], b.p[i])), n: std::array::from_fn(|i| m(a.n[i], b.n[i])), uv: std::array::from_fn(|i| m(a.uv[i], b.uv[i])), bend: std::array::from_fn(|i| m(a.bend[i], b.bend[i])) }
}

fn cut(t: &[Tri], q: &Plane, axis: Option<f32>) -> Vec<Tri> {
	let mut out = Vec::with_capacity(t.len());
	let mut lines: Vec<[[f32; 3]; 2]> = Vec::new();
	for t in t {
		let d = t.c.map(|c| depth(q, c.p));
		if d.iter().all(|&d| d <= 0.) {
			if d.iter().any(|&d| d < 0.) {
				// An edge that lies in the plane closes the outline too.
				for i in 0..3 {
					if d[i] == 0. && d[(i + 1) % 3] == 0. {
						lines.push([t.c[i].p, t.c[(i + 1) % 3].p]);
					}
				}
				out.push(*t);
			}
			continue;
		}
		if d.iter().all(|&d| d >= 0.) {
			continue;
		}
		let (mut poly, mut on) = (Vec::with_capacity(4), Vec::with_capacity(2));
		for i in 0..3 {
			let k = (i + 1) % 3;
			if d[i] <= 0. {
				poly.push(t.c[i]);
				if d[i] == 0. {
					on.push(t.c[i].p);
				}
			}
			if d[i] * d[k] < 0. {
				let c = between(&t.c[i], d[i], &t.c[k], d[k]);
				on.push(c.p);
				poly.push(c);
			}
		}
		for i in 2..poly.len() {
			out.push(Tri { c: [poly[0], poly[i - 1], poly[i]], ..*t });
		}
		if let [a, b] = on[..] {
			lines.push([a, b]);
		}
	}
	close(&lines, q, axis.filter(|_| q.kind == 0), &mut out);
	out
}

/// Points nearer than `SAME` are one.
#[derive(Default)]
struct Weld {
	cells: HashMap<[i32; 3], Vec<usize>>,
	points: Vec<[f32; 3]>,
}

impl Weld {
	fn at(&mut self, p: [f32; 3]) -> usize {
		let c = p.map(|x| (x / (SAME * 2.)).floor() as i32);
		for i in 0..27 {
			let k = [c[0] + i % 3 - 1, c[1] + i / 3 % 3 - 1, c[2] + i / 9 - 1];
			if let Some(&j) = self.cells.get(&k).and_then(|v| v.iter().find(|&&j| (0..3).all(|a| (self.points[j][a] - p[a]).abs() < SAME))) {
				return j;
			}
		}
		self.points.push(p);
		self.cells.entry(c).or_default().push(self.points.len() - 1);
		self.points.len() - 1
	}
}

/// `Tri::cut` of the thickness at a mouth.
const LIP: u8 = 254;
/// How thick the metal of a weapon is that is only a skin (metres).
const WALL: f32 = 0.009;

/// An open outline across the barrel is the edge of a mere skin: it gets the thickness real metal has, towards the axis.
fn wall(chain: &mut Vec<usize>, w: &mut Weld, axis: Option<f32>) {
	let Some(z) = axis else { return };
	let p: Vec<[f32; 3]> = chain.iter().map(|&i| w.points[i]).collect();
	let long: f32 = p.windows(2).map(|q| { let d = minus(q[1], q[0]); dot(d, d).sqrt() }).sum();
	let gap = minus(p[p.len() - 1], p[0]);
	let deep = |p: &[f32; 3]| p[1].hypot(p[2] - z);
	// Only a true arc: long, its ends far from each other, nowhere near the axis.
	if long < 0.02 || dot(gap, gap).sqrt() < long * 0.5 || p.iter().any(|p| deep(p) < 0.04) {
		return;
	}
	for q in p.iter().rev() {
		let k = 1. - WALL / deep(q);
		let i = w.at([q[0], q[1] * k, z + (q[2] - z) * k]);
		chain.push(i);
	}
}

/// Where a skin round the barrel simply ends (a mouth), it gets the same thickness: a broad ring as real metal has, no paper edge.
fn lips(t: &mut Vec<Tri>, z: f32) {
	let mut w = Weld::default();
	let mut edges: HashMap<(usize, usize), u32> = HashMap::new();
	let (mut lo, mut hi) = (f32::MAX, f32::MIN);
	for t in t.iter() {
		let i = t.c.map(|c| w.at(c.p));
		for c in &t.c {
			(lo, hi) = (lo.min(c.p[0]), hi.max(c.p[0]));
		}
		for (a, b) in [(i[0], i[1]), (i[1], i[2]), (i[2], i[0])] {
			if a != b {
				*edges.entry((a.min(b), a.max(b))).or_default() += 1;
			}
		}
	}
	// Only what lies at an end of the piece, straight across the barrel.
	let mut open: Vec<_> = edges.into_iter().filter(|e| e.1 == 1).map(|e| e.0).collect();
	open.sort_unstable();
	for (end, side) in [(lo, -1f32), (hi, 1.)] {
		let lines: Vec<_> = open.iter().map(|&(a, b)| [w.points[a], w.points[b]]).filter(|l| l.iter().all(|p| (p[0] - end).abs() < 0.0015)).collect();
		let mut own = Weld::default();
		for chain in outlines(&lines, &mut own, None) {
			let p: Vec<[f32; 3]> = chain.iter().map(|&i| own.points[i]).collect();
			let deep = |p: &[f32; 3]| p[1].hypot(p[2] - z);
			let long: f32 = p.windows(2).map(|q| { let d = minus(q[1], q[0]); dot(d, d).sqrt() }).sum();
			let r = p.iter().map(deep).fold((f32::MAX, 0f32), |e, r| (e.0.min(r), e.1.max(r)));
			if long < 0.02 || r.0 < 0.04 || r.1 > r.0 * 1.12 {
				continue;
			}
			let sink = |q: [f32; 3]| { let k = 1. - WALL / deep(&q); [end, q[1] * k, z + (q[2] - z) * k] };
			for q in p.windows(2) {
				let (a, b, c, d) = (q[0], q[1], sink(q[1]), sink(q[0]));
				for mut f in [[a, b, c], [a, c, d]] {
					if cross(minus(f[1], f[0]), minus(f[2], f[0]))[0] * side < 0. {
						f.swap(1, 2);
					}
					t.push(Tri { c: f.map(|p| Corner { p, n: [side, 0., 0.], uv: [0.; 2], bend: [FLAT; 3] }), key: None, cut: LIP });
				}
			}
		}
	}
}

/// The outlines of a cut, each a list of points; an open one is closed straight.
fn outlines(lines: &[[[f32; 3]; 2]], w: &mut Weld, axis: Option<f32>) -> Vec<Vec<usize>> {
	let mut next: HashMap<usize, Vec<usize>> = HashMap::new();
	let mut seen = std::collections::HashSet::new();
	for l in lines {
		let (a, b) = (w.at(l[0]), w.at(l[1]));
		if a != b && seen.insert((a.min(b), a.max(b))) {
			next.entry(a).or_default().push(b);
			next.entry(b).or_default().push(a);
		}
	}
	// Open ends first, so that a chain is walked from its end.
	let mut starts: Vec<usize> = next.keys().copied().collect();
	starts.sort_by_key(|k| (next[k].len() % 2 == 0, *k));
	let mut out = Vec::new();
	for s in starts {
		while !next[&s].is_empty() {
			let (mut chain, mut at) = (vec![s], s);
			while let Some(n) = next.get_mut(&at).and_then(Vec::pop) {
				if let Some(v) = next.get_mut(&n) {
					if let Some(i) = v.iter().position(|&x| x == at) {
						v.swap_remove(i);
					}
				}
				at = n;
				if at == s {
					break;
				}
				chain.push(at);
			}
			if chain.len() > 2 {
				if at != s {
					wall(&mut chain, w, axis);
				}
				out.push(chain);
			}
		}
	}
	out
}

fn close(lines: &[[[f32; 3]; 2]], q: &Plane, axis: Option<f32>, out: &mut Vec<Tri>) {
	if lines.len() < 3 {
		return;
	}
	let mut w = Weld::default();
	let rings = outlines(lines, &mut w, axis);
	let u = {
		let c = cross(q.n, if q.n[2].abs() < 0.9 { [0., 0., 1.] } else { [0., 1., 0.] });
		let l = dot(c, c).sqrt();
		c.map(|x| x / l)
	};
	let v = cross(q.n, u);
	let flat: Vec<[f32; 2]> = w.points.iter().map(|&p| [dot(p, u), dot(p, v)]).collect();
	for ring in areas(rings, &flat) {
		if pocket(&ring, &w.points, &flat, q, [u, v], out) {
			continue;
		}
		// Broad, but no room for a pocket: the ribs alone.
		let round: f32 = (0..ring.len()).map(|i| (flat[ring[i]], flat[ring[(i + 1) % ring.len()]])).map(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1])).sum();
		let all = area(&ring, &flat);
		let ribs = if all > BROAD && all > round * round * 0.02 { 1. } else { 0. };
		for t in ears(&ring, &flat) {
			let c = t.map(|i| Corner { p: w.points[i], n: q.n, uv: [ribs, 0.], bend: [FLAT; 3] });
			out.push(Tri { c, key: None, cut: 0 });
		}
	}
}

/// A pocket's rim and how deep it is (metres); smaller cut faces than `BROAD` (square metres) stay flat.
const RIM: f32 = 0.006;
const DEEP: f32 = 0.009;
const BROAD: f32 = 0.0012;

/// A broad cut face is no plain wall: a rim, and inside it a sunk floor with ribs (levelup.wgsl, material 3, uv.x = 1). False = leave it flat.
fn pocket(ring: &[usize], points: &[[f32; 3]], flat: &[[f32; 2]], q: &Plane, axes: [[f32; 3]; 2], out: &mut Vec<Tri>) -> bool {
	let (n, all) = (ring.len(), area(ring, flat));
	let mut own = ring.to_vec();
	own.sort_unstable();
	own.dedup();
	// A ring joined to its holes meets some points twice.
	if all < BROAD || own.len() != n {
		return false;
	}
	let p: Vec<[f32; 2]> = ring.iter().map(|&i| flat[i]).collect();
	let way = |i: usize| {
		let (a, b) = (p[i % n], p[(i + 1) % n]);
		let d = [b[0] - a[0], b[1] - a[1]];
		let l = d[0].hypot(d[1]).max(1e-9);
		[d[0] / l, d[1] / l]
	};
	let mut r: Vec<[f32; 2]> = (0..n).map(|i| {
		let (a, b) = (way(i + n - 1), way(i));
		let k = RIM / (1. + a[0] * b[0] + a[1] * b[1]).max(0.5);
		[p[i][0] - (a[1] + b[1]) * k, p[i][1] + (a[0] + b[0]) * k]
	}).collect();
	// Edges shorter than the rim turn round: their two ends become one.
	for _ in 0..12 {
		let mut whole = true;
		for i in 0..n {
			let (k, d) = ((i + 1) % n, way(i));
			if (r[k][0] - r[i][0]) * d[0] + (r[k][1] - r[i][1]) * d[1] < -1e-7 {
				let m = [(r[i][0] + r[k][0]) * 0.5, (r[i][1] + r[k][1]) * 0.5];
				(r[i], r[k], whole) = (m, m, false);
			}
		}
		if whole {
			break;
		}
	}
	let mut inner: Vec<usize> = (0..n).collect();
	inner.dedup_by(|a, b| (r[*a][0] - r[*b][0]).hypot(r[*a][1] - r[*b][1]) < 1e-5);
	if inner.len() < 3 {
		return false;
	}
	let (left, floor) = (area(&inner, &r), ears(&inner, &r));
	let filled: f32 = floor.iter().map(|t| area(t, &r)).sum();
	if left < all * 0.45 || (filled - left).abs() > left * 0.02 || r.iter().any(|&k| !inside(k, ring, flat)) {
		return false;
	}
	let high = dot(points[ring[0]], q.n);
	let at = |k: [f32; 2], deep: f32| -> [f32; 3] { std::array::from_fn(|i| axes[0][i] * k[0] + axes[1][i] * k[1] + q.n[i] * (high - deep)) };
	let mut face = |c: [[f32; 3]; 3], n: [f32; 3], uv: f32| out.push(Tri { c: c.map(|p| Corner { p, n, uv: [uv, 0.], bend: [FLAT; 3] }), key: None, cut: 0 });
	for i in 0..n {
		let k = (i + 1) % n;
		let (a, b, c, d) = (points[ring[i]], points[ring[k]], at(r[k], 0.), at(r[i], 0.));
		face([a, b, c], q.n, 0.);
		face([a, c, d], q.n, 0.);
		let (e, f, w) = (at(r[k], DEEP), at(r[i], DEEP), way(i));
		let side = std::array::from_fn(|j| axes[1][j] * w[0] - axes[0][j] * w[1]);
		face([d, c, e], side, 0.);
		face([d, e, f], side, 0.);
	}
	for t in floor {
		face(t.map(|i| at(r[i], DEEP)), q.n, 1.);
	}
	true
}

fn area(r: &[usize], p: &[[f32; 2]]) -> f32 {
	(0..r.len()).map(|i| (p[r[i]], p[r[(i + 1) % r.len()]])).map(|(a, b)| a[0] * b[1] - b[0] * a[1]).sum::<f32>() * 0.5
}

fn inside(q: [f32; 2], r: &[usize], p: &[[f32; 2]]) -> bool {
	let mut c = false;
	for i in 0..r.len() {
		let (a, b) = (p[r[i]], p[r[(i + 1) % r.len()]]);
		if (a[1] > q[1]) != (b[1] > q[1]) && q[0] < (b[0] - a[0]) * (q[1] - a[1]) / (b[1] - a[1]) + a[0] {
			c = !c;
		}
	}
	c
}

/// Outlines inside others are holes: each is joined to the one around it. All come back turning left.
fn areas(mut rings: Vec<Vec<usize>>, p: &[[f32; 2]]) -> Vec<Vec<usize>> {
	rings.retain(|r| area(r, p).abs() > 1e-9);
	let around: Vec<Vec<usize>> = (0..rings.len()).map(|i| (0..rings.len()).filter(|&j| j != i && area(&rings[j], p).abs() > area(&rings[i], p).abs() && inside(p[rings[i][0]], &rings[j], p)).collect()).collect();
	let mut out: Vec<(usize, Vec<usize>)> = Vec::new();
	for (i, r) in rings.iter().enumerate().filter(|(i, _)| around[*i].len() % 2 == 0) {
		let mut r = r.clone();
		if area(&r, p) < 0. {
			r.reverse();
		}
		out.push((i, r));
	}
	for (i, r) in rings.iter().enumerate().filter(|(i, _)| around[*i].len() % 2 == 1) {
		let Some((_, o)) = out.iter_mut().find(|(k, _)| around[i].contains(k) && around[*k].len() + 1 == around[i].len()) else { continue };
		let mut r = r.clone();
		if area(&r, p) > 0. {
			r.reverse();
		}
		let far = |a: usize, b: usize| (p[a][0] - p[b][0]).powi(2) + (p[a][1] - p[b][1]).powi(2);
		let mut best = (f32::MAX, 0, 0);
		for (x, &a) in o.iter().enumerate() {
			for (y, &b) in r.iter().enumerate() {
				let d = far(a, b);
				if d < best.0 {
					best = (d, x, y);
				}
			}
		}
		let (_, x, y) = best;
		let mut joined = o[..=x].to_vec();
		joined.extend((0..=r.len()).map(|k| r[(y + k) % r.len()]));
		joined.extend_from_slice(&o[x..]);
		*o = joined;
	}
	out.into_iter().map(|(_, r)| r).collect()
}

/// Ear clipping. An outline that crosses itself still ends: then the best corner is taken as it is.
fn ears(ring: &[usize], p: &[[f32; 2]]) -> Vec<[usize; 3]> {
	let turn = |a: usize, b: usize, c: usize| (p[b][0] - p[a][0]) * (p[c][1] - p[a][1]) - (p[b][1] - p[a][1]) * (p[c][0] - p[a][0]);
	let mut r = ring.to_vec();
	let mut out = Vec::with_capacity(r.len());
	while r.len() > 3 {
		let n = r.len();
		let ear = (0..n).find(|&i| {
			let (a, b, c) = (r[(i + n - 1) % n], r[i], r[(i + 1) % n]);
			turn(a, b, c) > 1e-12 && !r.iter().any(|&q| q != a && q != b && q != c && turn(a, b, q) > 0. && turn(b, c, q) > 0. && turn(c, a, q) > 0.)
		});
		let i = ear.unwrap_or_else(|| {
			let bend = |i: usize| turn(r[(i + n - 1) % n], r[i], r[(i + 1) % n]).abs();
			(0..n).min_by(|&x, &y| bend(x).total_cmp(&bend(y))).unwrap_or(0)
		});
		if ear.is_some() {
			out.push([r[(i + n - 1) % n], r[i], r[(i + 1) % n]]);
		}
		r.remove(i);
	}
	if r.len() == 3 && turn(r[0], r[1], r[2]) > 0. {
		out.push([r[0], r[1], r[2]]);
	}
	out
}

/// The whole face lies in one of the cuts (and along it: a narrow strip of skin beside a cut is skin).
pub fn lies_in(t: &Tri, planes: &[Plane]) -> bool {
	let n = cross(minus(t.c[1].p, t.c[0].p), minus(t.c[2].p, t.c[0].p));
	let l = dot(n, n).sqrt();
	planes.iter().any(|q| dot(n, q.n).abs() > 0.9 * l && t.c.iter().all(|c| depth(q, c.p).abs() < 3e-4))
}

/// The face lit as the flat plane it is (the weapon's own corners there are rounded over to its outside).
pub fn even(mut t: Tri) -> Tri {
	let p = t.c.map(|c| c.p);
	let n = cross(minus(p[1], p[0]), minus(p[2], p[0]));
	if dot(n, n) > 0. {
		let side = if t.c.iter().map(|c| dot(n, c.n)).sum::<f32>() < 0. { -1. } else { 1. };
		for c in &mut t.c {
			c.n = n.map(|x| x * side);
		}
	}
	t
}

/// Centimetres (signed) to the cuts of the piece, each in its own place: two across the barrel, the two sides; 9 = none. Straight over
/// every triangle, so a line drawn from it is thin on big triangles too.
pub fn seam(p: [f32; 3], planes: &[Plane]) -> [f32; 4] {
	let mut s = [9f32; 4];
	let mut across = 0;
	for q in planes {
		let d = depth(q, p) * 100.;
		match q.kind {
			0 if across < 2 => {
				s[across] = d;
				across += 1;
			}
			0 => {}
			k => s[usize::from(k) + 1] = d,
		}
	}
	s
}

/// Edges that only one triangle has (points of the same place are one): (open, all).
pub fn open_edges(t: &[Tri]) -> (usize, usize) {
	let mut w = Weld::default();
	let mut n: HashMap<(usize, usize), u32> = HashMap::new();
	for t in t {
		let i = t.c.map(|c| w.at(c.p));
		for (a, b) in [(i[0], i[1]), (i[1], i[2]), (i[2], i[0])] {
			if a != b {
				*n.entry((a.min(b), a.max(b))).or_default() += 1;
			}
		}
	}
	(n.values().filter(|&&c| c == 1).count(), n.len())
}
