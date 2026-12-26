//! [PC] Weapon effects (b126 B0): the points a pack feeds once per field for its `Src::Point` rows (a moby such as a bolt or a rocket,
//! both ends of a beam). The pack's worker thread calls `push` only while `wanted()` (some row of the level follows points); the renderer
//! takes the last two fields (`snapshot`) and draws the points between them at the frame smoothing's alpha (`Pair::blended`), pairing
//! the two fields' points by (tag, id).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
#[path = "ry3no_path.rs"] pub(super) mod ry3no_path; // g44

/// One point of a field.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WfxPoint {
	/// The row tag (`Src::Point(tag)`).
	pub tag: u8,
	/// Stable over the source's life (moby slot, shot index): the frame smoothing pairs two fields by it, the kit tells births and deaths by it.
	pub id: u32,
	pub pos: [f32; 3],
	/// The other end of a beam or arc.
	pub to: Option<[f32; 3]>,
	/// The source's colour (1.0 = a GS byte of 0x80); None = white.
	pub rgb: Option<[f32; 3]>,
	/// The hit surface's normal (decals); None = up.
	pub normal: Option<[f32; 3]>,
}

/// More fields than this between the two kept fields: no blending (the older one is too old).
const GAP: u32 = 4;

static WANT: AtomicBool = AtomicBool::new(false);
static CHOICES_CHANGED: AtomicBool = AtomicBool::new(false);
static GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub fn generation() -> u64 { GENERATION.load(Ordering::Acquire) }
type World = (u32, u32, u32);

/// Drop prior family history before a live opt-out can become a fake Death.
pub fn invalidate_choices() {
	GENERATION.fetch_add(1, Ordering::AcqRel);
	clear();
	CHOICES_CHANGED.store(true, Ordering::Release);
}

pub(super) fn take_choice_change() -> bool {
	CHOICES_CHANGED.swap(false, Ordering::AcqRel)
}
static FEED: Mutex<Feed> = Mutex::new(Feed { world: None, boundary: false, pair: Pair { prev: Vec::new(), prev_frames: None, cur: Vec::new(), frames: None, lost: Vec::new(), reset: false, lash: Vec::new() }, hist: Vec::new(), read: None, displayed: None, fraction: 0., overlay: Vec::new(), accepts: Vec::new(), inactive: Vec::new(), views: Vec::new(), arcs: Vec::new() });

/// Whether the kit wants points this frame (a row of the loaded level follows them and the kit draws).
pub fn wanted() -> bool {
	WANT.load(Ordering::Relaxed)
}

/// Set by the kit once a frame (`WeaponFx::begin`). Switching off drops what was fed.
pub(crate) fn set_wanted(on: bool) {
	if WANT.swap(on, Ordering::Relaxed) && !on {
		clear();
	}
}

/// The pack's points of field `frames` (its pool counter, `PoolFx::frames`). A second push for the same field replaces the first.
pub fn push(frames: u32, points: &[WfxPoint]) {
	if !wanted() {
		return;
	}
	if let Ok(mut f) = FEED.lock() {
		f.push(frames, points);
	}
}

/// Associate rendered, camera-placed sources with the ordinary point feed.
/// A pack opts in separately on each field to respect per-weapon overrides.
pub fn push_layers(frames: u32, points: &[WfxPoint], allow: bool, active: bool) {
	push_view(frames, points, allow, active, None);
}

/// PAL drawing anchors only. Never substitute these for the animated knots.
#[derive(Clone, Copy, Default)]
pub struct LashEdges {
	pub connector: [Option<[[f32; 3]; 2]>; 9],
	pub trail: [Option<[[f32; 3]; 2]>; 8],
}

/// Projection and participating hand from the same field as the weapon actors.
#[derive(Clone, Copy)]
pub struct FlashView {
	pub hydra: bool,
	pub coil: bool,
	pub held_tag: u8,
	pub selector: u8,
	pub lash_edges: Option<LashEdges>,
	pub field: u32,
	pub tip: [f32; 3],
	pub radius: f32,
	pub tan_half: f32,
	pub aspect: f32,
	pub firing: bool,
	/// Place and axes of the held weapon in this field (None: its flash stands still between two fields).
	pub hand: Option<([f32; 3], [[f32; 3]; 3])>,
}

/// A flash made in one field has no older self to blend with, while the weapon under it is drawn between two fields. Put it on the
/// weapon as drawn, else it lies beside the barrel on a lift or in a jump.
pub(super) fn carry(pair: &Pair, alpha: f32, pts: &mut [WfxPoint]) {
	if alpha >= 1. { return; }
	let (Some(a), Some(b)) = (pair.prev_frames.and_then(flash_view), pair.frames.and_then(flash_view)) else { return };
	if a.held_tag != b.held_tag { return; }
	let (Some((p0, r0)), Some((p1, r1))) = (a.hand, b.hand) else { return };
	for p in pts.iter_mut() {
		if super::exposure::emitter(p.tag) != super::exposure::Emitter::Muzzle
			|| pair.prev.iter().any(|q| q.tag == p.tag && q.id == p.id) { continue; }
		let d: [f32; 3] = std::array::from_fn(|k| p.pos[k] - p1[k]);
		if d.iter().map(|x| x * x).sum::<f32>() > 6.25 { continue; }
		let mut q = p0;
		for (now, old) in r1.iter().zip(&r0) {
			let l = (0..3).map(|k| d[k] * now[k]).sum::<f32>() / now.iter().map(|x| x * x).sum::<f32>().max(1e-6);
			for k in 0..3 { q[k] += l * old[k]; }
		}
		p.pos = lerp(q, p.pos, alpha);
	}
}

pub fn push_view(frames: u32, points: &[WfxPoint], allow: bool, active: bool, view: Option<FlashView>) {
	push_world(frames, points, allow, active, view, None, generation());
}

pub fn push_world(frames: u32, points: &[WfxPoint], allow: bool, active: bool, view: Option<FlashView>,
	world: Option<(u32, u32, u32)>, ticket: u64) {
	if !wanted() { return; }
	if let Ok(mut f) = FEED.lock() {
		if ticket != generation() || !wanted() { return; }
		if let Some(key) = world {
			if f.world.is_some_and(|last| last != key) || f.pair.frames.is_some_and(|k| frames < k) {
				*f = Feed { displayed: f.displayed, fraction: f.fraction, boundary: true, ..Default::default() };
			}
			f.world = Some(key);
		}
		f.push(frames, points);
		// The afterglow outlives the interpolation history. Only remember
		// measured spans for rejecting duplicate layer effects, never replay them.
		f.arcs.retain(|(k, _)| active && allow && *k != frames && frames.wrapping_sub(*k) <= ARC_FIELDS);
		if active && allow {
			for &p in points.iter().filter(|p| super::exposure::emitter(p.tag) == super::exposure::Emitter::Arc) {
				if f.arcs.len() == 64 { f.arcs.remove(0); }
				f.arcs.push((frames, p));
			}
		}
		f.views.retain(|(k,_)| frames.wrapping_sub(*k) < HIST as u32 && *k != frames);
		if let Some(v) = view.filter(|_| allow && active) { f.views.push((frames, v)); }
		f.accepts.retain(|&k| frames.wrapping_sub(k) < HIST as u32 && k != frames);
		if allow { f.accepts.push(frames); }
		f.inactive.retain(|&k| frames.wrapping_sub(k) < HIST as u32 && k != frames);
		if !active { f.inactive.push(frames); }
	}
}

pub fn placed(points: &[WfxPoint]) {
	if let Ok(mut f) = FEED.lock() {
		f.overlay.clear();
		f.overlay.extend_from_slice(points);
	}
}

/// For packs with a separate simulation thread and their own frame
/// smoothing. Select the field that owns the displayed actors for this
/// read, even if the worker has already submitted newer points.
pub fn display_field(field: u32, blend: Option<f32>) {
	super::super::firefx_jet_lerp::set_alpha(blend.filter(|a| a.is_finite()).unwrap_or(1.0));
	if let Ok(mut f) = FEED.lock() {
		f.displayed = Some(field);
		f.fraction = blend.filter(|a| a.is_finite()).unwrap_or(0.).clamp(0., 1.);
	}
}

/// Only a confirmed dome birth may take the reduced duplicate-light row.
pub fn owns_blast(field: u32, rec: u32, pos: [f32; 3]) -> bool {
	wanted() && FEED.lock().is_ok_and(|f| f.accepts.contains(&field)
		&& f.hist.iter().find(|e| e.0 == field).is_some_and(|(_, points)| points.iter().any(|p| {
			p.id == rec && p.pos == pos && super::exposure::emitter(p.tag) == super::exposure::Emitter::Blast
		})))
}

pub(super) fn displayed_field() -> Option<(u32, f32)> {
	let f = FEED.lock().ok()?;
	Some((f.displayed?, f.fraction))
}

/// The last two fields (a copy; only taken while a level has point rows). [b136 W4] `lost` = the fields fed since the previous read
/// that were never the newest at a read (the render ran slower than the game): each is handed ONCE, so a one-field point (a drip, a
/// splash, a muzzle flash) still reaches the kit.
pub(crate) fn snapshot(spare: Pair, level: usize) -> Pair {
	FEED.lock().map(|mut f| {
		if f.world.is_some_and(|w| w.0 as usize != level) {
			f.displayed = None;
			f.overlay.clear();
			return Pair { reset: true, ..Default::default() };
		}
		f.take_into(spare)
	}).unwrap_or_default()
}

/// Drops what was fed (a world swap, the kit switched off).
pub(crate) fn clear() {
	if let Ok(mut f) = FEED.lock() {
		*f = Feed::default();
	}
}

/// The points of the last two fields.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Pair {
	/// Age in PAL fields and raw knots, never interpolated display samples.
	pub lash: Vec<(u32, super::look_lash::Path)>,
	pub reset: bool,
	pub prev: Vec<WfxPoint>,
	pub prev_frames: Option<u32>,
	pub cur: Vec<WfxPoint>,
	pub frames: Option<u32>,
	/// [b136 W4] Fields fed since the last read, older than `frames`, never read as the newest (ascending, at most `GAP` before it).
	pub lost: Vec<(u32, Vec<WfxPoint>)>,
}

// Rings continue expanding after their actor disappears. Only identify
// existing PAL cards here; never draw or relight a historical segment.
pub(super) fn recent_arc(field: u32) -> Option<WfxPoint> {
	let f = FEED.lock().ok()?;
	f.arcs.iter().rev().find(|(k, _)| field.wrapping_sub(*k) <= ARC_FIELDS).map(|(_, p)| *p)
}

pub(super) fn flash_view(field: u32) -> Option<FlashView> {
	let f = FEED.lock().ok()?;
	f.views.iter().rev().find(|(k,_)| *k == field).map(|(_, v)| *v)
}

/// [b136 W4] The pair plus the last fields fed, to hand a field that went by between two reads once.
#[derive(Default)]
struct Feed {
	world: Option<World>,
	boundary: bool,
	pair: Pair,
	hist: Vec<(u32, Vec<WfxPoint>)>,
	/// The newest field a read handed out as the newest.
	read: Option<u32>,
	/// Consumed by one read. Other packs use the newest point pair.
	displayed: Option<u32>,
	fraction: f32,
	overlay: Vec<WfxPoint>,
	accepts: Vec<u32>,
	inactive: Vec<u32>,
	views: Vec<(u32, FlashView)>,
	arcs: Vec<(u32, WfxPoint)>,
}

const ARC_FIELDS: u32 = 20;
/// Fields kept for `Feed::take`.
const HIST: usize = 8;

impl Feed {
	fn push(&mut self, frames: u32, points: &[WfxPoint]) {
		// A rewind must not evict each new low-numbered field from a full history.
		if self.pair.frames.is_some_and(|last| last.saturating_sub(frames) >= HIST as u32) {
			*self = Self { displayed: self.displayed, fraction: self.fraction, boundary: true, ..Default::default() };
		}
		self.pair.note(frames, points);
		match self.hist.iter_mut().find(|e| e.0 == frames) {
			Some(e) => {
				e.1.clear();
				e.1.extend_from_slice(points);
			}
			None => {
				let mut slot = if self.hist.len() == HIST && frames > self.hist[0].0 {
					self.hist.remove(0).1
				} else { Vec::new() };
				slot.clear();
				slot.extend_from_slice(points);
				self.hist.push((frames, slot));
				self.hist.sort_by_key(|e| e.0);
				while self.hist.len() > HIST {
					self.hist.remove(0);
				}
			}
		}
	}

	/// A read: the pair, and the fields passed over since the previous read (each handed once; none when the render is faster).
	#[cfg(test)]
	fn take(&mut self) -> Pair { self.take_into(Pair::default()) }

	fn take_into(&mut self, spare: Pair) -> Pair {
		let mut out = match self.displayed.take() {
			Some(target) => {
				let mut p = spare;
				p.prev.clear();
				p.cur.clear();
				p.lash.clear();
				p.prev_frames = None;
				p.frames = None;
				p.reset = false;
				// Only consecutive samples. A missing field must never
				// move the end of a streak into a different scene.
				if let Some(i) = self.hist.iter().rposition(|e| e.0 == target) {
					if let Some(j) = i.checked_sub(1).filter(|&j| self.hist[j].0.checked_add(1) == Some(target)) {
						p.prev_frames = Some(self.hist[j].0);
						p.prev.extend_from_slice(&self.hist[j].1);
					}
					p.frames = Some(target);
					p.cur.extend_from_slice(&self.hist[i].1);
				}
				p
			}
			None => self.pair.clone(),
		};
		out.lost.clear();
		if let Some(cur) = out.frames {
			// The counter went back (a new world): nothing was read of it yet.
			let read = self.read.filter(|&r| r <= cur);
			for e in self.hist.iter().filter(|_| read.is_some()) {
				if e.0 < cur && cur - e.0 <= GAP && read.is_some_and(|r| e.0 > r) {
					out.lost.push(e.clone());
				}
			}
			out.reset = std::mem::take(&mut self.boundary)
				|| read.is_some_and(|r| cur - r >= HIST as u32)
				|| self.inactive.iter().any(|&k| k == cur || k < cur && read.is_some_and(|r| r <= k));
			if out.reset {
				out.lost.clear();
				out.prev.clear();
				out.prev_frames = None;
			}
			if !out.reset {
				// Stop at the first missing/inactive field, including a map change.
				let hand = |pts: &[WfxPoint]| pts.iter().find(|p| p.tag == super::look_lash::TAG).map(|p| p.id);
				let owner = hand(&out.cur);
				for age in 1..=6 {
					let Some(k) = cur.checked_sub(age) else { break };
					if self.inactive.contains(&k) { break; }
					let Some((_, points)) = self.hist.iter().rev().find(|e| e.0 == k) else { break };
					if owner.is_none() || hand(points) != owner { break; }
					let Some(path) = super::look_lash::path(points) else { break };
					out.lash.push((age, path));
				}
			}
			if self.accepts.contains(&cur) {
				let count = out.cur.len();
				let firing = self.views.iter().find(|(k, v)| *k == cur && v.firing).map(|(_, v)| v.tip);
				use super::exposure::{emitter, Emitter};
				// Retail draws the individual sparks of a discharge as pairs of
				// triangles. They aren't independent orange rockets. Match both
				// ends against the measured path even after the muzzle expires.
				let covered = |p: &WfxPoint, q: &WfxPoint| {
					let radius = match emitter(q.tag) {
						Emitter::Arc => 2.15,
						Emitter::Salvo => 1.35,
						Emitter::Lash => 0.55,
						_ => 0.70,
					};
					let (centre, half) = super::lamp::span(q.pos, q.to.unwrap_or(q.pos));
					super::lamp::dist(centre, half, p.pos) < radius
						|| p.to.is_some_and(|x| super::lamp::dist(centre, half, x) < radius)
				};
				let salvo = out.cur.iter().any(|q| emitter(q.tag) == Emitter::Salvo);
				for p in &self.overlay {
					if !out.reset && self.arcs.iter().rev().any(|(k, q)| cur.wrapping_sub(*k) <= ARC_FIELDS && covered(p, q)) {
						continue;
					}
					// Boosters leave paired triangles behind the current motor.
					// A flash there is not another hit or another moving head.
					if salvo && !out.reset && self.hist.iter().rev()
						.filter(|(k, _)| (1..=3).contains(&cur.wrapping_sub(*k)))
						.any(|(_, pts)| pts.iter().any(|q| emitter(q.tag) == Emitter::Salvo && covered(p, q))) {
						continue;
					}
					// The hand already has a kit core and light. Its world-layer
					// streaks can otherwise spawn several extra flashes over the
					// player during a swing or a close-packed missile launch.
					if firing.is_some_and(|tip| (0..3).map(|k| (p.pos[k]-tip[k]).powi(2)).sum::<f32>() < 1.65*1.65) {
						continue;
					}
					if !out.cur[..count].iter().any(|q| covered(p, q)) {
						out.cur.push(*p);
					}
				}
			}
			self.read = Some(cur);
		}
		self.overlay.clear();
		out
	}
}

fn lerp(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
	std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t)
}

impl Pair {
	pub(crate) fn note(&mut self, frames: u32, points: &[WfxPoint]) {
		if self.frames != Some(frames) {
			std::mem::swap(&mut self.prev, &mut self.cur);
			self.prev_frames = self.frames;
			self.frames = Some(frames);
		}
		self.cur.clear();
		self.cur.extend_from_slice(points);
	}

	/// The newest field's points drawn at the smoothing's `alpha` (1.0 = the newest field): a point the older field also had (same tag
	/// and id, at most `GAP` fields before) is placed between its two places; a new one stands where it is.
	#[cfg(test)]
	pub(crate) fn blended(&self, alpha: f32, out: &mut Vec<WfxPoint>) {
		self.blend_with(alpha, out, &mut std::collections::HashMap::new());
	}

	pub(crate) fn blend_with(&self, alpha: f32, out: &mut Vec<WfxPoint>, index: &mut std::collections::HashMap<(u8, u32), usize>) {
		out.clear();
		let near = match (self.prev_frames, self.frames) {
			(Some(a), Some(b)) => b.wrapping_sub(a) <= GAP && b != a,
			_ => false,
		};
		index.clear();
		let indexed = near && alpha < 1. && self.prev.len() >= 32;
		if indexed {
			for (i, p) in self.prev.iter().enumerate() { index.entry((p.tag, p.id)).or_insert(i); }
		}
		for c in &self.cur {
			let old = if indexed {
				index.get(&(c.tag, c.id)).map(|&i| &self.prev[i])
			} else if near && alpha < 1. {
				self.prev.iter().find(|p| p.tag == c.tag && p.id == c.id)
			} else { None };
			out.push(match old {
				Some(p) => {
					let mut q = WfxPoint { pos: lerp(p.pos, c.pos, alpha),
						to: c.to.map(|t| p.to.map_or(t, |pt| lerp(pt, t, alpha))), ..*c };
					super::look_ry3no::pose(p, c, &mut q, alpha);
					super::look_rift::smooth(p, &mut q, alpha);
					q
				}
				None if near && alpha < 1. => self.growing_span(c, alpha),
				None => *c,
			});
		}
	}

	// The first strip has no earlier strip ID. Grow it from the previous
	// head, and grow each new oldest span from the former tail.
	fn growing_span(&self, c: &WfxPoint, t: f32) -> WfxPoint {
		let Some(end) = c.to else { return *c };
		let nitro = super::look_shock_nitro::wake_tags().filter(|x| x.0 == c.tag);
		let storm = super::look_storm::wake_tags().filter(|x| x.0 == c.tag);
		let (tag, id, first, reverse) = if let Some((_, tag)) = nitro {
			(tag, c.id / 16, c.id % 16 == 0, true)
		} else if let Some((_, tag)) = storm {
			(tag, c.id / 32, c.id % 32 == 1, false)
		} else { return *c };
		if first {
			if let Some(p) = self.prev.iter().find(|p| p.tag == tag && p.id == id) {
				return WfxPoint { pos: lerp(p.pos, c.pos, t), to: Some(lerp(p.pos, end, t)), ..*c };
			}
		} else if let Some(p) = self.prev.iter().find(|p| p.tag == c.tag && p.id.checked_add(1) == Some(c.id)) {
			let knot = if reverse { p.pos } else { p.to.unwrap_or(p.pos) };
			return WfxPoint { pos: lerp(knot, c.pos, t), to: Some(lerp(knot, end, t)), ..*c };
		}
		*c
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn pt(tag: u8, id: u32, x: f32) -> WfxPoint {
		WfxPoint { tag, id, pos: [x, 0.0, 0.0], to: None, rgb: None, normal: None }
	}

	#[test]
	fn points_pair_by_tag_and_id_and_blend() {
		let mut p = Pair::default();
		p.note(10, &[pt(1, 5, 0.0), pt(2, 5, 100.0)]);
		p.note(11, &[pt(2, 5, 110.0), pt(1, 5, 10.0)]);
		let mut out = Vec::new();
		p.blended(0.25, &mut out);
		assert_eq!(out[0].pos[0], 102.5);
		assert_eq!(out[1].pos[0], 2.5);
		p.blended(1.0, &mut out);
		assert_eq!(out[1].pos[0], 10.0, "alpha 1 = the newest field");
	}

	#[test]
	fn a_new_id_is_not_blended() {
		let mut p = Pair::default();
		p.note(10, &[pt(1, 5, 0.0)]);
		p.note(11, &[pt(1, 6, 10.0)]);
		let mut out = Vec::new();
		p.blended(0.5, &mut out);
		assert_eq!(out, vec![pt(1, 6, 10.0)]);
	}

	#[test]
	fn the_same_field_again_replaces_and_old_fields_do_not_blend() {
		let mut p = Pair::default();
		p.note(10, &[pt(1, 5, 0.0)]);
		p.note(11, &[pt(1, 5, 10.0)]);
		p.note(11, &[pt(1, 5, 20.0)]);
		assert_eq!(p.prev_frames, Some(10));
		let mut out = Vec::new();
		p.blended(0.5, &mut out);
		assert_eq!(out[0].pos[0], 10.0);
		p.note(30, &[pt(1, 5, 40.0)]);
		p.blended(0.5, &mut out);
		assert_eq!(out[0].pos[0], 40.0, "19 fields apart: drawn where it is");
	}

	#[test]
	fn delayed_presentation_uses_the_displayed_pair() {
		let mut f = feed(&[40, 41, 42, 43, 44]);
		f.displayed = Some(41);
		let first = f.take();
		assert_eq!((first.prev_frames, first.frames), (Some(40), Some(41)));
		f.displayed = Some(43);
		let next = f.take();
		assert_eq!((next.prev_frames, next.frames), (Some(42), Some(43)));
		assert_eq!(next.lost.iter().map(|p| p.0).collect::<Vec<_>>(), vec![42]);
		f.displayed = Some(43);
		assert!(f.take().lost.is_empty());
		assert_eq!(f.take().frames, Some(44));
		f.displayed = Some(50);
		assert_eq!(f.take().frames, None);
	}

	fn feed(fields: &[u32]) -> Feed {
		let mut f = Feed::default();
		for &k in fields {
			f.push(k, &[pt(1, k, 0.0)]);
		}
		f
	}

	/// [b136 W4] RV135 m1: a render that skips fields still hands each skipped field's points once (build 135 kept only two fields).
	#[test]
	fn a_skipped_field_reaches_the_reader_once() {
		let mut f = feed(&[8, 9, 10]);
		assert!(f.take().lost.is_empty(), "the first read hands no older field");
		for k in [11, 12, 13, 14] {
			f.push(k, &[pt(1, k, 0.0)]);
		}
		let got = f.take();
		assert_eq!(got.frames, Some(14));
		assert_eq!(got.lost.iter().map(|e| e.0).collect::<Vec<_>>(), vec![11, 12, 13]);
		assert!(f.take().lost.is_empty(), "handed once");
	}

	/// [b136 W4] A render faster than the game (the previous field pushed first, then the newest, as `shown` does): no doubling.
	#[test]
	fn a_fast_render_hands_nothing_twice() {
		let mut f = feed(&[10, 11]);
		assert!(f.take().lost.is_empty());
		for _ in 0..3 {
			f.push(10, &[pt(1, 10, 0.0)]);
			f.push(11, &[pt(1, 11, 0.0)]);
			assert!(f.take().lost.is_empty());
		}
		f.push(11, &[pt(1, 11, 0.0)]);
		f.push(12, &[pt(1, 12, 0.0)]);
		assert!(f.take().lost.is_empty(), "one field forward: the old one was read");
	}

	/// [b136 W4] A counter that went back (a new world) or jumped far hands no stale fields.
	#[test]
	fn a_new_world_hands_no_old_fields() {
		let mut f = feed(&[494, 495, 496, 497, 498, 499, 500, 501]);
		f.take();
		f.push(3, &[pt(1, 3, 0.0)]);
		f.displayed = Some(3);
		let first = f.take();
		assert_eq!(first.frames, Some(3));
		assert!(first.lost.is_empty() && first.prev.is_empty());
		f.push(100_003, &[pt(1, 9, 0.0)]);
		assert!(f.take().lost.is_empty(), "past GAP");
	}

	#[test]
	fn full_ring_rewind_and_indexed_redraw() {
		let mut f = feed(&[93, 94, 95, 96, 97, 98, 99, 100]);
		f.take();
		f.push(92, &[pt(1, 1, 0.)]);
		f.displayed = Some(92);
		let first = f.take();
		assert_eq!(first.frames, Some(92));
		assert!(first.reset && first.lost.is_empty() && first.prev.is_empty());
		let mut p = Pair::default();
		let prev: Vec<_> = (0..96).map(|id| pt(32, id, id as f32)).collect();
		let cur: Vec<_> = (0..96).rev().map(|id| pt(32, id, id as f32 + 1.)).collect();
		p.note(10, &prev);
		p.note(11, &cur);
		let mut out = Vec::new();
		p.blended(0.25, &mut out);
		assert!(out.iter().all(|q| q.pos[0] == q.id as f32 + 0.25));
	}

	#[test]
	fn beam_ends_blend_too() {
		let mut p = Pair::default();
		p.note(1, &[WfxPoint { to: Some([0.0; 3]), ..pt(3, 1, 0.0) }]);
		p.note(2, &[WfxPoint { to: Some([4.0, 0.0, 0.0]), ..pt(3, 1, 0.0) }]);
		let mut out = Vec::new();
		p.blended(0.5, &mut out);
		assert_eq!(out[0].to, Some([2.0, 0.0, 0.0]));
	}
}
