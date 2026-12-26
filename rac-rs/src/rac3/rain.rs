//! [PC] The game's rain, for the engine's own (engine viewer/rainfx.rs). A drop is an effect particle of type 0: a line with a texture from
//! its upper to its lower end, dropped by a maker with a box over the streets (class 19d7) or by the weather object (578).
//! [C] The code that drops them (PAL map 13: 4429f0, colour word 60606060, blend 44) is linked in maps 13 and 19 alone, read in the RAM
//! of saves of every map of the story and the vid-comics; map 19's weather object takes its other kind there (3075c4: level 13h), so of
//! the whole game it rains only in the lower streets of map 13. Every map with another type 0 of this look would rain by itself here.
use crate::fx_motion::Billboard;
use rac_engine::viewer::gpu::layer_fx::WorldTri;
use rac_engine::viewer::rainfx::{self, Fall};

type V = [f32; 3];

/// The colour every drop is made with; its alpha tells how faint.
const GREY: [u8; 3] = [0x60; 3];
/// Drops a square metre of heavy rain (the makers of map 13: 1250 over 50 x 20 m).
const HEAVY: f32 = 1.0;
/// Fewer drops than this are no rain.
const FEW: usize = 20;

/// The two ends of a drop, if this live slot of the pool is one.
pub fn note(rain: &mut Vec<[V; 2]>, s: &[u8]) {
	if s[0] != 0 || s[3] != 0x44 || s[4..7] != GREY {
		return;
	}
	let v = |at: usize| std::array::from_fn(|k| f32::from_le_bytes(s[at + k * 4..at + k * 4 + 4].try_into().unwrap()));
	let ends: [V; 2] = [v(16), v(32)];
	if ends.iter().flatten().all(|x| x.is_finite() && x.abs() < 16384.0) {
		rain.push(ends);
	}
}

/// What these drops are together; None = it does not rain.
fn fall(rain: &[[V; 2]], hero: Option<V>) -> Option<Fall> {
	if rain.len() < FEW {
		return None;
	}
	let mut area = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
	let (mut way, mut from) = ([0.0; 3], f32::MIN);
	for [a, b] in rain {
		area = [area[0].min(a[0]), area[1].min(a[1]), area[2].max(a[0]), area[3].max(a[1])];
		way = std::array::from_fn(|k| way[k] + b[k] - a[k]);
		from = from.max(a[2]);
	}
	let size = ((area[2] - area[0]) * (area[3] - area[1])).max(1.0);
	Some(Fall { strength: (rain.len() as f32 / size / HEAVY).clamp(0.35, 1.0), way, rgb: GREY.map(|c| c as f32 / 255.0), hero, area: Some(area), from })
}

/// This field's rain for the engine.
pub fn tell(g: &mut rac_engine::viewer::Gpu, rain: &[[V; 2]], hero: Option<V>) {
	g.rain(fall(rain, hero));
}

/// Takes the game's strips out of a field's layers (three parallel lists) while ours falls.
pub fn filter<S: Copy>(rain: &[[V; 2]], w: &mut Vec<WorldTri>, boards: &mut Vec<Option<Billboard>>, sources: &mut Vec<S>) {
	if rain.len() < FEW || !rainfx::ours() || boards.len() != w.len() || sources.len() != w.len() {
		return;
	}
	static PICTURE: std::sync::Mutex<Option<u64>> = std::sync::Mutex::new(None);
	let Ok(mut known) = PICTURE.lock() else { return };
	if known.is_none_or(|id| !w.iter().any(|t| t.id == id)) {
		*known = picture(rain, w).or(*known);
	}
	let Some(id) = *known else { return };
	let keep: Vec<bool> = w.iter().map(|t| t.id != id || !upright(t)).collect();
	let (mut a, mut b, mut c) = (keep.iter(), keep.iter(), keep.iter());
	w.retain(|_| *a.next().unwrap());
	boards.retain(|_| *b.next().unwrap());
	sources.retain(|_| *c.next().unwrap());
}

/// A strip of rain in the layers stands upright, whatever the camera: two corners round one end of the drop, one at the other.
fn upright(t: &WorldTri) -> bool {
	let edge = |a: usize, b: usize| -> V { std::array::from_fn(|k| t.pos[b][k] - t.pos[a][k]) };
	let up = |e: V| e[2] * e[2] > 0.8 * (e[0] * e[0] + e[1] * e[1] + e[2] * e[2]) && e[2].abs() > 0.3;
	t.effect && !t.additive && [edge(0, 1), edge(1, 2), edge(2, 0)].into_iter().filter(|e| up(*e)).count() >= 1
}

/// The picture of the strips: the one most upright pieces with an end at a drop wear.
fn picture(rain: &[[V; 2]], w: &[WorldTri]) -> Option<u64> {
	let near = |p: V, q: V| (0..3).map(|k| (p[k] - q[k]).powi(2)).sum::<f32>() < 0.3 * 0.3;
	let mut seen = std::collections::HashMap::<u64, usize>::new();
	for t in w.iter().filter(|t| upright(t)).take(1500) {
		let mid = |a: usize, b: usize| -> V { std::array::from_fn(|k| (t.pos[a][k] + t.pos[b][k]) * 0.5) };
		let ends = [mid(0, 1), mid(1, 2), mid(2, 0)];
		if rain.iter().flatten().any(|q| ends.iter().any(|p| near(*p, *q))) {
			*seen.entry(t.id).or_default() += 1;
		}
	}
	seen.into_iter().max_by_key(|s| s.1).filter(|s| s.1 >= 8).map(|s| s.0)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_drop_is_read_and_many_are_rain() {
		let mut s = [0u8; 64];
		s[..8].copy_from_slice(&[0, 0x23, 1, 0x44, 0x60, 0x60, 0x60, 3]);
		for (k, v) in [280.0f32, 269.0, 109.0, 0.5, 280.0, 269.0, 107.0, 1.0].iter().enumerate() {
			s[16 + k * 4..20 + k * 4].copy_from_slice(&v.to_le_bytes());
		}
		let mut rain = Vec::new();
		note(&mut rain, &s);
		assert_eq!(rain, vec![[[280.0, 269.0, 109.0], [280.0, 269.0, 107.0]]]);
		s[0] = 0x3c;
		note(&mut rain, &s);
		assert_eq!(rain.len(), 1);
		assert!(fall(&rain, None).is_none());
		let many: Vec<_> = (0..1000).map(|i| [[(i % 50) as f32, (i / 50) as f32, 9.0], [(i % 50) as f32, (i / 50) as f32, 7.0]]).collect();
		let f = fall(&many, None).expect("rain");
		assert!(f.strength == 1.0 && f.way[2] < 0.0 && f.from == 9.0 && f.area == Some([0.0, 0.0, 49.0, 19.0]));
	}
}
