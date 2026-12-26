//! Longer fur in the rest pose: blades that start part of the way along each strand of a body, follow the lie of the fur round
//! it and close into tufts. No engine types here. Every point is its place at length 0, a way per unit of length, and a fall
//! per unit of length; skin.wgsl adds the last two.
use crate::looks::Fur;
use std::collections::HashMap;

type V = [f32; 3];
fn add(a: V, b: V) -> V { [a[0] + b[0], a[1] + b[1], a[2] + b[2]] }
fn sub(a: V, b: V) -> V { [a[0] - b[0], a[1] - b[1], a[2] - b[2]] }
fn mul(a: V, k: f32) -> V { [a[0] * k, a[1] * k, a[2] * k] }
fn dot(a: V, b: V) -> f32 { a[0] * b[0] + a[1] * b[1] + a[2] * b[2] }
fn cross(a: V, b: V) -> V { [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]] }
fn unit(a: V) -> V { mul(a, 1. / dot(a, a).sqrt().max(1e-9)) }

pub struct Body<'a> {
	pub points: &'a [V],
	pub normals: &'a [V],
	/// Strands: one triangle each, corners 0 and 1 the root, 2 the tip.
	pub strands: &'a [[u32; 3]],
	/// Faces no hair may go through, and points round which it stays short (eyes, mouth, nose).
	pub cloth: &'a [[u32; 3]],
	pub free: &'a [V],
}
#[derive(Clone, Copy, Default)]
pub struct Point { pub at: V, pub way: V, pub fall: f32 }
/// Points 0 and 1 stand on the strand `share` of the way to its tip, 2 and 3 in the middle, 4 is the tip.
pub struct Blade { pub strand: u32, pub share: f32, pub points: [Point; 5] }
pub const MIDDLE: f32 = 0.55;
pub const FACES: [[u32; 3]; 3] = [[0, 1, 2], [2, 1, 3], [2, 3, 4]];
#[derive(Default)]
pub struct Coat {
	pub blades: Vec<Blade>,
	/// Strands whose own tip is combed down: number of the strand, way per unit of length.
	pub combed: Vec<(u32, V)>,
}

/// The same number for the same strand, always.
fn chance(a: usize, b: usize, c: usize) -> f32 {
	let mut x = (a as u64) << 20 ^ (b as u64) << 8 ^ c as u64;
	x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
	x = (x ^ x >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
	x = (x ^ x >> 27).wrapping_mul(0x94d0_49bb_1331_11eb);
	((x ^ x >> 31) >> 40) as f32 / (1u64 << 24) as f32
}
fn cell(p: V, size: f32) -> [i32; 3] { p.map(|v| (v / size).floor() as i32) }
fn near(c: [i32; 3]) -> impl Iterator<Item = [i32; 3]> {
	(0..27).map(move |i| [c[0] + i % 3 - 1, c[1] + i / 3 % 3 - 1, c[2] + i / 9 - 1])
}

/// Cells of 3 mm round the fur that lie at a face of the clothes, one cell wider on each side.
struct Cloth { low: V, size: [usize; 3], bits: Vec<u64> }
const FINE: f32 = 0.003;
impl Cloth {
	fn new(b: &Body, roots: &[V]) -> Self {
		let (mut low, mut high) = ([f32::MAX; 3], [f32::MIN; 3]);
		for r in roots {
			for k in 0..3 {
				low[k] = low[k].min(r[k] - 0.1);
				high[k] = high[k].max(r[k] + 0.1);
			}
		}
		let size = [0, 1, 2].map(|k| (((high[k] - low[k]) / FINE).max(0.) as usize + 1).min(1024));
		let mut s = Self { low, size, bits: vec![0; size[0] * size[1] * size[2] / 64 + 1] };
		let mut seen = std::collections::HashSet::new();
		for f in b.cloth {
			let [p, q, r] = f.map(|i| b.points[i as usize]);
			if (0..3).any(|k| p[k].max(q[k]).max(r[k]) < low[k] || p[k].min(q[k]).min(r[k]) > high[k]) { continue }
			let (u, v) = (sub(q, p), sub(r, p));
			let long = dot(u, u).max(dot(v, v)).max(dot(sub(q, r), sub(q, r))).sqrt();
			let n = ((long / 0.0025).ceil() as usize).clamp(1, 200);
			for i in 0..=n {
				for j in 0..=n - i {
					let at = add(p, add(mul(u, i as f32 / n as f32), mul(v, j as f32 / n as f32)));
					let c = cell(sub(at, low), FINE);
					if seen.insert(c) {
						for c in near(c) {
							if let Some(i) = s.index(c) { s.bits[i / 64] |= 1 << (i % 64) }
						}
					}
				}
			}
		}
		s
	}
	fn index(&self, c: [i32; 3]) -> Option<usize> {
		if (0..3).any(|k| c[k] < 0 || c[k] as usize >= self.size[k]) { return None }
		Some((c[2] as usize * self.size[1] + c[1] as usize) * self.size[0] + c[0] as usize)
	}
	fn touches(&self, p: V) -> bool {
		self.index(cell(sub(p, self.low), FINE)).is_some_and(|i| self.bits[i / 64] >> (i % 64) & 1 != 0)
	}
}

struct Strand { root: V, tip: V, way: V, side: V, normal: V, lead: usize, long: f32, fur: Fur }

const WIDE: f32 = 0.009;
fn strands(b: &Body, zone: fn(V) -> Fur) -> Vec<Strand> {
	let mut grid: HashMap<[i32; 3], Vec<u32>> = HashMap::new();
	let mut out = Vec::with_capacity(b.strands.len());
	for (i, f) in b.strands.iter().enumerate() {
		let [p, q, tip] = f.map(|i| b.points[i as usize]);
		let root = mul(add(p, q), 0.5);
		let d = sub(tip, root);
		grid.entry(cell(root, WIDE)).or_default().push(i as u32);
		out.push(Strand { root, tip, way: unit(d), side: [0.; 3], normal: unit(b.normals[f[2] as usize]), lead: usize::MAX, long: dot(d, d).sqrt(), fur: zone(root) });
	}
	// Near an eye, the mouth and the nose the fur stays as it is.
	let mut few = HashMap::new();
	for p in b.free { few.entry(cell(*p, 0.005)).or_insert(*p); }
	let few: Vec<V> = few.into_values().collect();
	for s in &mut out {
		let gap = few.iter().map(|p| { let d = sub(*p, s.root); dot(d, d) }).fold(1., f32::min).sqrt();
		s.fur.grow *= ((gap - 0.012) / 0.03).clamp(0., 1.);
	}
	// The lie of the fur: half its own way, half that of the strands round it, less of the part that stands up.
	let combed: Vec<V> = out.iter().map(|s| {
		let mut mean = [0.; 3];
		for c in near(cell(s.root, WIDE)) {
			for &j in grid.get(&c).into_iter().flatten() {
				let o = &out[j as usize];
				let d = sub(o.root, s.root);
				if dot(d, d) < WIDE * WIDE { mean = add(mean, o.way) }
			}
		}
		let way = unit(add(mul(s.way, 0.45), mul(unit(mean), 0.55)));
		unit(sub(way, mul(s.normal, s.fur.comb * dot(way, s.normal))))
	}).collect();
	for (s, way) in out.iter_mut().zip(combed) {
		s.way = way;
		s.side = unit(cross(s.normal, way));
	}
	// Tufts: whoever comes first by chance leads all free strands within 9 mm.
	let mut order: Vec<usize> = (0..out.len()).collect();
	order.sort_by(|a, b| chance(*a, 99, 0).total_cmp(&chance(*b, 99, 0)));
	for i in order {
		if out[i].lead != usize::MAX { continue }
		let root = out[i].root;
		for c in near(cell(root, WIDE)) {
			for &j in grid.get(&c).into_iter().flatten() {
				let s = &mut out[j as usize];
				let d = sub(s.root, root);
				if s.lead == usize::MAX && dot(d, d) < WIDE * WIDE { s.lead = i }
			}
		}
	}
	out
}

pub fn grow(b: &Body, zone: fn(V) -> Fur) -> Coat {
	let all = strands(b, zone);
	let cloth = Cloth::new(b, &all.iter().map(|s| s.root).collect::<Vec<_>>());
	let mut out = Coat::default();
	for (i, s) in all.iter().enumerate() {
		let laid = add(s.root, mul(s.way, s.long));
		let tip = add(s.tip, mul(sub(laid, s.tip), s.fur.lay));
		if s.fur.settle { out.combed.push((i as u32, sub(tip, s.tip))) }
		if s.fur.grow < 0.0008 || cloth.touches(s.root) { continue }
		let lead = sub(all[s.lead].root, s.root);
		let lead = sub(lead, mul(s.way, dot(lead, s.way)));
		let down = [0., 0., -1.];
		let down = sub(down, mul(s.normal, dot(down, s.normal).min(0.)));
		let [p, q, _] = b.strands[i].map(|i| b.points[i as usize]);
		for k in 0..s.fur.blades as usize {
			let r = |n| chance(i, k, n);
			let long = s.fur.grow * (0.55 + 0.6 * r(2)) * (0.75 + 0.5 * chance(s.lead, k, 7));
			let share = 0.3 + 0.25 * r(3);
			let from = add(add(s.root, mul(sub(tip, s.root), share)), mul(s.side, (r(0) - 0.5) * s.fur.spread));
			let to = add(tip, mul(s.side, (r(4) - 0.5) * s.fur.spread));
			let turn = add(s.way, add(mul(s.side, 0.5 * (r(0) - 0.5)), mul(s.normal, 0.2 * (r(1) - 0.5))));
			let mut way = add(mul(unit(turn), long), mul(lead, 0.55 * (long / 0.012).min(1.)));
			let mut fall = 0.35 * long;
			// Cap, collar, armour: shorter until neither the middle nor the tip comes near.
			for _ in 0..6 {
				let at = |h: f32| add(add(from, mul(add(sub(to, from), way), h)), mul(down, fall * h * h));
				if !cloth.touches(at(0.6)) && !cloth.touches(at(1.)) { break }
				way = mul(way, 0.55);
				fall *= 0.55;
			}
			if fall < 0.00028 { continue }
			let half = mul(sub(q, p), 0.5 * (1. - share));
			let at = |h: f32, side: f32| Point { at: add(add(from, mul(sub(to, from), h)), mul(half, side)), way: mul(way, h), fall: fall * h * h };
			out.blades.push(Blade { strand: i as u32, share, points: [at(0., -1.), at(0., 1.), at(MIDDLE, -0.72), at(MIDDLE, 0.72), at(1., 0.)] });
		}
	}
	out
}
