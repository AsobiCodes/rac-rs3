//! Bodies that carry glows along. fx_ordnance.rs takes a small light that travels 0.15 to 2 m a field for a round in flight. The held
//! N60 breathes faint warm sprites all the time (pool type 59, alpha 1a, saves 0077 and 0082, no round alive, fire timer 0): on a
//! lift, a tram or in a jump they travel with Ratchet and got the head, tail and launch flash of a shot. A light that keeps its
//! place on a moving body is no shot. Ratchet always counts; another body only once it is older than a shot gets, so that a
//! rocket's own light stays its light. RAC_TUNE shot_ride (1 = on).
use crate::scene::MobyRec;
use std::collections::HashMap;

type V = [f32; 3];
/// Fields a body must have been drawn before its lights count as carried.
const AGE: u64 = 75;
/// Reach of Ratchet (his weapon included) and of any other body, m.
const HERO: f32 = 2.5;
const BODY: f32 = 8.;

pub(crate) fn on() -> bool {
	rac_engine::devtune::f32("shot_ride", 1.) > 0.5
}

#[derive(Clone, Copy)]
pub(crate) struct Carrier {
	was: (V, [V; 3]),
	is: (V, [V; 3]),
	reach: f32,
	/// Error allowed, m: several like glows at his weapon can be paired crosswise; a real round leaves it by over a metre a field.
	slack: f32,
}

impl Carrier {
	/// Where a thing fixed to the body, now at `p`, stood one field ago.
	fn before(&self, p: V) -> V {
		let d: V = std::array::from_fn(|k| p[k] - self.is.0[k]);
		let mut q = self.was.0;
		for (now, old) in self.is.1.iter().zip(&self.was.1) {
			let n = now.iter().map(|x| x * x).sum::<f32>().max(1e-6);
			let l = (0..3).map(|k| d[k] * now[k]).sum::<f32>() / n;
			for k in 0..3 {
				q[k] += l * old[k];
			}
		}
		q
	}

	fn carries(&self, from: V, to: V) -> bool {
		let far = |a: V, b: V| (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>().sqrt();
		far(to, self.is.0) < self.reach && far(self.before(to), from) < 0.35 * far(from, to) + self.slack
	}
}

/// Whether the step `from` -> `to` of one field is a body's own movement.
pub(crate) fn rides(all: &[Carrier], from: V, to: V) -> bool {
	all.iter().any(|c| c.carries(from, to))
}

#[derive(Default)]
pub(crate) struct Bodies {
	/// Record -> (class, first field seen, last field seen).
	seen: HashMap<u32, (u32, u64, u64)>,
	/// Scratch only. The indices are rebuilt against the supplied field.
	first: HashMap<(u32, u32), usize>,
	pub now: Vec<Carrier>,
}

impl Bodies {
	/// `old` and `new`: the bodies drawn in the fields `field - 1` and `field`.
	pub fn update(&mut self, field: u64, old: Option<&[MobyRec]>, new: Option<&[MobyRec]>) {
		self.now.clear();
		let Some(new) = new else { return };
		if self.seen.values().any(|s| s.2 > field) {
			self.seen.clear();
		}
		// Avoid building an index for short lists and at spawn when almost
		// every body is still too young to carry a glow.
		let index = old.is_some_and(|l| l.len() >= 64) && new.len() >= 32
			&& rac_engine::devtune::f32("packet_share", 0.) > 0.5;
		let mut queries = 0;
		let hero = new.iter().map(|m| m.addr).filter(|&a| a != 0).min();
		for m in new.iter().filter(|m| m.addr != 0 && m.class == m.hdr) {
			let s = self.seen.entry(m.addr).or_insert((m.hdr, field, field));
			if s.0 != m.hdr || field - s.2 > 5 {
				*s = (m.hdr, field, field);
			}
			s.2 = field;
			let own = Some(m.addr) == hero;
			if !own && field - s.1 < AGE {
				continue;
			}
			let Some(list) = old else { continue };
			queries += 1;
			let previous = if index && queries >= 8 {
				if queries == 8 {
					self.first.clear();
					self.first.reserve(list.len());
					for (i, p) in list.iter().enumerate() {
						// No header filter on old parts. Match find's first hit.
						self.first.entry((p.addr, p.class)).or_insert(i);
					}
				}
				self.first.get(&(m.addr, m.class)).map(|&i| &list[i])
			} else {
				list.iter().find(|p| p.addr == m.addr && p.class == m.class)
			};
			let Some(p) = previous else { continue };
			if p.pos != m.pos || p.rows != m.rows {
				self.now.push(Carrier { was: (p.pos, p.rows), is: (m.pos, m.rows), reach: if own { HERO } else { BODY }, slack: if own { 0.25 } else { 0.03 } });
			}
		}
		self.seen.retain(|_, s| field - s.2 <= 5);
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_glow_on_the_body_rides_and_a_shot_does_not() {
		let r = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
		let c = [Carrier { was: ([0.; 3], r), is: ([0.3, 0., 0.], r), reach: HERO, slack: 0.25 }];
		assert!(rides(&c, [0.5, 0., 1.], [0.81, 0.01, 1.]));
		assert!(!rides(&c, [0.5, 0., 1.], [1.9, 0., 1.]));
		assert!(!rides(&c, [5.5, 0., 1.], [5.8, 0., 1.]));
	}
}
