//! Match world-space triangles across consecutive fields. Callers own the
//! history and the display clock, including whether extrapolation is allowed.
use super::WorldTri;
use std::collections::HashMap;

/// Maximum change in a corner position per field, in metres.
const SNAP: f32 = 2.0;
const NEAREST: f32 = 1.25;
const SLACK: f32 = 0.05;

/// The source of a layer determines whether UV animation is meaningful.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Selection {
	/// Match all layers including moving geometry with scrolling texture coordinates.
	AllLayers,
	/// Only transparent effects and additive glows with stable UVs. Keep program
	/// effects and other glows separate even if they reuse the same texture.
	Effects,
	/// Also interpolate alpha-blended surfaces such as glass. Require
	/// stable UVs and keep depth-writing and replacement passes separate.
	Translucent,
}

impl Selection {
	fn accepts(self, t: &WorldTri) -> bool {
		self == Self::AllLayers || (!t.replace && !t.zwrite && (self == Self::Translucent || t.effect || t.additive))
	}
}

/// Blend matched corners at the caller's display time. Some callers deliberately
/// extrapolate beyond 1.0 to account for a one-field delay in their overlay.
#[inline]
pub fn interpolate(a: &[[f32; 3]; 3], b: &[[f32; 3]; 3], t: f32) -> [[f32; 3]; 3] {
	std::array::from_fn(|c| std::array::from_fn(|k| a[c][k] + (b[c][k] - a[c][k]) * t))
}

/// Each of `b`'s triangles' partner in `a`: in its group (texture, blend, depth test) the triangle of rank r in `b` is paired with
/// rank r - k in the previous field. Try both end and front insertions and keep the shift with more matches.
pub fn pairs(a: &[WorldTri], b: &[WorldTri], selection: Selection) -> Vec<Option<usize>> {
	type Group = (u64, bool, bool, bool, bool);
	let group = |t: &WorldTri| (t.id, t.additive, t.depth, t.replace, selection != Selection::AllLayers && t.effect);
	let mut older: HashMap<Group, Vec<usize>> = HashMap::new();
	a.iter()
		.enumerate()
		.filter(|(_, t)| selection.accepts(t))
		.for_each(|(i, t)| older.entry(group(t)).or_default().push(i));
	let mut newer: HashMap<Group, Vec<usize>> = HashMap::new();
	b.iter()
		.enumerate()
		.filter(|(_, t)| selection.accepts(t))
		.for_each(|(i, t)| newer.entry(group(t)).or_default().push(i));
	let mut out = vec![None; b.len()];
	for (g, idx) in &newer {
		let Some(o) = older.get(g) else { continue };
		Work::default().choose::<false>(a, b, selection, o, idx, &mut out);
	}
	out
}

#[path = "matcher.rs"]
mod matcher;
pub use matcher::Matcher;

#[derive(Default)]
struct Work {
	olds: Vec<[f32; 3]>,
	chosen: Vec<Option<usize>>,
	other: Vec<Option<usize>>,
}

impl Work {
	fn choose<const FAST: bool>(&mut self, a: &[WorldTri], b: &[WorldTri], selection: Selection, o: &[usize], idx: &[usize], out: &mut [Option<usize>]) {
		self.decide::<FAST, false>(a, b, selection, o, idx);
		self.publish(idx, out);
	}

	fn publish(&self, idx: &[usize], out: &mut [Option<usize>]) {
		for (&i, &partner) in idx.iter().zip(&self.chosen) { out[i] = partner; }
	}

	// All rank and strip decisions stay within this texture/blend group.
	fn decide<const FAST: bool, const SPLIT: bool>(&mut self, a: &[WorldTri], b: &[WorldTri], selection: Selection, o: &[usize], idx: &[usize]) {
		let Self { olds, chosen, other } = self;
		// In an unchanged group all zero-shift distances are exactly zero
		// and every shared edge has the same two old endpoints. Bound the
		// coordinates so even the three-term centre sum cannot overflow.
		if SPLIT && o.len() == idx.len() && o.iter().zip(idx).all(|(&i, &j)| {
			let (p, q) = (&a[i], &b[j]);
			p.pos == q.pos && (selection == Selection::AllLayers || p.uv == q.uv)
				&& p.pos.as_flattened().iter().all(|v| v.abs() <= f32::MAX / 4.)
		}) {
			chosen.clear();
			chosen.extend(o.iter().copied().map(Some));
			return;
		}
		let centre = |t: &WorldTri| -> [f32; 3] { std::array::from_fn(|k| (t.pos[0][k] + t.pos[1][k] + t.pos[2][k]) / 3.0) };
		let dist = |p: [f32; 3], q: [f32; 3]| (0..3).map(|k| (p[k] - q[k]).powi(2)).sum::<f32>().sqrt();
		olds.clear();
		olds.extend(o.iter().map(|&i| centre(&a[i])));
		let olds = olds.as_slice();
		// Avoid scanning all of a dense particle burst for each new triangle.
		// Dense groups can split ranks. The only shared initialization
		// is a serial, immutable sort with no worker-pool dependencies.
		let sorted = std::sync::OnceLock::new();
		let by_x = || sorted.get_or_init(|| ByX::new(olds));
		if !FAST { by_x(); }
		// Ignore adjacent halves of a quad. A falling streak's other half
		// can lie closer to this triangle than its actual partner does.
		let ok = |r: usize, j: usize| {
			let (t, p) = (&b[idx[r]], &a[o[j]]);
			if (selection != Selection::AllLayers && t.uv != p.uv) || !(0..3).all(|c| dist(t.pos[c], p.pos[c]) <= SNAP) {
				return false;
			}
			let ct = centre(t);
			let dj = dist(ct, olds[j]);
			// A centre within the slack has pass_floor == 0. No distance
			// can be strictly smaller. Static groups never need a sort.
			if FAST && dj <= SLACK { return true; }
			// [b50 V1] Only whether `dj` passes is asked, so the search stops at the first nearest that already passes.
			let elig = |s: usize| o[s] == o[j] || !shares(&a[o[s]], p); // [b49 U3]
			if !dj.is_finite() {
				return dj <= by_x().nearest(ct, f32::MAX, elig) * NEAREST + SLACK;
			}
			// [b51 G4] It passes unless an eligible point is nearer than the floor (`any_closer`: stops at the first one).
			!by_x().any_closer(ct, pass_floor(dj), elig)
		};
		// [b50 V1] The partners of each rank are made once per shift (they were made 2 - 3 times: count(front), count(0), the pairing).
		let partner = |k: isize, r: usize| usize::try_from(r as isize - k).ok().filter(|&j| j < o.len() && ok(r, j));
		let part = |k: isize, dst: &mut Vec<Option<usize>>| {
			if SPLIT && idx.len() >= 512 {
				use rayon::prelude::*;
				(0..idx.len()).into_par_iter().with_min_len(128)
					.map(|r| partner(k, r)).collect_into_vec(dst);
			} else {
				dst.clear();
				dst.extend((0..idx.len()).map(|r| partner(k, r)));
			}
			dst.iter().flatten().count()
		};
		let front = idx.len() as isize - o.len() as isize;
		let n = part(0, chosen);
		// Either shift can match at most the shorter list. Ties keep zero.
		let limit = if FAST { idx.len().min(o.len()) } else { idx.len() };
		if front != 0 && n < limit && part(front, other) > n {
			std::mem::swap(chosen, other);
		}
		for partner in chosen.iter_mut().flatten() { *partner = o[*partner]; }
		check_strips(a, b, idx, chosen);
	}
}

/// A missing partner or a change in connectivity breaks the entire strip.
/// Reverting only the last pair can still stretch the first edge of a strip.
fn check_strips(a: &[WorldTri], b: &[WorldTri], idx: &[usize], out: &mut [Option<usize>]) {
	let mut start = 0;
	while start < idx.len() {
		let mut end = start + 1;
		let mut coherent = true;
		while end < idx.len() && shares(&b[idx[end - 1]], &b[idx[end]]) {
			coherent &= match (out[end - 1], out[end]) {
				(Some(i), Some(j)) => keeps_corners(&b[idx[end - 1]], &b[idx[end]], &a[i], &a[j]),
				(None, None) => true,
				_ => false,
			};
			end += 1;
		}
		if !coherent {
			out[start..end].fill(None);
		}
		start = end;
	}
}

/// Interpolation follows corner indices. Every corner shared now must have
/// started at the same point in both partners, including both ends of a seam.
fn keeps_corners(p: &WorldTri, q: &WorldTri, old_p: &WorldTri, old_q: &WorldTri) -> bool {
	for (i, x) in p.pos.iter().enumerate() {
		for (j, y) in q.pos.iter().enumerate() {
			if x == y && old_p.pos[i] != old_q.pos[j] {
				return false;
			}
		}
	}
	true
}

/// [b49 U3] Points sorted by x: the exact nearest eligible point of a query without scanning them all. The search walks outwards from
/// the query's x on both sides and stops where the x gap alone is past the best distance found, so a dense burst (best distance tiny)
/// looks at a thin slab. The result is the same minimum the plain scan gave (`nearest_brute` in the tests).
struct ByX<'a> {
	pts: &'a [[f32; 3]],
	ord: Vec<usize>,
	xs: Vec<f32>,
}

impl<'a> ByX<'a> {
	fn new(pts: &'a [[f32; 3]]) -> Self {
		// [b50 V1] A centre with a non-finite x never won the plain scan (its distance is NaN / infinite); a NaN sorted to the front
		// broke the partition of `nearest` (review B49 finding 7).
		let mut ord: Vec<usize> = (0..pts.len()).filter(|&i| pts[i][0].is_finite()).collect();
		ord.sort_by(|&p, &q| pts[p][0].total_cmp(&pts[q][0]));
		let xs = ord.iter().map(|&i| pts[i][0]).collect();
		ByX { pts, ord, xs }
	}

	/// [b51 G4] Is there a point `s` with `ok(s)` strictly nearer to `q` than `cap`? The same answer as `self.nearest(q, cap, ok) < cap`,
	/// but it stops at the first such point (the pass test only needs that bool; `nearest` kept walking to narrow the true minimum, and
	/// the profiler found this expensive for dense bursts), looks at the distance before the
	/// eligibility test (`ok` compares triangles), and walks both sides outwards together so a near point is met early.
	fn any_closer(&self, q: [f32; 3], cap: f32, ok: impl Fn(usize) -> bool) -> bool {
		let d2 = |s: usize| (0..3).map(|k| (self.pts[s][k] - q[k]).powi(2)).sum::<f32>();
		let start = self.xs.partition_point(|&x| x < q[0]);
		let within = |gap: f32| gap <= cap * 1.0001 + 1e-6;
		let (mut hi, mut lo) = (start, start);
		loop {
			let up = hi < self.ord.len() && within(self.xs[hi] - q[0]);
			let down = lo > 0 && within(q[0] - self.xs[lo - 1]);
			if !up && !down {
				return false;
			}
			if up {
				let s = self.ord[hi];
				hi += 1;
				// The same value `nearest` compares (sqrt of the same sum), so a tie at `cap` gives the same bool.
				if d2(s).sqrt() < cap && ok(s) {
					return true;
				}
			}
			if down {
				lo -= 1;
				let s = self.ord[lo];
				if d2(s).sqrt() < cap && ok(s) {
					return true;
				}
			}
		}
	}

	/// The least distance from `q` to a point `s` with `ok(s)`, or `cap` when none is nearer (f32::MAX with `cap` f32::MAX: none).
	fn nearest(&self, q: [f32; 3], cap: f32, ok: impl Fn(usize) -> bool) -> f32 {
		let d = |s: usize| (0..3).map(|k| (self.pts[s][k] - q[k]).powi(2)).sum::<f32>().sqrt();
		let mut best = cap;
		let start = self.xs.partition_point(|&x| x < q[0]);
		// The slack keeps a last-bit rounding of `d` from ending the walk early.
		let within = |gap: f32, best: f32| gap <= best * 1.0001 + 1e-6;
		let mut i = start;
		while i < self.ord.len() && within(self.xs[i] - q[0], best) {
			if ok(self.ord[i]) {
				best = best.min(d(self.ord[i]));
			}
			i += 1;
		}
		let mut i = start;
		while i > 0 && within(q[0] - self.xs[i - 1], best) {
			i -= 1;
			if ok(self.ord[i]) {
				best = best.min(d(self.ord[i]));
			}
		}
		best
	}
}

/// [b50 V1] A `nearest` value from which `dj <= nearest * NEAREST + SLACK` holds (the formula is monotone in `nearest`, so any nearest
/// at or above this passes too). Not finite `dj`: no cap (the plain search).
fn pass_floor(dj: f32) -> f32 {
	if !dj.is_finite() {
		return f32::MAX;
	}
	let mut c = ((dj - SLACK) / NEAREST).max(0.0);
	while !(dj <= c * NEAREST + SLACK) {
		c = f32::from_bits(c.to_bits() + 1);
	}
	c
}

/// The same corner connects adjacent triangles of a quad or strip.
fn shares(p: &WorldTri, q: &WorldTri) -> bool {
	p.pos.iter().any(|c| q.pos.contains(c))
}

#[cfg(test)]
mod tests {
	use super::*;

	fn tri(id: u64, x: f32) -> WorldTri {
		let tex = std::sync::Arc::new(rac_formats::level::Texture {
			w: 1,
			h: 1,
			rgba: vec![[255; 4]],
		});
		WorldTri {
			fog: [255.0; 3],
			pos: [[x, 0.0, 0.0], [x, 1.0, 0.0], [x, 0.0, 1.0]],
			uv: [[0.0; 2]; 3],
			col: [[1.0; 4]; 3],
			id,
			tex,
			additive: false,
			depth: true,
			effect: true,
			replace: false,
			zwrite: false,
			alpha: Default::default(),
		}
	}

	/// [b49 U3] The plain scan the sorted search replaced.
	fn nearest_brute(pts: &[[f32; 3]], q: [f32; 3], ok: impl Fn(usize) -> bool) -> f32 {
		(0..pts.len())
			.filter(|&s| ok(s))
			.map(|s| (0..3).map(|k| (pts[s][k] - q[k]).powi(2)).sum::<f32>().sqrt())
			.fold(f32::MAX, f32::min)
	}

	#[test]
	fn the_sorted_nearest_search_equals_the_plain_scan() {
		let mut seed = 12345u32;
		let mut rnd = move || {
			seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
			(seed >> 8) as f32 / (1u32 << 24) as f32
		};
		// A dense burst plus a few far points, 2500 of them: every query agrees, with and without exclusions.
		let mut pts: Vec<[f32; 3]> = (0..2500).map(|_| [rnd() * 2.0, rnd() * 2.0, rnd() * 2.0]).collect();
		pts.extend((0..20).map(|_| [rnd() * 80.0, rnd() * 80.0, rnd() * 80.0]));
		let by = ByX::new(&pts);
		for n in 0..300 {
			let q = if n % 3 == 0 {
				[rnd() * 90.0, rnd() * 90.0, rnd() * 90.0]
			} else {
				pts[(n * 7) % pts.len()]
			};
			let skip = (n * 11) % pts.len();
			let ok = |s: usize| s != skip && s % 5 != n % 5;
			assert_eq!(by.nearest(q, f32::MAX, ok), nearest_brute(&pts, q, ok), "query {n}");
			// [b50 V1] The capped search decides the pass test as the plain minimum does, for near and far partners.
			for dj in [0.0f32, 0.03, 0.06, 0.2, 1.0, 5.0, 40.0] {
				let pass = |nearest: f32| dj <= nearest * NEAREST + SLACK;
				assert_eq!(
					pass(by.nearest(q, pass_floor(dj), ok)),
					pass(nearest_brute(&pts, q, ok)),
					"query {n} dj {dj}"
				);
				// [b51 G4] The early-exit test gives the same bool, also at the exact floor and for tiny / huge caps.
				let cap = pass_floor(dj);
				assert_eq!(
					pass(f32::MAX) && !by.any_closer(q, cap, ok),
					pass(nearest_brute(&pts, q, ok)),
					"any_closer query {n} dj {dj}"
				);
				for c in [0.0f32, 1e-4, cap, 0.7, 3.0, 200.0] {
					assert_eq!(
						by.any_closer(q, c, ok),
						nearest_brute(&pts, q, ok) < c,
						"any_closer query {n} cap {c}"
					);
				}
			}
		}
		assert_eq!(by.nearest([0.0; 3], f32::MAX, |_| false), f32::MAX);
	}

	#[test]
	fn a_nan_centre_is_ignored_by_the_sorted_search() {
		// Review B49 finding 7: a NaN x (negative NaN sorts first) must not end the walk.
		let pts = [[f32::NAN, 0.0, 0.0], [5.0, 0.0, 0.0], [7.0, 0.0, 0.0], [f32::INFINITY, 0.0, 0.0]];
		let by = ByX::new(&pts);
		assert_eq!(by.nearest([0.0; 3], f32::MAX, |_| true), 5.0);
		assert_eq!(by.nearest([0.0; 3], f32::MAX, |_| true), nearest_brute(&pts, [0.0; 3], |_| true));
	}

	#[test]
	fn particles_added_at_either_end_keep_their_partners() {
		let p = |a: &[WorldTri], b: &[WorldTri]| pairs(a, b, Selection::Effects);
		// Added at the end: ranks pair as they are; the new one has none.
		assert_eq!(
			p(&[tri(1, 0.0), tri(1, 10.0)], &[tri(1, 1.0), tri(1, 11.0), tri(1, 30.0)]),
			vec![Some(0), Some(1), None]
		);
		// Added at the front: ranks shift by the count difference.
		assert_eq!(
			p(&[tri(1, 0.0), tri(1, 10.0)], &[tri(1, 30.0), tri(1, 1.0), tri(1, 11.0)]),
			vec![None, Some(0), Some(1)]
		);
	}

	#[test]
	fn a_falling_quad_keeps_both_halves() {
		// A 1 m streak quad (two triangles sharing an edge) falls 0.8 m: each half's nearest older triangle is the other half.
		let half = |z: f32, up: bool| {
			let mut t = tri(1, 0.0);
			t.pos = if up {
				[[0.0, 0.0, z], [0.1, 0.0, z], [0.0, 0.0, z + 1.0]]
			} else {
				[[0.1, 0.0, z], [0.1, 0.0, z + 1.0], [0.0, 0.0, z + 1.0]]
			};
			t
		};
		let p = pairs(&[half(0.0, true), half(0.0, false)], &[half(-0.8, true), half(-0.8, false)], Selection::Effects);
		assert_eq!(p, vec![Some(0), Some(1)]);
	}

	#[test]
	fn a_standing_splash_is_not_blended_into_its_neighbour() {
		// Rank 0 of the newer field stands where rank 1 of the older one stood (1 m from its rank partner): no pair.
		assert_eq!(pairs(&[tri(1, 0.0), tri(1, 1.0)], &[tri(1, 1.0), tri(1, 5.0)], Selection::Effects), vec![None, None]);
	}

	#[test]
	fn changed_uv_and_solid_surfaces_snap() {
		let a = tri(1, 0.);
		let mut b = tri(1, 0.1);
		b.uv[0] = [0.5, 0.5];
		assert_eq!(pairs(&[a], &[b], Selection::Effects), vec![None]);
		let mut solid = tri(1, 0.);
		solid.zwrite = true;
		assert_eq!(pairs(&[solid], &[tri(1, 0.)], Selection::Effects), vec![None]);
	}


	fn strip() -> Vec<WorldTri> {
		let mut tris = vec![tri(1, 0.), tri(1, 1.), tri(1, 2.), tri(1, 12.)];
		tris[1].pos[0] = tris[0].pos[1];
		tris[2].pos[0] = tris[1].pos[1];
		tris
	}

	#[test]
	fn a_broken_chain_snaps_as_one_without_dropping_the_next_sprite() {
		let newer = strip();
		let mut older = strip();
		older[2].uv[1] = [1., 0.];
		assert_eq!(pairs(&older, &newer, Selection::Effects), vec![None, None, None, Some(3)]);
		assert_eq!(pairs(&older, &newer, Selection::AllLayers), vec![Some(0), Some(1), Some(2), Some(3)]);
		older[2].pos[1][0] += 3.;
		for mode in [Selection::Effects, Selection::AllLayers] {
			assert_eq!(pairs(&older, &newer, mode), vec![None, None, None, Some(3)]);
		}
	}

	#[test]
	fn both_ends_of_a_moving_edge_must_keep_their_partners() {
		let quad = |x| {
			let a = tri(1, x);
			let mut b = tri(1, x);
			b.pos = [a.pos[0], a.pos[2], [x, 1., 1.]];
			[a, b, tri(1, 10.)]
		};
		let newer = quad(0.1);
		let mut older = quad(0.);
		for mode in [Selection::Effects, Selection::AllLayers] {
			assert_eq!(pairs(&older, &newer, mode), vec![Some(0), Some(1), Some(2)]);
		}
		// Still shares A, but interpolating the C corners would open a 5 cm gap halfway.
		older[1].pos[1][1] += 0.1;
		assert!(shares(&older[0], &older[1]));
		for mode in [Selection::Effects, Selection::AllLayers] {
			assert_eq!(pairs(&older, &newer, mode), vec![None, None, Some(2)]);
		}
	}

	#[test]
	fn formerly_separate_triangles_do_not_stretch_into_a_new_strip() {
		let newer = strip();
		let mut older = strip();
		// Still within the motion tolerance, but the third triangle no
		// longer has a vertex in common with the second one.
		older[2].pos[0][0] += 0.01;
		for mode in [Selection::Effects, Selection::AllLayers] {
			assert_eq!(pairs(&older, &newer, mode), vec![None, None, None, Some(3)]);
		}
	}

	#[test]
	fn layers_use_the_callers_display_time() {
		let a = tri(1, 0.);
		let b = tri(1, 1.);
		for t in [0., 0.25, 1., 1.5] {
			assert_eq!(interpolate(&a.pos, &b.pos, t), tri(1, t).pos);
		}
	}

	#[test]
	fn scrolling_layers_and_program_effects_follow_their_own_policy() {
		let mut older = tri(1, 0.);
		older.additive = true;
		older.effect = false;
		let mut newer = tri(1, 0.1);
		newer.additive = true;
		let (a, b) = ([older], [newer]);
		assert_eq!(pairs(&a, &b, Selection::Effects), vec![None]);
		assert_eq!(pairs(&a, &b, Selection::AllLayers), vec![Some(0)]);
	}
}
