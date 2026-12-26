//! The sheet of a level whose picture still has the game's fading strips: towers side by side end at heights of their own, each place takes
//! the foot nearest to it, and the haze is the game's own ramp (feetmist.wgsl), not a sea with one smooth surface. Used when most ties
//! with a free foot are drawn with their strip (`Field::judge`, told by coverage/closed.rs); bodies made anew without one (Veldin's
//! rocks) end at the solid height and keep the sea. Off: `RAC_TUNE=feet_form=0` before the level loads.
use super::{Foot, Sheet};
use std::collections::HashMap;

pub const SIDE: usize = 512;
/// The sheet reaches this far past the outermost foot; beyond it goes on at the height of its rim.
const RIM: f32 = 60.;
/// So far from the nearest foot things still belong to it; farther away the haze sinks by twice the distance.
const REACH: f32 = 14.;
/// Cells of the floors, in metres.
const CELL: f32 = 5.;

pub fn on() -> bool {
	crate::devtune::f32("feet_form", 1.) > 0.5 && crate::devtune::f32("feet_mist", 1.) > 0.5
}

/// Strips that share a batch with real cut-outs stand down too (coverage/closed.rs `stand_down`), the ground's own as well.
pub fn shared() -> bool {
	on() && crate::devtune::f32("feet_shared", 1.) > 0.5
}

/// `floors`: what can be walked on, the haze stays below it.
pub(super) fn sheet(feet: &[Foot], floors: &[[[f32; 3]; 3]]) -> Option<Sheet> {
	if feet.is_empty() || !on() {
		return None;
	}
	let edge = |j: usize, s: f32| feet.iter().map(|f| f.at[j] * s).fold(f32::MIN, f32::max) * s;
	let (x0, y0) = (edge(0, -1.) - RIM, edge(1, -1.) - RIM);
	let step = (edge(0, 1.) + RIM - x0).max(edge(1, 1.) + RIM - y0) / (SIDE - 1) as f32;
	let place = |x: f32, y: f32| (((x - x0) / step).round() as usize, ((y - y0) / step).round() as usize);
	// The highest strip in a cell counts: a second layer of the same wall ends lower.
	let mut near: Vec<Option<(f32, f32, u32)>> = vec![None; SIDE * SIDE];
	for (i, f) in feet.iter().enumerate().filter(|(_, f)| !f.corner) {
		let (x, y) = place(f.at[0], f.at[1]);
		let c = &mut near[y * SIDE + x];
		if c.is_none_or(|(_, _, k)| feet[k as usize].full < f.full) {
			*c = Some((x as f32, y as f32, i as u32));
		}
	}
	spread(&mut near);
	let mut rows: Vec<[f32; 2]> = near.iter().enumerate().map(|(i, c)| {
		let Some((x, y, k)) = *c else { return [f32::MIN; 2] };
		let d = (x - (i % SIDE) as f32).hypot(y - (i / SIDE) as f32) * step;
		let (f, sink) = (&feet[k as usize], 2. * (d - REACH).max(0.));
		[f.full - sink, f.at[2] - sink]
	}).collect();
	soften(&mut rows);
	let mut sheet = Sheet { side: SIDE, origin: [x0, y0], step, rows, highest: 0. };
	below(&mut sheet, floors);
	sheet.highest = sheet.rows.iter().map(|r| r[0]).fold(f32::MIN, f32::max);
	Some(sheet)
}

/// Lowers the sheet under every ground it would cover. What lies about as deep as the feet themselves is no ground to stand on.
fn below(sheet: &mut Sheet, floors: &[[[f32; 3]; 3]]) {
	let (origin, step) = (sheet.origin, sheet.step);
	let mut low: HashMap<[i32; 2], Vec<f32>> = HashMap::new();
	for t in floors {
		let c: [f32; 2] = std::array::from_fn(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.);
		let z = t[0][2].min(t[1][2]).min(t[2][2]);
		let cell = |p: [f32; 2]| [(p[0] / CELL).floor() as i32, (p[1] / CELL).floor() as i32];
		let mut at = vec![cell(c), cell([t[0][0], t[0][1]]), cell([t[1][0], t[1][1]]), cell([t[2][0], t[2][1]])];
		at.sort_unstable();
		at.dedup();
		for a in at {
			low.entry(a).or_default().push(z);
		}
	}
	for (i, r) in sheet.rows.iter_mut().enumerate() {
		let at = [origin[0] + (i % SIDE) as f32 * step, origin[1] + (i / SIDE) as f32 * step].map(|v| (v / CELL).floor() as i32);
		let from = r[1] + 0.3 * (r[0] - r[1]);
		let cap = low.get(&at).into_iter().flatten().filter(|z| **z > from).fold(f32::MAX, |a, z| a.min(z - 1.));
		if cap < r[0] {
			*r = [cap, r[1].min(cap - 3.)];
		}
	}
}

/// Hands every cell the nearest filled one (two sweeps over the sheet).
fn spread(near: &mut [Option<(f32, f32, u32)>]) {
	let far = |c: Option<(f32, f32, u32)>, x: usize, y: usize| c.map_or(f32::MAX, |c| (c.0 - x as f32).powi(2) + (c.1 - y as f32).powi(2));
	for back in [false, true, false] {
		for i in 0..SIDE * SIDE {
			let i = if back { SIDE * SIDE - 1 - i } else { i };
			let (x, y, s) = (i % SIDE, i / SIDE, if back { 1 } else { -1i32 });
			let mut best = near[i];
			for (dx, dy) in [(s, 0), (0, s), (-1, s), (1, s), (-s, 0)] {
				let (u, v) = (x as i32 + dx, y as i32 + dy);
				if u >= 0 && v >= 0 && u < SIDE as i32 && v < SIDE as i32 {
					let c = near[v as usize * SIDE + u as usize];
					if far(c, x, y) < far(best, x, y) { best = c; }
				}
			}
			near[i] = best;
		}
	}
}

/// Rounds the steps between neighbouring pieces of one foot; feet of other heights stay apart.
fn soften(rows: &mut [[f32; 2]]) {
	let old = rows.to_vec();
	for y in 1..SIDE - 1 {
		for x in 1..SIDE - 1 {
			let i = y * SIDE + x;
			let (mut sum, mut n) = ([0f32; 2], 0f32);
			for j in [i - SIDE - 1, i - SIDE, i - SIDE + 1, i - 1, i, i + 1, i + SIDE - 1, i + SIDE, i + SIDE + 1] {
				if (old[j][0] - old[i][0]).abs() < 3. {
					(sum, n) = ([sum[0] + old[j][0], sum[1] + old[j][1]], n + 1.);
				}
			}
			rows[i] = [sum[0] / n, sum[1] / n];
		}
	}
}
