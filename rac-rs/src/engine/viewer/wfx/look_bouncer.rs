//! Renderer-side PAL paths. Only field samples change the history. On each
//! redraw one tag/id blend and one fractional age drive both mesh and lights.
use super::{
	feed::{Pair, WfxPoint},
	lamp::KitLight,
	parts::{Card, NO_FLOOR},
	rows::Class,
};
use std::borrow::Cow;
type V = [f32; 3];
const KIND: u32 = 18;
const HISTORY: usize = 42;
pub(super) const CAP: usize = 2048;
const SLOTS: usize = 56; // reserve eight for the normal kit including the shield
static TAG: std::sync::OnceLock<u8> = std::sync::OnceLock::new();
pub fn register(hand: u8) {
	let _ = TAG.set(hand);
}
pub fn active(tag: u8) -> bool {
	TAG.get().is_some_and(|&i| tag == i || tag == 32 + i || tag == 64 + i)
}

fn sub(a: V, b: V) -> V {
	std::array::from_fn(|i| a[i] - b[i])
}
fn len(v: V) -> f32 {
	v[0].hypot(v[1]).hypot(v[2])
}
fn lerp(a: V, b: V, t: f32) -> V {
	std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}
fn side(a: V, b: V, eye: V) -> V {
	let [x, y, z] = sub(b, a);
	let [u, v, w] = sub(eye, a);
	let h = [y * w - z * v, z * u - x * w, x * v - y * u];
	let d = len(h).max(0.000001);
	h.map(|s| s / d)
}
fn card(p: V, rgb: V, diameter: f32, mode: f32, class: Class, weight: f32) -> Card {
	Card {
		p0: [p[0], p[1], p[2], 0.],
		m: [0., 0., diameter, diameter],
		c0: [rgb[0], rgb[1], rgb[2], weight],
		b: [0., 0., 0., (32 * class as u32 + KIND) as f32],
		g: [mode, NO_FLOOR, 0.28, 1.],
		..Card::default()
	}
}

struct Path {
	id: u32,
	last: u32,
	samples: Vec<V>,
	contact: Option<(u32, f32)>,
	lit: bool,
	retire: Option<u32>,
}

impl Path {
	fn new(id: u32, field: u32) -> Self {
		Self {
			id,
			last: field,
			samples: Vec::with_capacity(HISTORY),
			contact: None,
			lit: false,
			retire: None,
		}
	}

	fn push(&mut self, field: u32, pos: V) {
		self.last = field;
		if let [.., a, b] = self.samples.as_slice() {
			if a[2] > b[2] && b[2] < pos[2] {
				self.contact = field.checked_sub(1).map(|k| (k, b[2]));
			}
		}
		if self.samples.len() == HISTORY {
			self.samples.remove(0);
		}
		self.samples.push(pos);
	}

	fn gain(&self, field: u32, alpha: f32) -> f32 {
		if !self.lit {
			return 0.;
		}
		self.retire
			.map_or(1., |k| (1. - (field.saturating_sub(k) as f32 + alpha) / 4.).clamp(0., 1.))
	}

	// One connected ribbon. Both neighbouring spans share their corner vectors.
	// Trim the head to the PAL sphere and keep a sharp vertex at each reversal.
	fn trail(&self, p: &WfxPoint, eye: V, r: f32, weight: f32, limit: usize, out: &mut Vec<Card>) {
		let n = self.samples.len().saturating_sub(1);
		if n == 0 || limit == 0 {
			return;
		}
		let mut path = [[0.; 3]; HISTORY];
		let mut count = 0;
		let mut prev = p.pos;
		let mut left = r;
		// Reduce samples evenly over time. Within each group, prefer a contact
		// valley over a chord through the ground. Always include the oldest point.
		let stride = n.div_ceil(limit);
		let mut last_bin = usize::MAX;
		for j in (0..n).rev() {
			let b = self.samples[j];
			if count == 0 {
				let d = len(sub(prev, b));
				if d <= left {
					left -= d;
					prev = b;
					continue;
				}
				path[0] = lerp(prev, b, left / d);
				count = 1;
			}
			let valley = j > 0 && self.samples[j - 1][2] > b[2] && b[2] < self.samples[j + 1][2];
			if j / stride == last_bin || (j % stride != 0 && !(valley && j >= stride)) {
				continue;
			}
			if j != 0 && len(sub(path[count - 1], b)) < 0.003 {
				continue;
			}
			last_bin = j / stride;
			if len(sub(path[count - 1], b)) > 0.0001 {
				path[count] = b;
				count += 1;
			}
		}
		if count < 2 {
			return;
		}
		let mut edge = side(path[0], path[1], eye);
		for j in 1..count {
			let a = path[j - 1];
			let b = path[j];
			let end = side(a, path[(j + 1).min(count - 1)], eye);
			let u = 1. - (j - 1) as f32 / (count - 1) as f32;
			let v = 1. - j as f32 / (count - 1) as f32;
			let mut c = card(a, p.rgb.unwrap(), 0.096, 1., Class::Trail, weight);
			c.b[..3].copy_from_slice(&b);
			c.f = [edge[0], edge[1], edge[2], u];
			c.c1 = [end[0], end[1], end[2], v];
			out.push(c);
			edge = end;
		}
	}
}

#[derive(Default)]
pub(super) struct State {
	field: Option<u32>,
	paths: Vec<Path>, // insertion order, oldest first, including across swaps
	bursts: Vec<(u32, V, V)>,
	pub(super) cards: Vec<Card>,
	pub(super) lamps: Vec<KitLight>,
	crowded: bool,
}

impl State {
	pub(super) fn clear(&mut self) {
		self.field = None;
		self.paths.clear();
		self.bursts.clear();
		self.cards.clear();
		self.lamps.clear();
		self.crowded = false;
	}

	pub(super) fn protect(&self, held: u8, centre: V, points: &[WfxPoint]) -> bool {
		let Some(&tag) = TAG.get() else {
			return false;
		};
		held == tag
			|| (!self.paths.is_empty() || !self.bursts.is_empty())
				&& (self.bursts.iter().any(|(_, p, _)| len(sub(centre, *p)) < 3.5)
					|| points.iter().any(|p| p.tag == tag + 32 && len(sub(centre, p.pos)) < 1.25))
	}

	fn sample(&mut self, field: u32, pts: &[WfxPoint], tag: u8) {
		if self.field == Some(field) {
			return;
		}
		if self.field.is_some_and(|k| k.checked_add(1) != Some(field)) {
			self.clear();
		}
		self.field = Some(field);
		self.bursts.retain(|(k, _, _)| field - *k < 36);
		for p in pts {
			let Some(rgb) = p.rgb else { continue };
			if p.tag == tag + 64 {
				self.bursts.push((field, p.pos, rgb));
			} else if p.tag == tag + 32 {
				let path = if let Some(j) = self.paths.iter().position(|v| v.id == p.id) {
					&mut self.paths[j]
				} else {
					self.paths.push(Path::new(p.id, field));
					self.paths.last_mut().unwrap()
				};
				path.push(field, p.pos);
			}
		}
		self.paths.retain(|p| p.last == field);
		self.allocate(field);
	}

	fn allocate(&mut self, field: u32) {
		let cut = self.paths.len().saturating_sub(SLOTS);
		if cut > 0 && !self.crowded {
			eprintln!(
				"[wfx bouncer] field {field} {} bodies, {SLOTS} lamps, fading oldest first",
				self.paths.len()
			);
		}
		self.crowded = cut > 0;
		let mut free = SLOTS;
		for (i, p) in self.paths.iter_mut().enumerate() {
			if i >= cut {
				p.retire = None;
			} else if p.lit {
				let start = *p.retire.get_or_insert(field);
				if field - start >= 4 {
					p.lit = false;
				}
			}
			if p.lit {
				free -= 1;
			}
		}
		for p in self.paths[cut..].iter_mut().rev().filter(|p| !p.lit).take(free) {
			p.lit = true;
		}
	}

	pub(super) fn draw(&mut self, pair: &Pair, shown: &[WfxPoint], alpha: f32, eye: V, q: u8) {
		self.cards.clear();
		self.lamps.clear();
		let (Some(&tag), Some(field)) = (TAG.get(), pair.frames) else {
			return;
		};
		if pair.reset {
			self.clear();
		}
		for (k, pts) in &pair.lost {
			self.sample(*k, pts, tag);
		}
		self.sample(field, &pair.cur, tag);
		let phase = if pair.prev_frames.and_then(|k| k.checked_add(1)) == Some(field) {
			alpha.clamp(0., 1.)
		} else {
			1.
		};
		let count = self.paths.len();
		if count + self.bursts.len() > CAP {
			eprintln!("[wfx bouncer] field {field} {count} heads plus split smoke exceed {CAP}, PAL still drawn");
		}
		let room = CAP.saturating_sub(count + self.bursts.len());
		let limit = (room / count.max(1)).min(match q {
			1 => 16,
			2 => 26,
			_ => HISTORY - 1,
		});
		for path in &self.paths {
			let Some(p) = shown.iter().find(|p| p.tag == tag + 32 && p.id == path.id) else {
				continue;
			};
			let Some(rgb) = p.rgb else { continue };
			let r = if p.normal.is_some() { 0.09 } else { 0.175 };
			let mut gap = 1_f32;
			let mut shared = 1_f32;
			let mut pools = 1_f32;
			for other in shown.iter().filter(|o| o.tag == p.tag && o.id != p.id) {
				let d = sub(p.pos, other.pos);
				let xy = d[0].hypot(d[1]);
				if xy >= 0.001 {
					gap = gap.min(xy);
				}
				if xy < 0.001 {
					pools += 1.;
				}
				shared += (1. - len(d) / (2. * r)).max(0.);
			}
			let hit = path.contact.map_or(0., |(k, _)| {
				let t = field.saturating_sub(k) as f32 - 1. + phase;
				(1. - t / 5.).clamp(0., 1.).powi(2)
			});
			let mut head = card(p.pos, rgb, 6. * r, 0., Class::Sprite, 1. / shared);
			head.f[3] = hit;
			self.cards.push(head);
			path.trail(p, eye, r, shared.recip(), limit, &mut self.cards);
			let fade = path.gain(field, phase);
			if fade > 0. {
				// Top endpoint is precisely the blended centre, including on redraws.
				// A thin world-space capsule reaches down to real scene receivers.
				let [x, y, z] = p.pos;
				// Do not join or widen neighbouring footprints. At the exact split
				// the shared centre gets one pool's worth of energy across all lamps.
				let reach = (gap * 0.48).min(if pools > 1. { 0.09 } else { 0.48 });
				let mut half = if p.normal.is_some() { 1.8 } else { 0.55 };
				if let Some((_, centre)) = path.contact.filter(|_| hit > 0. && p.normal.is_some()) {
					// Hold the lower endpoint just above the turning surface for a highlight.
					let foot = centre - r + (0.28 * reach).min(0.065);
					let contact_half = (0.5 * (z - foot)).clamp(0., half);
					half += (contact_half - half) * (hit * 12.).min(1.);
				}
				let power = (5.2 + hit * 8.8) * fade / pools;
				self.lamps.push(KitLight {
					pos: [x, y, z - half],
					seg: [0., 0., half],
					reach,
					rgb: rgb.map(|c| c * c * power),
				});
			}
		}
		for &(k, pos, rgb) in &self.bursts {
			let age = ((field - k) as f32 + phase) / 36.;
			let mut c = card(pos, rgb, 2.4 + age.sqrt() * 2.2, 2., Class::Smoke, 1.);
			c.f[3] = age;
			self.cards.push(c);
		}
		if self.cards.len() > CAP {
			self.cards.sort_by_key(|c| c.g[0] as u32);
			self.cards.truncate(CAP);
		}
		if count > 0 && crate::devtune::f32("wfx_dump_lamps", 0.) > 0. {
			eprintln!(
				"[wfx bouncer] field {field} phase {phase:.3} bodies {count} lamps {} cards {}",
				self.lamps.len(),
				self.cards.len()
			);
		}
	}
}

pub(super) fn shader(src: Cow<'static, str>) -> Cow<'static, str> {
	let mut s = src.into_owned();
	for (from, to) in [
		(
			"let c = cards[ii];",
			"let c = cards[ii]; if c.b.w % 32. == 18. {return bouncer_vertex(c,vi);}",
		),
		(
			"var tex = vec4<f32>(0.0);",
			"if i.k.z == 18. {return bouncer_air(i,gx,gy);} var tex = vec4<f32>(0.0);",
		),
	] {
		s = s.replacen(from, to, 1);
	}
	s.push_str(concat!("\n", include_str!("bouncer.wgsl")));
	s.into()
}

#[cfg(test)]
mod tests {
	use super::*;
	fn child(id: u32, x: f32, z: f32) -> WfxPoint {
		WfxPoint {
			tag: 49,
			id,
			pos: [x, 0., z],
			to: None,
			rgb: Some([1., 0.63, 0.38]),
			normal: Some([0.; 3]),
		}
	}
	fn redraw(s: &mut State, pair: &Pair, a: f32) {
		register(17);
		let mut shown = Vec::new();
		pair.blended(a, &mut shown);
		s.draw(pair, &shown, a, [0., -5., 1.], 3);
	}
	#[test]
	fn one_phase_for_every_head_and_capsule_including_a_skipped_field() {
		let mut s = State::default();
		let mut pair = Pair::default();
		let row = |x: f32, z: f32| (0..17).map(|id| child(id, x + id as f32, z)).collect::<Vec<_>>();
		pair.frames = Some(20);
		pair.cur = row(0., 2.);
		redraw(&mut s, &pair, 1.);
		pair.lost.push((21, row(0.1, 1.)));
		pair.prev_frames = Some(21);
		pair.prev = row(0.1, 1.);
		pair.frames = Some(22);
		pair.cur = row(0.2, 1.1);
		for alpha in [0.25, 0.75] {
			redraw(&mut s, &pair, alpha);
			pair.lost.clear();
			assert_eq!(s.paths.len(), 17);
			assert_eq!(s.lamps.len(), 17);
			let heads = s.cards.iter().filter(|c| c.g[0] == 0.).collect::<Vec<_>>();
			assert_eq!(heads.len(), 17);
			for (head, lamp) in heads.iter().zip(&s.lamps) {
				for j in 0..3 {
					assert!((head.p0[j] - lamp.pos[j] - lamp.seg[j]).abs() < 0.00001);
				}
				assert!(head.f[3] > 0.);
			}
			assert!((heads[0].p0[0] - (0.1 + alpha * 0.1)).abs() < 0.00001);
			assert_eq!(s.paths[0].samples.len(), 3);
		}
	}
	#[test]
	fn fourth_cluster_keeps_every_head_and_retires_old_lights_first() {
		let mut s = State::default();
		let mut pair = Pair::default();
		for field in 0..9 {
			pair.frames = Some(field);
			pair.cur = (0..if field < 3 { 51 } else { 68 })
				.map(|id| child(id, id as f32, 1.))
				.collect();
			redraw(&mut s, &pair, 1.);
			assert_eq!(s.cards.iter().filter(|c| c.g[0] == 0.).count(), pair.cur.len());
			assert!(s.lamps.len() <= SLOTS);
			if field == 3 {
				assert!(s.paths[0].gain(3, 0.5) < s.paths[12].gain(3, 0.5));
			}
		}
		assert_eq!(s.lamps.len(), SLOTS);
		assert!(s.lamps.iter().all(|l| l.pos[0] >= 12.));
		pair.reset = true;
		pair.cur.clear();
		redraw(&mut s, &pair, 1.);
		assert!(s.lamps.is_empty() && s.cards.is_empty());
	}
}
