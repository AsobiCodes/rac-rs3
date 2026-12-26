//! [PC] The disc's own shape while the game is still on its way to the map (gpu/studio_ahead.rs). What it is made of comes with the scene layers, near
//! the end of the load. A small one (the ship of maps 3 and 6, the tube of map 21) stays in memory and in a file (shelf.rs): the next visit makes the
//! light data ahead with it, and the layers prove at the arrival that it is the same. A big one (the whole map 28), and any at the very first visit, lets
//! the light data read its files ahead and wait at the first place that needs the shape.
use super::{Own, State, V3, state, CAME};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(super) struct Ahead { pub level: usize, chunk: usize, sum: u32, same: bool }
/// Faces for the rays a kept shape has at the most, and how many shapes are kept.
const SMALL: usize = 100_000;
const MOST: usize = 4;

/// One number for all a packet takes from it.
fn sum(o: &Own) -> u32 {
	let mut h = crc32fast::Hasher::new();
	let mut put = |v: &[u32]| h.update(bytemuck::cast_slice(v));
	let bits = |p: &V3| p.map(f32::to_bits);
	for p in &o.parts {
		put(&[p.piece as u32, p.at.len() as u32, p.faces.len() as u32]);
		p.at.iter().for_each(|v| put(&bits(v)));
		p.uv.iter().for_each(|v| put(&v.map(f32::to_bits)));
		p.ink.iter().for_each(|v| put(&v.map(f32::to_bits)));
		p.faces.iter().for_each(|f| put(&[f.0, f.1[0], f.1[1], f.1[2]]));
		put(&p.closed);
		p.free.iter().for_each(|&f| put(&[u32::from(f)]));
	}
	o.room.soup.iter().flatten().for_each(|v| put(&bits(v)));
	o.room.hit.iter().for_each(|v| put(v));
	put(&[o.room.stay.boxes.len() as u32, o.room.cut.as_ref().map_or(0, |c| c.len() as u32)]);
	let mut keys: Vec<_> = o.pictures.iter().collect();
	keys.sort_by_key(|k| *k.0);
	for (k, p) in keys { put(&[*k, p.w as u32, p.h as u32]); p.rgba.iter().for_each(|c| put(&[u32::from_le_bytes(*c)])); }
	let mut out: Vec<_> = o.out.iter().collect();
	out.sort();
	for (name, i) in out { put(&[crc32fast::hash(name.as_bytes()), *i as u32]); }
	h.finalize()
}

/// The layers decided (`offer`). In use on the way already: compared, and laid by in case what was made ahead is refused.
pub(super) fn came(s: &mut State, level: usize, chunk: usize, made: Option<Arc<Own>>) {
	let small = made.as_ref().filter(|o| o.room.soup.len() <= SMALL).map(|o| sum(o));
	if let (Some(n), Some(o)) = (small, &made) {
		if !s.kept.iter().any(|k| k.0 == n && k.1.level == level && k.1.chunk == chunk) { super::shelf::put(n, o.clone()); }
		s.kept.retain(|k| k.1.level != level || k.1.chunk != chunk);
		if s.kept.len() >= MOST { s.kept.remove(0); }
		s.kept.push((n, o.clone()));
	}
	(s.fresh, s.said) = (made.clone(), true);
	if made.is_none() { s.used = None; }
	if let Some(a) = s.ahead.as_mut().filter(|a| a.level == level) {
		a.same = a.chunk == chunk && small == Some(a.sum);
		eprintln!("original shape: map {level}: the one used on the way is {}", if a.same { "the same" } else { "another one, the light data is made again" });
		return;
	}
	s.ahead = None;
	s.room = made.as_ref().map(|o| o.room.clone());
	s.own = made;
}

/// Asked when the travel begins: `begin` finds out whether the loader was there first.
pub fn mark() -> u64 { state().turn }
/// The thread of the light data begins with this map; the thread of the map before has ended.
pub fn begin(level: usize, chunk: usize, mark: u64) {
	if super::area(level).is_none() { return; }
	let mut s = state();
	if s.turn != mark { return; }
	(s.own, s.room, s.fresh, s.ahead, s.said) = (None, None, None, None, false);
	let known = s.kept.iter().find(|k| k.1.level == level && k.1.chunk == chunk).cloned();
	drop(s);
	let Some((n, o)) = known.or_else(|| super::shelf::get(level, chunk)) else { return };
	let mut s = state();
	// The scene layers came while the file was read: theirs counts.
	if s.turn != mark { return; }
	if !s.kept.iter().any(|k| k.0 == n) { s.kept.push((n, o.clone())); }
	eprintln!("original shape: map {level}: known from the last visit, used on the way");
	s.ahead = Some(Ahead { level, chunk, sum: n, same: false });
	s.room = Some(o.room.clone());
	s.own = Some(o);
}
/// Before the first thing that needs the shape. `gone`: nobody waits for this map any more, or its scene is made and nothing will come.
/// No limit of time: a film of minutes may play between the departure and the scene layers; given up, both shapes would be drawn.
pub fn wait(level: usize, gone: impl Fn() -> bool) {
	if super::area(level).is_none() { return; }
	let t = Instant::now();
	let mut s = state();
	while !s.room.as_ref().is_some_and(|r| r.level == level) && !gone() {
		s = CAME.wait_timeout(s, Duration::from_millis(20)).unwrap_or_else(|e| e.into_inner()).0;
	}
	if t.elapsed().as_millis() > 5 { eprintln!("original shape: map {level}: the light data waited {} ms for the scene layers", t.elapsed().as_millis()); }
}
/// The light data made ahead is there: may it be taken? The one after it, if not, finds the shape of the layers.
pub fn good(level: usize) -> bool { state().ahead.as_ref().is_none_or(|a| a.level != level || a.same) }
/// The end of what was made ahead. Not `taken`: whoever makes it now gets the shape the layers gave, or none if they gave none.
pub fn end(taken: bool) {
	let mut s = state();
	s.ahead = None;
	let (fresh, said) = (s.fresh.take(), std::mem::take(&mut s.said));
	if !taken && said {
		s.room = fresh.as_ref().map(|o| o.room.clone());
		s.own = fresh;
	}
}
