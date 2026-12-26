//! Which bodies of the new scenery give light. Its light table was made from everything that glows in the new pictures, painted things
//! (a yellow ladder) among them. The disc knows better: its real lamps are marked (texel alpha above 0x80, `GlowRun`) or their light is
//! painted into the ground beside them (vertex colour), or their picture is burnt out (full value, pale in its core: a red light strip is
//! 255,84,84 there, a yellow pipe 206,186,58, a cream wall 228,209,164). A light with none of these that would outshine what the disc painted there gives
//! none; its body keeps its own glow. Lights that stand in one row with the same colour are one thing: what most of it shows goes for all. A pack hands the disc's side over when a level is read; without it every light stays.
//! `RAC_TUNE` lamp_truth=0: all lights as in the table. `RAC_LAMP_TRUTH=1`: one line for every light that is looked at.
use super::retail_glow::GlowRun;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

type V3 = [f32; 3];
/// A face of the ground with its baked light at the corners (1 = the picture's own brightness).
pub struct Face { pub at: [V3; 3], pub light: [V3; 3] }
/// A light: its row in the table, middle, colour, power, half length, width.
pub struct Light { pub row: usize, pub at: V3, pub rgb: V3, pub power: f32, pub half: V3, pub width: f32 }
/// The glowing texels as cells of `MARK` metres.
struct Disc { level: usize, marks: HashSet<[i32; 3]>, burnt: HashMap<[i32; 3], Vec<V3>>, paint: Vec<(V3, [V3; 3])>, lit: Arc<Vec<[V3; 3]>>, faces: Vec<Face> }

/// The levels read last (two: the next one may be read while this one still runs). Loader writes, scene setup reads.
static DISC: Mutex<Vec<Arc<Disc>>> = Mutex::new(Vec::new());

const MARK: f32 = 2.;
/// A mark this near explains a light (metres).
const MARK_NEAR: f32 = 8.;
/// How far the painted light round a body counts, and how far its own hue is looked for.
const ROUND: f32 = 4.5;
const CLOSE: f32 = 2.;
/// Share of the light's own hue in the painted light that explains it.
const HUE: f32 = 0.5;
/// Light one metre off against the painted brightness: up to the first a light stays, from the second on it gives nothing.
const OVER: [f32; 2] = [15.5, 18.];
const CELL: f32 = 4.;
/// A burnt out picture explains a light of its colour this near (metres).
const BURNT_NEAR: f32 = 1.5;
/// A picture of the light's colour that is not burnt out, this near = a painted thing, if the painted light round it leans away from that
/// colour (`LEAN`). For it the limits are `OVER_PAINT`.
const PAINT_NEAR: f32 = 1.;
const PAINT_CELL: f32 = 2.;
const LEAN: f32 = 0.05;
const OVER_PAINT: [f32; 2] = [6., 9.];
/// Painted light of this mean brightness = the disc has a lamp here, whatever its colour.
const BRIGHT: f32 = 1.;
/// Lights of one colour with a gap this small between them (metres) are parts of one thing.
const JOINED: f32 = 4.;

pub fn on() -> bool { crate::devtune::f32("lamp_truth", 1.) > 0.5 }

fn sub(a: V3, b: V3) -> V3 { [a[0]-b[0], a[1]-b[1], a[2]-b[2]] }
fn dot(a: V3, b: V3) -> f32 { a[0]*b[0] + a[1]*b[1] + a[2]*b[2] }
fn area(t: &[V3; 3]) -> f32 {
	let (a, b) = (sub(t[1], t[0]), sub(t[2], t[0]));
	let c = [a[1]*b[2]-a[2]*b[1], a[2]*b[0]-a[0]*b[2], a[0]*b[1]-a[1]*b[0]];
	0.5 * dot(c, c).sqrt()
}
fn key(p: V3, size: f32) -> [i32; 3] { p.map(|v| (v / size).floor() as i32) }
/// The middle points of the n x n equal parts of a triangle, as shares of its corners.
fn parts(n: usize) -> impl Iterator<Item = V3> {
	(0..n).flat_map(move |i| (0..2 * (n - i) - 1).map(move |k| {
		let (j, o) = (k / 2, if k % 2 == 0 { 1. / 3. } else { 2. / 3. });
		let (u, v) = ((i as f32 + o) / n as f32, (j as f32 + o) / n as f32);
		[1. - u - v, u, v]
	}))
}
fn cut(t: &[V3; 3], size: f32, most: usize) -> usize {
	let long = [(0, 1), (1, 2), (2, 0)].map(|(a, b)| { let d = sub(t[a], t[b]); dot(d, d) }).into_iter().fold(0f32, f32::max).sqrt();
	((long / size).ceil() as usize).clamp(1, most)
}
fn mix<const N: usize>(c: &[[f32; N]; 3], w: V3) -> [f32; N] { std::array::from_fn(|i| c[0][i]*w[0] + c[1][i]*w[1] + c[2][i]*w[2]) }

/// What a picture says about light: its hue, and true = it shows a light (its brightest tenth is near full value and pale, or it is
/// a bright field in a dark frame: a lit window), false = a painted
/// colour. `None` = grey, says nothing.
pub fn picture(rgba: &[[u8; 4]]) -> Option<(V3, bool)> {
	let mut n = [0usize; 766];
	let bright = |c: &[u8; 4]| c[0] as usize + c[1] as usize + c[2] as usize;
	for c in rgba { n[bright(c)] += 1; }
	let (mut least, mut have) = (765, n[765]);
	while have * 10 < rgba.len() { least -= 1; have += n[least]; }
	let (mut all, mut top) = ([0f32; 3], [0f32; 3]);
	for c in rgba {
		for i in 0..3 { all[i] += c[i] as f32; if bright(c) >= least { top[i] += c[i] as f32; } }
	}
	let top = top.map(|v| v / have.max(1) as f32);
	let (most, least) = (top[0].max(top[1]).max(top[2]), top[0].min(top[1]).min(top[2]));
	let mean = all[0].max(all[1]).max(all[2]) / rgba.len().max(1) as f32;
	let (h, lit) = (hue(all), most >= 250. && least >= 60. || most >= 235. && least >= 100. || most >= 200. && most >= 1.6 * mean);
	(lit || h.iter().any(|&v| v < 0.8)).then_some((h, lit))
}

/// The disc's side of this level is there already.
pub fn has(level: usize) -> bool { DISC.lock().is_ok_and(|d| d.iter().any(|x| x.level == level)) }

/// `seen`: the triangles whose picture says something (`picture`).
pub fn hand(level: usize, glow: &[GlowRun], faces: Vec<Face>, seen: &[((V3, bool), [V3; 3])]) {
	let mut hot: HashMap<[i32; 3], Vec<V3>> = HashMap::new();
	for ((h, _), p) in seen.iter().filter(|s| s.0.1) {
		for w in parts(cut(p, 0.5, 24)) {
			let c = hot.entry(key(mix(p, w), 1.)).or_default();
			if !c.contains(h) { c.push(*h); }
		}
	}
	let paint = seen.iter().filter(|s| !s.0.1).map(|s| (s.0.0, s.1)).collect();
	let (mut marks, mut lit) = (HashSet::new(), Vec::new());
	for r in glow.iter().filter(|r| r.layer.is_none() && r.w > 0 && r.h > 0) {
		let texel = |uv: [f32; 2]| {
			let at = |v: f32, n: u32, clamp: bool| ((if clamp { v.clamp(0., 0.9999) } else { v - v.floor() }) * n as f32).min(n as f32 - 1.) as usize;
			r.rgba.get(at(uv[1], r.h, r.clamp[1]) * r.w as usize + at(uv[0], r.w, r.clamp[0])).map_or(0, |c| c[3])
		};
		for t in r.verts.chunks_exact(3) {
			let p = [t[0].pos, t[1].pos, t[2].pos];
			let mut any = false;
			// A lamp of the plant table shines itself; it says nothing about our lights.
			let told = t[0].col[3] == super::retail_glow::TOLD;
			for w in parts(cut(&p, 0.15, 16)) {
				if texel(mix(&[t[0].uv, t[1].uv, t[2].uv], w)) > 0x82 { any = true; if !told { marks.insert(key(mix(&p, w), MARK)); } }
			}
			if any { lit.push(p); }
		}
	}
	let Ok(mut d) = DISC.lock() else { return };
	d.retain(|x| x.level != level);
	if d.len() > 1 { d.remove(0); }
	d.push(Arc::new(Disc { level, marks, burnt: hot, paint, lit: Arc::new(lit), faces }));
}

/// The triangles of the level file that glow, at their place there (lamp_reach.rs).
pub(super) fn lit(level: usize) -> Option<Arc<Vec<[V3; 3]>>> { DISC.lock().ok()?.iter().find(|x| x.level == level).map(|x| x.lit.clone()) }

/// The box of a triangle holds one of these cells.
fn touches(t: &[V3; 3], near: &HashSet<[i32; 3]>, size: f32) -> bool {
	let end = |f: fn(f32, f32) -> f32| key([0, 1, 2].map(|i| f(f(t[0][i], t[1][i]), t[2][i])), size);
	let (a, b) = (end(f32::min), end(f32::max));
	(a[0]..=b[0]).any(|x| (a[1]..=b[1]).any(|y| (a[2]..=b[2]).any(|z| near.contains(&[x, y, z]))))
}
/// Distance of `p` from the light's rod.
fn off(p: V3, l: &Light) -> f32 {
	let (d, n) = (sub(p, l.at), dot(l.half, l.half));
	let s = if n > 0. { (dot(d, l.half) / n).clamp(-1., 1.) } else { 0. };
	let q = [d[0]-l.half[0]*s, d[1]-l.half[1]*s, d[2]-l.half[2]*s];
	dot(q, q).sqrt()
}
fn cells(l: &Light, r: f32, size: f32) -> impl Iterator<Item = [i32; 3]> {
	let lo = key([0, 1, 2].map(|i| l.at[i] - l.half[i].abs() - r), size);
	let hi = key([0, 1, 2].map(|i| l.at[i] + l.half[i].abs() + r), size);
	(lo[0]..=hi[0]).flat_map(move |x| (lo[1]..=hi[1]).flat_map(move |y| (lo[2]..=hi[2]).map(move |z| [x, y, z])))
}
fn hue(c: V3) -> V3 { let m = c[0].max(c[1]).max(c[2]).max(1e-6); c.map(|v| v / m) }
fn same(a: V3, b: V3) -> bool { (0..3).all(|i| (a[i] - b[i]).abs() <= 0.35) }
/// `f` for every number below `n`, in order, on several threads (map 8 has 20916 lights).
fn each<T: Send>(n: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
	let hands = std::thread::available_parallelism().map_or(4, |v| v.get() / 2).clamp(1, 8);
	if n < 256 || hands == 1 { return (0..n).map(f).collect(); }
	let part = n.div_ceil(hands);
	std::thread::scope(|s| {
		let f = &f;
		let runs: Vec<_> = (0..n).step_by(part).map(|a| s.spawn(move || (a..(a + part).min(n)).map(f).collect::<Vec<T>>())).collect();
		runs.into_iter().flat_map(|r| r.join().unwrap()).collect()
	})
}
type Grid = HashMap<[i32; 3], Vec<usize>>;
fn grid(lights: &[Light], size: f32) -> Grid {
	let mut g = Grid::new();
	for (i, l) in lights.iter().enumerate() { g.entry(key(l.at, size)).or_default().push(i); }
	g
}
fn round_about(g: &Grid, k: [i32; 3]) -> impl Iterator<Item = usize> + '_ {
	(0..27).flat_map(move |c| g.get(&[k[0] + c % 3 - 1, k[1] + c / 3 % 3 - 1, k[2] + c / 9 - 1]).into_iter().flatten().copied())
}
/// What all lights of one colour give together one metre beside each of them.
fn together(lights: &[Light], hues: &[V3]) -> Vec<f32> {
	const FAR: f32 = 16.;
	let g = grid(lights, FAR);
	let soft: Vec<f32> = lights.iter().map(|o| 1.35 + 2. * o.width * o.width + 0.32 * dot(o.half, o.half)).collect();
	each(lights.len(), |i| {
		let mut sum = 0.;
		for j in round_about(&g, key(lights[i].at, FAR)) {
			if !same(hues[j], hues[i]) { continue; }
			let d = sub(lights[j].at, lights[i].at);
			sum += lights[j].power / (soft[j] + dot(d, d));
		}
		sum
	})
}
/// Space between two rods, near enough: ends and middle of each against the other.
fn gap(a: &Light, b: &Light) -> f32 {
	let ends = |l: &Light| [-1., 0., 1.].map(|s| [0, 1, 2].map(|i| l.at[i] + s * l.half[i]));
	ends(a).into_iter().map(|p| off(p, b)).chain(ends(b).into_iter().map(|p| off(p, a))).fold(f32::MAX, f32::min)
}
/// One thing, one answer: a light goes with the bigger part (by power) of the lights joined to it. `None` = nothing known, no voice.
fn agree(lights: &[Light], hues: &[V3], own: Vec<Option<f32>>, weak: &[bool]) -> Vec<f32> {
	let g = grid(lights, JOINED * 2.);
	let long: Vec<f32> = lights.iter().map(|l| dot(l.half, l.half).sqrt()).collect();
	let mut now = own;
	for _ in 0..6 {
		now = each(lights.len(), |i| {
			let mine = now[i];
			if weak[i] || mine == Some(0.) { return mine; }
			let (k, mut said, mut all) = (key(lights[i].at, JOINED * 2.), 0., 0.);
			let near = |j: usize| {
				let (d, r) = (sub(lights[j].at, lights[i].at), JOINED + long[i] + long[j]);
				same(hues[j], hues[i]) && dot(d, d) < r * r && gap(&lights[i], &lights[j]) < JOINED
			};
			if !round_about(&g, k).any(|j| now[j].is_some_and(|v| v < 1.) && near(j)) { return mine; }
			for j in round_about(&g, k) {
				let Some(v) = now[j] else { continue };
				if near(j) { said += v * lights[j].power; all += lights[j].power; }
			}
			if all <= 0. { return mine; }
			let v = ((said / all - 0.25) / 0.25).clamp(0., 1.);
			if v < 1. { Some(v.min(mine.unwrap_or(1.))) } else { mine }
		});
	}
	now.into_iter().map(|v| v.unwrap_or(1.)).collect()
}

/// The lights the disc does not know, with the share of their light that stays: (row, share).
pub fn unknown(level: usize, lights: &[Light]) -> Vec<(usize, f32)> {
	let start = std::time::Instant::now();
	let log = std::env::var("RAC_LAMP_TRUTH").is_ok_and(|v| v.trim() == "1");
	let Some(d) = DISC.lock().ok().and_then(|d| d.iter().find(|d| d.level == level).cloned()) else {
		eprintln!("lamp truth: level {level}: nothing from the disc, all lights stay");
		return Vec::new();
	};
	// Only a light that could be too strong for black ground is looked at.
	let hues: Vec<V3> = lights.iter().map(|l| hue(l.rgb)).collect();
	let sum = together(lights, &hues);
	let mut marks: HashMap<[i32; 3], Vec<[i32; 3]>> = HashMap::new();
	for m in &d.marks { marks.entry(m.map(|v| v.div_euclid(8))).or_default().push(*m); }
	let marked = |l: &Light| {
		let lo = key([0, 1, 2].map(|i| l.at[i] - l.half[i].abs() - MARK_NEAR), MARK);
		let hi = key([0, 1, 2].map(|i| l.at[i] + l.half[i].abs() + MARK_NEAR), MARK);
		let (a, b) = (lo.map(|v| v.div_euclid(8)), hi.map(|v| v.div_euclid(8)));
		(a[0]..=b[0]).any(|x| (a[1]..=b[1]).any(|y| (a[2]..=b[2]).any(|z| marks.get(&[x, y, z]).is_some_and(|m| m.iter().any(|m| (0..3).all(|i| lo[i] <= m[i] && m[i] <= hi[i]))))))
	};
	let weak: Vec<bool> = sum.iter().map(|&s| s <= OVER_PAINT[0] * DARK).collect();
	let shown = |i: usize| cells(&lights[i], BURNT_NEAR, 1.).any(|k| d.burnt.get(&k).is_some_and(|c| c.iter().any(|&h| same(h, hues[i]))));
	let lamp = each(lights.len(), |i| !weak[i] && (marked(&lights[i]) || shown(i)));
	let ask: Vec<usize> = (0..lights.len()).filter(|&i| !weak[i] && !lamp[i]).collect();
	let near: HashSet<[i32; 3]> = ask.iter().flat_map(|&i| cells(&lights[i], ROUND, CELL)).collect();
	let by: HashSet<[i32; 3]> = ask.iter().flat_map(|&i| cells(&lights[i], PAINT_NEAR, PAINT_CELL)).collect();
	let mut paint: HashMap<[i32; 3], Vec<V3>> = HashMap::new();
	for (h, p) in if by.is_empty() { &[][..] } else { &d.paint } {
		if !touches(p, &by, PAINT_CELL) { continue; }
		for w in parts(cut(p, 1., 24)) {
			let k = key(mix(p, w), PAINT_CELL);
			if by.contains(&k) { let c = paint.entry(k).or_default(); if !c.contains(h) { c.push(*h); } }
		}
	}
	let mut ground: HashMap<[i32; 3], Vec<(V3, V3, f32)>> = HashMap::new();
	for f in if near.is_empty() { &[][..] } else { &d.faces } {
		if !touches(&f.at, &near, CELL) { continue; }
		let n = cut(&f.at, 0.6, 24);
		let share = area(&f.at) / (n * n) as f32;
		for w in parts(n) {
			let p = mix(&f.at, w);
			let k = key(p, CELL);
			if near.contains(&k) { ground.entry(k).or_default().push((p, mix(&f.light, w), share)); }
		}
	}
	let seen = each(ask.len(), |n| {
		let i = ask[n];
		let l = &lights[i];
		let (mut close, mut round) = (([0f32; 3], 0f32), ([0f32; 3], 0f32));
		for k in cells(l, ROUND, CELL) {
			for (p, c, a) in ground.get(&k).into_iter().flatten() {
				let r = off(*p, l);
				for (s, far) in [(&mut close, CLOSE), (&mut round, ROUND)] {
					if r < far { s.1 += a; for j in 0..3 { s.0[j] += c[j] * a; } }
				}
			}
		}
		let bright = (round.0[0] + round.0[1] + round.0[2]) / (3. * round.1.max(1e-6));
		let own = own_hue(l.rgb, if close.1 >= 0.5 { close.0 } else { round.0 });
		(close.1, round.1, bright, own, sum[i] / bright.max(DARK))
	});
	// A lamp of the disc says yes, a light with too little ground beside it says nothing.
	let mut say: Vec<Option<f32>> = lamp.iter().map(|&l| l.then_some(1.)).collect();
	for (&i, &(_, round, bright, own, over)) in ask.iter().zip(&seen) {
		if round < 2. { continue; }
		let painted = own <= LEAN && cells(&lights[i], PAINT_NEAR, PAINT_CELL).any(|k| paint.get(&k).is_some_and(|c| c.iter().any(|&h| same(h, hues[i]))));
		let [a, b] = if painted { OVER_PAINT } else { OVER };
		say[i] = Some(if own >= HUE || bright >= BRIGHT { 1. } else { 1. - ((over - a) / (b - a)).clamp(0., 1.) });
	}
	let alone = say.iter().filter(|s| s.is_some_and(|v| v < 1.)).count();
	let whole: Vec<bool> = weak.iter().zip(&lamp).map(|(&w, &l)| w || l).collect();
	let share = agree(lights, &hues, say, &whole);
	if log {
		for (&i, (close, round, bright, own, over)) in ask.iter().zip(&seen) {
			let l = &lights[i];
			eprintln!("lamp truth row: {level} {} at {:.1},{:.1},{:.1} rgb {:.2},{:.2},{:.2} light {:.1} ground {bright:.2} over {close:.1}/{round:.1} m2 hue {own:.2} ratio {over:.1} stays {:.2}",
				l.row, l.at[0], l.at[1], l.at[2], l.rgb[0], l.rgb[1], l.rgb[2], sum[i], share[i]);
		}
	}
	let out: Vec<(usize, f32)> = share.iter().enumerate().filter(|(_, v)| **v < 1.).map(|(i, v)| (lights[i].row, *v)).collect();
	eprintln!("lamp truth: level {level}: {} lights, {} looked at, {alone} the disc does not know, {} with those joined to them, {:.0} ms", lights.len(), ask.len(), out.len(), start.elapsed().as_secs_f64() * 1000.);
	out
}
/// Darker ground than this counts as this.
const DARK: f32 = 0.15;

/// How far the painted light `c` leans to the light's own hue: 0 = not at all, 1 = fully. A white light has none.
fn own_hue(rgb: V3, c: V3) -> f32 {
	let lean = |c: V3| { let m = (c[0] + c[1] + c[2]) / 3.; (c.map(|v| v - m), m) };
	let (h, _) = lean(hue(rgb));
	let (g, m) = lean(c);
	let n = dot(h, h);
	if n > 0.02 { dot(g, h) / (m.max(1e-6) * n) } else { 1. }
}

#[cfg(test)]
mod tests {
	use super::*;
	#[test]
	fn a_painted_ladder_on_dark_ground_gives_no_light() {
		let ground = |light: V3| vec![Face { at: [[-6., -6., 0.], [6., -6., 0.], [0., 9., 0.]], light: [light; 3] }];
		let ladder = || vec![Light { row: 7, at: [0., 0., 0.5], rgb: [1., 0.75, 0.], power: 11., half: [0., 0., 1.], width: 0.5 }];
		hand(901, &[], ground([0.19, 0.27, 0.19]), &[]);
		assert_eq!(unknown(901, &ladder()), vec![(7, 0.)]);
		hand(901, &[], ground([0.3, 0.2, 0.05]), &[]);
		assert!(unknown(901, &ladder()).is_empty());
	}
}
