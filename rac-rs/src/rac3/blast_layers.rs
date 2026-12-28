//! The PS2 rings of an explosion that the weapon kit draws itself. The Nitro shot ends without a blast dome (class 0070), so its
//! blast is taken from the shot's end (weapon_blasts.rs). The game's flat rings round that place leave the native layers for as long
//! as the blast lives; everything else of the game (sparks, puffs) stays.
use crate::fx_motion::Billboard;
use rac_engine::viewer::gpu::layer_fx::WorldTri;
use std::sync::Mutex;

type V = [f32; 3];
/// Fields a blast owns the rings that grow from its centre; metres they may reach.
const LIFE: u64 = 60;
const REACH: f32 = 14.0;
/// Metres from the blast to the middle of a ring's piece.
const NEAR: f32 = 4.0;

struct Own {
	field: u64,
	level: u32,
	pos: V,
	/// The pictures that were round the place before the rings came: the level's own, they stay.
	known: Option<Vec<u64>>,
}
static OWN: Mutex<Vec<Own>> = Mutex::new(Vec::new());

pub fn own(field: u64, level: u32, pos: V) {
	let mut o = OWN.lock().unwrap_or_else(|e| e.into_inner());
	o.retain(|b| b.level == level && field >= b.field && field - b.field <= LIFE);
	o.push(Own { field, level, pos, known: None });
}

fn middle(t: &WorldTri) -> V {
	std::array::from_fn(|k| (t.pos[0][k] + t.pos[1][k] + t.pos[2][k]) / 3.0)
}

fn dist(a: V, b: V) -> f32 {
	(0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>().sqrt()
}

/// A triangle of a flat ring: no billboard, lying on the ground plane.
fn flat(t: &WorldTri) -> bool {
	let (a, b): (V, V) = (std::array::from_fn(|k| t.pos[1][k] - t.pos[0][k]), std::array::from_fn(|k| t.pos[2][k] - t.pos[0][k]));
	let n = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
	let len = dist(n, [0.0; 3]);
	len > 1e-6 && n[2].abs() > 0.8 * len
}

/// Takes the rings of the owned blasts out of a field's layers (three parallel lists).
pub fn filter<S: Copy>(field: u64, w: &mut Vec<WorldTri>, boards: &mut Vec<Option<Billboard>>, sources: &mut Vec<S>) {
	let mut own = OWN.lock().unwrap_or_else(|e| e.into_inner());
	own.retain(|b| field <= b.field + LIFE && b.field <= field + LIFE);
	if crate::weapon_fx::log_on() {
		rings(field, w, boards);
	}
	if own.is_empty() || boards.len() != w.len() || sources.len() != w.len() {
		return;
	}
	if crate::weapon_fx::log_on() {
		log(field, &own, w, boards);
	}
	let compact = rac_engine::devtune::f32("blast_walk", 0.) > 0.5;
	for o in own.iter_mut().filter(|o| o.known.is_none()) {
		let mut ids: Vec<_> = w.iter().filter(|t| dist(middle(t), o.pos) < REACH).map(|t| t.id).collect();
		if compact {
			// Membership only. A single picture may own thousands of triangles.
			ids.sort_unstable();
			ids.dedup();
		}
		o.known = Some(ids);
	}
	let keep: Vec<bool> = w
		.iter()
		.zip(boards.iter())
		.map(|(t, b)| {
			if compact {
				if b.is_some() || t.replace { return true; }
				let centre = middle(t);
				let range = if flat(t) { REACH } else { NEAR };
				return !own.iter().any(|o| dist(centre, o.pos) < range
					&& o.known.as_ref().is_some_and(|ids| !ids.contains(&t.id)));
			}
			let m = middle(t);
			let ring = b.is_none() && !t.replace;
			!(ring && own.iter().any(|o| dist(m, o.pos) < if flat(t) { REACH } else { NEAR } && o.known.as_ref().is_some_and(|k| !k.contains(&t.id))))
		})
		.collect();
	if keep.iter().all(|k| *k) {
		return;
	}
	let mut i = keep.iter();
	w.retain(|_| *i.next().unwrap());
	let mut i = keep.iter();
	boards.retain(|_| *i.next().unwrap());
	let mut i = keep.iter();
	sources.retain(|_| *i.next().unwrap());
}

/// RAC3_WFXLOG: what the game draws round the blast, one line per picture and shape.
fn log(field: u64, own: &[Own], w: &[WorldTri], boards: &[Option<Billboard>]) {
	let mut kinds = std::collections::BTreeMap::new();
	for (t, b) in w.iter().zip(boards) {
		let Some(d) = own.iter().map(|o| dist(middle(t), o.pos)).min_by(f32::total_cmp).filter(|d| *d < REACH) else { continue };
		let size = dist(t.pos[0], t.pos[1]).max(dist(t.pos[1], t.pos[2]));
		let e = kinds.entry((t.id, t.additive, b.is_some(), flat(t), t.effect)).or_insert((0, 0f32, 0f32, t.col[0], (t.tex.w, t.tex.h)));
		*e = (e.0 + 1, e.1.max(size), e.2.max(d), e.3, e.4);
	}
	for ((id, add, board, flat, fx), (n, size, d, col, dim)) in kinds {
		eprintln!("[wfx layers] field {field} tex {id:016x} {dim:?} add={add} board={board} flat={flat} fx={fx} n={n} size={size:.2} far={d:.1} col={col:.2?}");
	}
}

/// RAC3_WFXLOG: every flat ring of the game anywhere in the level (many ground-plane pieces of one picture).
fn rings(field: u64, w: &[WorldTri], boards: &[Option<Billboard>]) {
	let mut kinds = std::collections::BTreeMap::new();
	for t in w.iter().zip(boards).filter(|(t, b)| b.is_none() && flat(t)).map(|(t, _)| t) {
		let e = kinds.entry((t.id, t.additive)).or_insert((0u32, [0f32; 3], t.col[0]));
		e.0 += 1;
		let m = middle(t);
		(0..3).for_each(|k| e.1[k] += m[k]);
	}
	for ((id, add), (n, sum, col)) in kinds.into_iter().filter(|(_, e)| e.0 >= 64) {
		eprintln!("[wfx ring] field {field} tex {id:016x} add={add} n={n} at {:.1?} col={col:.2?}", sum.map(|v| v / n as f32));
	}
}
