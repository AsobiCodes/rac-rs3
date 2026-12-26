//! [PC] Build 17 S (world shadows, R&C3): the sun each level's baked (painted) terrain colours were lit from. Port of R&C2's
//! `rac2/sun_fit.rs` (build 86 E) to R&C3's levels (the R&C2 family layout: `rc3::level::load_level_image` + `World::from_level`).
//! Nothing here is drawn; the table it led to is `planet_sun.rs`.
//!
//! Method (as R&C2): the level's terrain vertices (luma of the disc's own baked colour, the level lights switched off), per
//! candidate direction d (elevations 15..75, 24 azimuths) and its mirror m (same elevation, azimuth + 180):
//! - shadow asymmetry: the points the world (terrain, ties, shrubs, texel alpha cut 127) blocks towards d but not towards m
//!   against the points blocked towards m but not d. Overhead cover blocks both or neither and cancels; a painted sun from d
//!   leaves the first set darker: asym = (open - blocked) / open, Welch t.
//! - Lambert correlation (ground points, normal up >= 0.5): corr(luma, lit(d) - lit(m)), lit = max(n . d, 0) x unblocked.
//!   Antisymmetric again, so the even part of the painting (sky light, up-facing brighter) cancels.
//! A painted sun shows as one azimuth where both are clearly positive (and the mirror clearly negative); no such azimuth = the
//! level paints no sun. `verdict` holds the rule (the constants are R&C2's, unit-tested below).

use rac_formats::level::Texture;
use rac_formats::mesh::Mesh;
use std::collections::HashMap;
use std::fmt::Write as _;

/// Distance along `d` from `o` to triangle `abc` (Moller-Trumbore, both faces), None without a hit in front.
fn hit(o: [f32; 3], d: [f32; 3], a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> Option<(f32, f32, f32)> {
	let sub = |x: [f32; 3], y: [f32; 3]| [x[0] - y[0], x[1] - y[1], x[2] - y[2]];
	let cross = |x: [f32; 3], y: [f32; 3]| [x[1] * y[2] - x[2] * y[1], x[2] * y[0] - x[0] * y[2], x[0] * y[1] - x[1] * y[0]];
	let dot = |x: [f32; 3], y: [f32; 3]| x[0] * y[0] + x[1] * y[1] + x[2] * y[2];
	let (e1, e2) = (sub(b, a), sub(c, a));
	let p = cross(d, e2);
	let det = dot(e1, p);
	if det.abs() < 1e-9 {
		return None;
	}
	let t = sub(o, a);
	let u = dot(t, p) / det;
	let q = cross(t, e1);
	let v = dot(d, q) / det;
	let s = dot(e2, q) / det;
	(u >= 0.0 && v >= 0.0 && u + v <= 1.0 && s > 0.05).then_some((s, u, v))
}

/// One caster triangle: corners, uvs (None: opaque), texture word.
#[derive(Clone, Copy)]
struct Tri {
	p: [[f32; 3]; 3],
	uv: Option<[[f32; 2]; 3]>,
	tex: u32,
}

/// Up to 32 consecutive triangles of one mesh and their bounding sphere.
struct Chunk {
	s: [f32; 4],
	tris: std::ops::Range<usize>,
}

/// The casters of a level in chunks, binned in a 2D grid of `CELL` m by their sphere's footprint.
struct Scene<'a> {
	tris: Vec<Tri>,
	chunks: Vec<Chunk>,
	grid: HashMap<(i32, i32), Vec<u32>>,
	tex: &'a HashMap<u32, Texture>,
}

const CELL: f32 = 8.0;
/// How far a caster may stand from the ground point (m).
const REACH: f32 = 100.0;
/// Texel alpha a blocker keeps (the tie cut, 64/128).
const CUT: u8 = 127;

impl<'a> Scene<'a> {
	fn new(meshes: &[&Mesh], tex: &'a HashMap<u32, Texture>) -> Self {
		let mut s = Scene { tris: Vec::new(), chunks: Vec::new(), grid: HashMap::new(), tex };
		for m in meshes {
			let has_uv = m.uvs.len() == m.positions.len();
			for group in m.faces.chunks(32) {
				let start = s.tris.len();
				let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
				for (t, f) in group {
					let p = f.map(|k| m.positions[k as usize]);
					for v in &p {
						for k in 0..3 {
							lo[k] = lo[k].min(v[k]);
							hi[k] = hi[k].max(v[k]);
						}
					}
					s.tris.push(Tri { p, uv: has_uv.then(|| f.map(|k| m.uvs[k as usize])), tex: *t });
				}
				let c = [0, 1, 2].map(|k| (lo[k] + hi[k]) * 0.5);
				let r = ((hi[0] - lo[0]).powi(2) + (hi[1] - lo[1]).powi(2) + (hi[2] - lo[2]).powi(2)).sqrt() * 0.5;
				if !(r.is_finite() && c.iter().all(|x| x.is_finite())) || r > 1500.0 {
					s.tris.truncate(start);
					continue;
				}
				let id = s.chunks.len() as u32;
				s.chunks.push(Chunk { s: [c[0], c[1], c[2], r], tris: start..s.tris.len() });
				let cell = |x: f32| (x / CELL).floor() as i32;
				for gx in cell(c[0] - r)..=cell(c[0] + r) {
					for gy in cell(c[1] - r)..=cell(c[1] + r) {
						s.grid.entry((gx, gy)).or_default().push(id);
					}
				}
			}
		}
		s
	}

	/// Whether a texel that survives the cut sits at barycentric (u, v) of `t`.
	fn opaque(&self, t: &Tri, u: f32, v: f32) -> bool {
		let (Some(x), Some([a, b, c])) = (self.tex.get(&t.tex), t.uv) else { return true };
		let w = 1.0 - u - v;
		let uv = [a[0] * w + b[0] * u + c[0] * v, a[1] * w + b[1] * u + c[1] * v];
		let px = (uv[0].rem_euclid(1.0) * x.w as f32) as usize % x.w.max(1);
		let py = (uv[1].rem_euclid(1.0) * x.h as f32) as usize % x.h.max(1);
		x.rgba.get(py * x.w + px).map_or(true, |p| p[3] >= CUT)
	}

	/// Any caster within `REACH` along unit `d` from `o` (`stamp` / `mark`: each chunk tested once per ray).
	fn blocked(&self, o: [f32; 3], d: [f32; 3], stamp: &mut [u32], mark: u32) -> bool {
		let h = (d[0] * d[0] + d[1] * d[1]).sqrt();
		let n = ((REACH * h) / (CELL * 0.25)).ceil() as usize;
		let mut last = (i32::MIN, i32::MIN);
		for i in 0..=n {
			let t = if n == 0 { 0.0 } else { REACH * i as f32 / n as f32 };
			let cell = (((o[0] + d[0] * t) / CELL).floor() as i32, ((o[1] + d[1] * t) / CELL).floor() as i32);
			if cell == last {
				continue;
			}
			last = cell;
			let Some(ids) = self.grid.get(&cell) else { continue };
			for &id in ids {
				if stamp[id as usize] == mark {
					continue;
				}
				stamp[id as usize] = mark;
				let c = &self.chunks[id as usize];
				let v = [c.s[0] - o[0], c.s[1] - o[1], c.s[2] - o[2]];
				let tc = v[0] * d[0] + v[1] * d[1] + v[2] * d[2];
				if tc < -c.s[3] || tc > REACH + c.s[3] || v[0] * v[0] + v[1] * v[1] + v[2] * v[2] - tc * tc > c.s[3] * c.s[3] {
					continue;
				}
				for tri in &self.tris[c.tris.clone()] {
					if let Some((s, u, w)) = hit(o, d, tri.p[0], tri.p[1], tri.p[2]) {
						if s <= REACH && self.opaque(tri, u, w) {
							return true;
						}
					}
				}
			}
		}
		false
	}
}

/// Unit vector towards elevation `el`, azimuth `az` (degrees; azimuth from +x towards +y).
pub(crate) fn dir_of(el: f32, az: f32) -> [f32; 3] {
	let (e, a) = (el.to_radians(), az.to_radians());
	[e.cos() * a.cos(), e.cos() * a.sin(), e.sin()]
}

/// (elevation, azimuth) in degrees of a direction.
fn angles(d: [f32; 3]) -> (f32, f32) {
	let n = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-9);
	((d[2] / n).clamp(-1.0, 1.0).asin().to_degrees(), d[1].atan2(d[0]).to_degrees().rem_euclid(360.0))
}

/// A ground sample: offset position, normal (faces turned up), baked luma (0x80 = 1).
struct Pt {
	p: [f32; 3],
	n: [f32; 3],
	y: f32,
}

/// The level's terrain vertices with a baked colour, at most `max` of them (every k-th), normals from their faces (each face turned
/// to face up first: the strips' winding is not known).
fn samples(terrain: &[Mesh], max: usize) -> Vec<Pt> {
	let mut out = Vec::new();
	for m in terrain.iter().filter(|m| m.colours.len() == m.positions.len()) {
		let mut nrm = vec![[0.0f32; 3]; m.positions.len()];
		for (_, f) in &m.faces {
			let [a, b, c] = f.map(|k| m.positions[k as usize]);
			let (e1, e2) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]);
			let mut n = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]];
			if n[2] < 0.0 {
				n = n.map(|x| -x);
			}
			for k in f {
				for j in 0..3 {
					nrm[*k as usize][j] += n[j];
				}
			}
		}
		for (k, (p, c)) in m.positions.iter().zip(&m.colours).enumerate() {
			let l = (nrm[k][0] * nrm[k][0] + nrm[k][1] * nrm[k][1] + nrm[k][2] * nrm[k][2]).sqrt();
			let n = if l > 1e-9 { nrm[k].map(|x| x / l) } else { [0.0, 0.0, 1.0] };
			let y = (0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]) / 128.0;
			out.push(Pt { p: [p[0] + n[0] * 0.2, p[1] + n[1] * 0.2, p[2] + n[2] * 0.2 + 0.25], n, y });
		}
	}
	let stride = (out.len() / max.max(1)).max(1);
	out.into_iter().step_by(stride).collect()
}

/// Per point, per direction of `dirs`: blocked (one bool per direction, point-major).
fn visibility(scene: &Scene, pts: &[Pt], dirs: &[[f32; 3]]) -> Vec<bool> {
	let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(12);
	let per = pts.len().div_ceil(threads).max(1);
	let mut out = vec![false; pts.len() * dirs.len()];
	std::thread::scope(|sc| {
		for (pc, oc) in pts.chunks(per).zip(out.chunks_mut(per * dirs.len())) {
			sc.spawn(move || {
				let mut stamp = vec![0u32; scene.chunks.len()];
				let mut mark = 0u32;
				for (i, p) in pc.iter().enumerate() {
					for (k, d) in dirs.iter().enumerate() {
						mark += 1;
						oc[i * dirs.len() + k] = scene.blocked(p.p, *d, &mut stamp, mark);
					}
				}
			});
		}
	});
	out
}

/// The two antisymmetric scores of direction index `a` against `b` (its mirror): (shadow asym, Welch t, n blocked-a-only,
/// n blocked-b-only, Lambert corr).
fn score(pts: &[Pt], vis: &[bool], nd: usize, dirs: &[[f32; 3]], a: usize, b: usize) -> (f32, f32, usize, usize, f32) {
	let (mut s1, mut q1, mut n1, mut s2, mut q2, mut n2) = (0.0f64, 0.0f64, 0usize, 0.0f64, 0.0f64, 0usize);
	let (mut sx, mut sy, mut sxx, mut syy, mut sxy, mut ng) = (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64, 0usize);
	for (i, p) in pts.iter().enumerate() {
		let (ba, bb) = (vis[i * nd + a], vis[i * nd + b]);
		let y = p.y as f64;
		if ba && !bb {
			s1 += y;
			q1 += y * y;
			n1 += 1;
		} else if bb && !ba {
			s2 += y;
			q2 += y * y;
			n2 += 1;
		}
		if p.n[2] >= 0.5 {
			let lit = |k: usize, blk: bool| if blk { 0.0 } else { (p.n[0] * dirs[k][0] + p.n[1] * dirs[k][1] + p.n[2] * dirs[k][2]).max(0.0) as f64 };
			let x = lit(a, ba) - lit(b, bb);
			sx += x;
			sy += y;
			sxx += x * x;
			syy += y * y;
			sxy += x * y;
			ng += 1;
		}
	}
	let stats = |s: f64, q: f64, n: usize| {
		let m = s / n.max(1) as f64;
		(m, (q / n.max(1) as f64 - m * m).max(0.0))
	};
	let ((m1, v1), (m2, v2)) = (stats(s1, q1, n1), stats(s2, q2, n2));
	let ok = n1 >= 20 && n2 >= 20;
	let asym = if ok { ((m2 - m1) / m2.max(1e-3)) as f32 } else { 0.0 };
	let t = if ok { ((m2 - m1) / (v1 / n1 as f64 + v2 / n2 as f64).sqrt().max(1e-9)) as f32 } else { 0.0 };
	let g = ng.max(1) as f64;
	let cov = sxy / g - (sx / g) * (sy / g);
	let vx = sxx / g - (sx / g).powi(2);
	let vy = syy / g - (sy / g).powi(2);
	let corr = if ng >= 50 && vx > 1e-12 && vy > 1e-12 { (cov / (vx * vy).sqrt()) as f32 } else { 0.0 };
	(asym, t, n1, n2, corr)
}

/// First harmonic of a curve over equally spaced azimuths: (azimuth of its peak, amplitude, share of the curve's power it holds;
/// 1 = one clean direction, near 0 = noise or several directions).
pub(crate) fn harmonic(v: &[f32]) -> (f32, f32, f32) {
	let n = v.len().max(1) as f32;
	let (mut a, mut b, mut p) = (0.0f32, 0.0f32, 0.0f32);
	for (k, x) in v.iter().enumerate() {
		let az = (k as f32 * 360.0 / n).to_radians();
		a += x * az.cos();
		b += x * az.sin();
		p += x * x;
	}
	let amp = 2.0 * (a * a + b * b).sqrt() / n;
	let share = if p > 1e-12 { amp * amp * n * 0.5 / p } else { 0.0 };
	(b.atan2(a).to_degrees().rem_euclid(360.0), amp, share)
}

/// The rule a painted sun must pass (R&C2's, planet_sun.rs): at an elevation >= `MIN_EL` the shadow test's curve peaks at
/// t >= `MIN_T`, both curves (t and corr) are one clean direction (first harmonic >= `MIN_SHARE` of their power), the Lambert
/// curve's swing is >= `MIN_CORR`, the two directions lie within `MAX_APART` degrees, and the ground the direction blocks is painted
/// at least `MIN_DARKER` darker than the open ground (the slab check, R&C2 wave 2A).
pub(crate) const MIN_EL: f32 = 35.0;
pub(crate) const MIN_T: f32 = 6.0;
pub(crate) const MIN_SHARE: f32 = 0.7;
pub(crate) const MIN_CORR: f32 = 0.06;
pub(crate) const MAX_APART: f32 = 30.0;
pub(crate) const MIN_DARKER: f32 = 0.10;

/// One elevation's fit: both curves' harmonics, the t curve's peak, the slab check's lumas.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ElFit {
	pub el: f32,
	pub az_t: f32,
	pub amp_t: f32,
	pub share_t: f32,
	pub peak_t: f32,
	pub az_c: f32,
	pub amp_c: f32,
	pub share_c: f32,
	pub luma_blocked: f32,
	pub luma_open: f32,
}

/// Whether one elevation's fit passes the rule.
pub(crate) fn passes(f: &ElFit) -> bool {
	f.el >= MIN_EL && f.peak_t >= MIN_T && f.share_t >= MIN_SHARE && f.share_c >= MIN_SHARE && f.amp_c >= MIN_CORR && apart(f.az_t, f.az_c) <= MAX_APART && f.luma_blocked <= f.luma_open * (1.0 - MIN_DARKER)
}

/// The painted sun of a level from its per-elevation fits: the passing elevation with the strongest shadow curve, as
/// (elevation, azimuth = the circular mean of the two curves' azimuths); None = no painted sun.
pub(crate) fn verdict(fits: &[ElFit]) -> Option<(f32, f32)> {
	fits.iter().filter(|f| passes(f)).max_by(|a, b| a.amp_t.total_cmp(&b.amp_t)).map(|f| (f.el, mid_az(f.az_t, f.az_c)))
}

/// The circular mean of two azimuths (degrees, 0..360).
pub(crate) fn mid_az(a: f32, b: f32) -> f32 {
	let (x, y) = (a.to_radians().cos() + b.to_radians().cos(), a.to_radians().sin() + b.to_radians().sin());
	y.atan2(x).to_degrees().rem_euclid(360.0)
}

/// The slab check of direction index `k`: (share of the points it blocks, their mean luma, the open points' mean luma).
fn slab(pts: &[Pt], vis: &[bool], nd: usize, k: usize) -> (f32, f32, f32) {
	let (mut sb, mut nb, mut so, mut no) = (0.0f64, 0usize, 0.0f64, 0usize);
	for (i, p) in pts.iter().enumerate() {
		if vis[i * nd + k] {
			sb += p.y as f64;
			nb += 1;
		} else {
			so += p.y as f64;
			no += 1;
		}
	}
	(nb as f32 / pts.len().max(1) as f32, (sb / nb.max(1) as f64) as f32, (so / no.max(1) as f64) as f32)
}

pub(crate) fn apart(a: f32, b: f32) -> f32 {
	let d = (a - b).rem_euclid(360.0);
	d.min(360.0 - d)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn harmonic_finds_one_direction() {
		let v: Vec<f32> = (0..24).map(|k| 3.0 * ((k as f32 * 15.0 - 90.0).to_radians()).cos()).collect();
		let (az, amp, share) = harmonic(&v);
		assert!((az - 90.0).abs() < 0.01 && (amp - 3.0).abs() < 0.01 && (share - 1.0).abs() < 0.01, "{az} {amp} {share}");
		assert!((apart(350.0, 10.0) - 20.0).abs() < 1e-4 && (apart(90.0, 270.0) - 180.0).abs() < 1e-4);
		assert!(mid_az(350.0, 10.0) < 0.01 || mid_az(350.0, 10.0) > 359.99);
		assert!((mid_az(80.0, 100.0) - 90.0).abs() < 1e-3);
	}

	#[test]
	fn noise_has_no_clean_direction() {
		let v: Vec<f32> = (0..24).map(|k| if k % 2 == 0 { 1.0 } else { -1.0 }).collect();
		assert!(harmonic(&v).2 < 0.05);
	}

	/// The rule: each condition on its own drops a fit; the verdict picks the strongest passing elevation.
	#[test]
	fn the_rule_needs_every_condition() {
		let good = ElFit { el: 45.0, az_t: 100.0, amp_t: 10.0, share_t: 0.9, peak_t: 12.0, az_c: 120.0, amp_c: 0.1, share_c: 0.9, luma_blocked: 0.4, luma_open: 0.6 };
		assert!(passes(&good));
		for bad in [ElFit { el: 25.0, ..good }, ElFit { peak_t: 5.0, ..good }, ElFit { share_t: 0.6, ..good }, ElFit { share_c: 0.6, ..good }, ElFit { amp_c: 0.05, ..good }, ElFit { az_c: 140.0, ..good }, ElFit { luma_blocked: 0.58, ..good }] {
			assert!(!passes(&bad), "{bad:?}");
		}
		let strong = ElFit { el: 55.0, amp_t: 14.0, ..good };
		let v = verdict(&[good, strong, ElFit { el: 25.0, amp_t: 30.0, ..good }]).unwrap();
		assert_eq!(v.0, 55.0);
		assert!((v.1 - 110.0).abs() < 1e-3);
		assert!(verdict(&[ElFit { peak_t: 1.0, ..good }]).is_none());
	}

	/// A synthetic level painted from one sun: a flat ground with a wall; the ground the wall hides from the sun is painted dark.
	/// The fit must find the sun's azimuth.
	#[test]
	fn a_painted_wall_shadow_is_found() {
		let sun = dir_of(45.0, 90.0);
		// The ground: a grid of 1 m quads over 60 x 60 m; walls: 12 blocks 2 m wide, 6 m high, spaced over the ground.
		let mut ground = empty();
		let n = 60;
		let walls: Vec<([f32; 2], [f32; 2])> = (0..12).map(|k| ([(k % 4) as f32 * 14.0 + 4.0, (k / 4) as f32 * 18.0 + 6.0], [2.0, 2.0])).collect();
		let mut wall_mesh = empty();
		for (o, s) in &walls {
			let base = wall_mesh.positions.len() as u32;
			for z in [0.0, 6.0] {
				for (dx, dy) in [(0.0, 0.0), (s[0], 0.0), (s[0], s[1]), (0.0, s[1])] {
					wall_mesh.positions.push([o[0] + dx, o[1] + dy, z]);
				}
			}
			for (a, b) in [(0u32, 1u32), (1, 2), (2, 3), (3, 0)] {
				wall_mesh.faces.push((0, [base + a, base + b, base + 4 + b]));
				wall_mesh.faces.push((0, [base + a, base + 4 + b, base + 4 + a]));
			}
			wall_mesh.faces.push((0, [base + 4, base + 5, base + 6]));
			wall_mesh.faces.push((0, [base + 4, base + 6, base + 7]));
		}
		let tex = HashMap::new();
		let scene = Scene::new(&[&wall_mesh], &tex);
		let mut stamp = vec![0u32; scene.chunks.len()];
		for y in 0..=n {
			for x in 0..=n {
				let p = [x as f32, y as f32, 0.0];
				let lit = !scene.blocked([p[0], p[1], 0.45], sun, &mut stamp, (y * (n + 1) + x + 1) as u32);
				let l = if lit { 110.0 } else { 50.0 } + ((x * 7 + y * 13) % 21) as f32 - 10.0; // a painting is never flat: noise keeps the t curve finite
				ground.positions.push(p);
				ground.colours.push([l, l, l, 128.0]);
			}
		}
		for y in 0..n {
			for x in 0..n {
				let i = (y * (n + 1) + x) as u32;
				let j = i + n as u32 + 1;
				ground.faces.push((0, [i, i + 1, j + 1]));
				ground.faces.push((0, [i, j + 1, j]));
			}
		}
		let fits = fit_level(&[&ground, &wall_mesh], &ground_slice(&ground), &tex, &[45.0], 24).0;
		// A hard-edged synthetic painting gives a peaked t curve (its first harmonic holds ~0.4 of the power), so the full rule is not
		// asked here; the pipeline must find the direction in both curves, a strong t peak and the slab contrast.
		let f = fits[0];
		assert!(apart(f.az_t, 90.0) <= 20.0 && apart(f.az_c, 90.0) <= 20.0, "{f:?}");
		assert!(f.peak_t >= MIN_T && f.share_c >= MIN_SHARE && f.amp_c >= MIN_CORR && f.luma_blocked < f.luma_open * 0.9, "{f:?}");
	}

	fn empty() -> Mesh {
		Mesh { name: String::new(), positions: Vec::new(), uvs: Vec::new(), faces: Vec::new(), colours: Vec::new(), lit: None, strip_phase: Vec::new(), normals: Vec::new() }
	}

	fn ground_slice(m: &Mesh) -> Vec<Mesh> {
		vec![m.clone()]
	}
}

/// The fit of one level: per elevation of `els` the harmonics of both curves over `azs` azimuths, the t curve's peak and the slab
/// check of the t curve's azimuth; plus a text report. `casters`: terrain, ties, shrubs; `terrain`: the painted terrain.
pub(crate) fn fit_level(casters: &[&Mesh], terrain: &[Mesh], tex: &HashMap<u32, Texture>, els: &[f32], azs: usize) -> (Vec<ElFit>, String) {
	let scene = Scene::new(casters, tex);
	let pts = samples(terrain, 4000);
	let mut dirs: Vec<[f32; 3]> = Vec::new();
	for &el in els {
		for k in 0..azs {
			dirs.push(dir_of(el, k as f32 * 360.0 / azs as f32));
		}
	}
	let up = dirs.len();
	dirs.push([0.0, 0.0, 1.0]);
	let vis = visibility(&scene, &pts, &dirs);
	let nd = dirs.len();
	let mut out = String::new();
	let mean_y = pts.iter().map(|p| p.y).sum::<f32>() / pts.len().max(1) as f32;
	let (roofed, yr, yu) = slab(&pts, &vis, nd, up);
	let _ = writeln!(out, "  {} points (mean luma {mean_y:.3}), {} chunks; blocked straight up {roofed:.2} (luma roofed {yr:.3}, open {yu:.3})", pts.len(), scene.chunks.len());
	let mut fits = Vec::new();
	for (e, &el) in els.iter().enumerate() {
		let mut ts = Vec::with_capacity(azs);
		let mut cs = Vec::with_capacity(azs);
		for k in 0..azs {
			let (a, b) = (e * azs + k, e * azs + (k + azs / 2) % azs);
			let (_, t, _, _, corr) = score(&pts, &vis, nd, &dirs, a, b);
			ts.push(t);
			cs.push(corr);
		}
		let (az_t, amp_t, share_t) = harmonic(&ts);
		let (az_c, amp_c, share_c) = harmonic(&cs);
		let peak_t = ts.iter().copied().fold(f32::MIN, f32::max);
		let (sb, yb, yo) = slab(&pts, &vis, nd, e * azs + (az_t / (360.0 / azs as f32)).round() as usize % azs);
		let f = ElFit { el, az_t, amp_t, share_t, peak_t, az_c, amp_c, share_c, luma_blocked: yb, luma_open: yo };
		let curve: Vec<String> = ts.iter().zip(&cs).enumerate().map(|(k, (t, c))| format!("{:.0}:{t:+.0}/{c:+.2}", k as f32 * 360.0 / azs as f32)).collect();
		let _ = writeln!(out, "  fit el {el:2.0}: t az {az_t:3.0} amp {amp_t:4.1} share {share_t:.2} peak {peak_t:+5.1} | corr az {az_c:3.0} amp {amp_c:.3} share {share_c:.2} | apart {:3.0} | slab {sb:.2} blocked luma {yb:.3} open {yo:.3}{}", apart(az_t, az_c), if passes(&f) { "  PASS" } else { "" });
		let _ = writeln!(out, "    curve (az:t/corr) {}", curve.join(" "));
		fits.push(f);
	}
	(fits, out)
}

/// The key light of a level's light 0 as the engine's sun reads it (sunshadow.rs `key_light`): (elevation, azimuth) of the
/// direction towards the brighter half, and its luma.
fn key_light(lights: &[rac_formats::gameplay::DirLight]) -> Option<(f32, f32, f32)> {
	let luma = |c: [f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
	let li = lights.first()?;
	let k = (0..2).filter(|&k| li.dir[k].iter().map(|x| x * x).sum::<f32>() > 1e-6).max_by(|&a, &b| luma(li.colour[a]).total_cmp(&luma(li.colour[b])))?;
	let (el, az) = angles(li.dir[k].map(|x| -x));
	Some((el, az, luma(li.colour[k])))
}

#[test]
#[ignore = "reads the R&C3 disc (RC3_ISO); writes b17/S/sun_fit.txt; RC3_FIT_LEVELS = a comma list (default 0..40)"]
fn painted_sun_fit() {
	let iso = std::env::var("RC3_ISO").expect("RC3_ISO");
	let only: Option<Vec<usize>> = std::env::var("RC3_FIT_LEVELS").ok().map(|s| s.split(',').filter_map(|x| x.trim().parse().ok()).collect());
	let which = std::env::var("RC3_FIT_CASTERS").unwrap_or_else(|_| "tis".into());
	const ELS: [f32; 7] = [15.0, 25.0, 35.0, 45.0, 55.0, 65.0, 75.0];
	let mut out = String::from("# build 17 S: R&C3 painted sun fit per level (sun_fit.rs). t = shadow asymmetry Welch t, corr = Lambert correlation; az from +x to +y\n");
	let mut summary = String::from("\n# summary: level, points source, key light (el az luma), verdict\n");
	for level in 0..41usize {
		if only.as_ref().is_some_and(|o| !o.contains(&level)) {
			continue;
		}
		let Ok((l, _raw)) = rac_formats::rc3::level::load_level_image(&iso, level) else { continue };
		let Ok(w) = crate::world::World::from_level(&l, None) else { continue };
		let lights = rac_formats::rc2::gameplay::lights(&l.gameplay).unwrap_or_default();
		// The disc's own vertex colours (the painting), not the terrain with the level lights' Lambert on top (as R&C2).
		let dark = vec![rac_formats::gameplay::DirLight { colour: [[0.0; 3]; 2], dir: [[0.0, 0.0, -1.0]; 2], wrap: [0.0; 2] }; 256];
		let unlit = l.terrain_block().ok().and_then(|b| rac_formats::terrain::terrain_lit(b, 0, Some(&dark)).ok()).filter(|u| u.len() == w.terrain.len());
		let src = if unlit.is_some() { "disc colours" } else { "LIT colours" };
		// RC3_FIT_CASTERS: which casters block (t terrain, i ties, s shrubs; default all), to find what covers the ground overhead.
		let mut meshes: Vec<&Mesh> = Vec::new();
		if which.contains('t') {
			meshes.extend(w.terrain.iter());
		}
		if which.contains('i') {
			meshes.extend(w.ties.iter().map(|t| &t.lods[0]));
		}
		if which.contains('s') {
			meshes.extend(w.shrubs.iter().map(|s| &s.mesh));
		}
		// Every caster whose bounding sphere spans more than 300 m (a dome / shell over the level) is named in the report.
		for (k, t) in w.ties.iter().enumerate().filter(|(_, t)| t.cull.radius > 150.0) {
			let _ = writeln!(out, "  big tie {k}: radius {:.0} centre {:?}", t.cull.radius, t.cull.centre);
		}
		let t0 = std::time::Instant::now();
		let (fits, text) = fit_level(&meshes, unlit.as_deref().unwrap_or(&w.terrain), &w.textures, &ELS, 24);
		let key = key_light(&lights);
		let ks = key.map_or("none".to_string(), |(e, a, y)| format!("el {e:.0} az {a:.0} luma {y:.2}"));
		let v = verdict(&fits);
		let vs = v.map_or("none".to_string(), |(e, a)| format!("SUN el {e:.0} az {a:.0}"));
		let _ = writeln!(out, "\nlevel {level}: {} terrain meshes, {} ties, {} shrubs, sky {} ({src}), key light {ks}, {:.1} s", w.terrain.len(), w.ties.len(), w.shrubs.len(), w.sky.is_some(), t0.elapsed().as_secs_f32());
		out += &text;
		let _ = writeln!(out, "  verdict {vs}");
		let _ = writeln!(summary, "{level}\t{src}\tkey {ks}\t{vs}");
		eprintln!("level {level}: {vs} (key {ks})");
	}
	out += &summary;
	let dir = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../b17/S"));
	std::fs::create_dir_all(&dir).unwrap();
	let name = if only.is_some() { format!("sun_fit_some_{which}.txt") } else { "sun_fit.txt".to_string() };
	std::fs::write(dir.join(name), &out).unwrap();
}
