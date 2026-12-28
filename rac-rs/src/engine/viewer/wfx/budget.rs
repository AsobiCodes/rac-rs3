//! [PC] Weapon effects (b126 B0): the frame budget. The kit's cost is fill (overlapping transparent cards), so every card's covered
//! pixels are estimated on the CPU (its size over its distance at the picture's pixel scale) and `fit` keeps a frame under the pixel
//! budget and the card cap of the Particles quality, dropping the lowest classes first (debris < smoke < sparks < trail < sprite <
//! flash) and, within a class, the farthest first.

use super::parts::{pos_at, Card};

/// Particle counts per quality (1 Low, 2 Medium, 3 High).
pub(crate) fn scale(q: u8) -> f32 {
	match q {
		0 | 1 => 0.25,
		2 => 0.5,
		_ => 1.0,
	}
}

/// Cards a frame.
pub(crate) fn cards_cap(q: u8) -> usize {
	match q {
		0 | 1 => 1024,
		2 => 2048,
		_ => 4096,
	}
}

/// Covered pixels a frame.
pub(crate) fn px_budget(q: u8) -> f32 {
	match q {
		0 | 1 => 4.0e6,
		2 => 8.0e6,
		_ => 16.0e6,
	}
}

/// The pixels a card of `size` m covers at `dist` m: `px_per_m` = pixels of one metre at one metre (picture height / (2 tan(fov / 2))).
pub(crate) fn px_cost(size: f32, dist: f32, px_per_m: f32) -> f32 {
	let s = size * px_per_m / dist.max(0.1);
	s * s
}

fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
	((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// The length a card covers (a segment: its length; a stretched spark: its streak) besides its size.
fn extent(c: &Card, t: f32) -> f32 {
	match c.kind() {
		super::parts::K_SEG => dist([c.p0[0], c.p0[1], c.p0[2]], [c.b[0], c.b[1], c.b[2]]),
		super::parts::K_SPARK => (c.v0[0].powi(2) + c.v0[1].powi(2) + c.v0[2].powi(2)).sqrt() * c.g[0] * (-c.m[1] * (t - c.p0[3]).max(0.0)).exp(),
		_ => 0.0,
	}
}

/// [b134 F1] A card covering at least this share of the picture is a big one (a near blast's fireball, its smoke cloud, a flash):
/// the costliest big card of each class is never dropped by the pixel budget (`fit`).
const BIG_SHARE: f32 = 1.0 / 16.0;

/// Keeps the cards that fit (dead ones go too), in no particular order. `scratch` is kept between frames by the caller; `screen` =
/// the picture's pixels (width x height).
/// [b134 F1] RV133 B M1: a card's cost is capped at the picture (a card never covers more than the screen; the uncapped estimate
/// grew past the whole budget for a near Gravity Bomb / Mini-Nuke cloud and dropped it), and the costliest big card of each class
/// (`BIG_SHARE`) is kept even over the budget (it still counts, so the rest of its class and the lower classes thin out instead):
/// a near blast keeps its fireball and its cloud at every quality and size, also as they grow mid-life. Over-budget fill is bounded
/// by one picture per class.
#[allow(clippy::too_many_arguments)]
#[cfg(test)]
pub(crate) fn fit(cards: &mut Vec<Card>, scratch: &mut Vec<(u32, f32, f32, u32)>, eye: [f32; 3], t: f32, px_per_m: f32, screen: f32, q: u8) {
	fit_reusing(cards, scratch, eye, t, px_per_m, screen, q, &mut Vec::new());
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn fit_reusing(cards: &mut Vec<Card>, scratch: &mut Vec<(u32, f32, f32, u32)>, eye: [f32; 3], t: f32, px_per_m: f32, screen: f32, q: u8, keep: &mut Vec<bool>) {
	scratch.clear();
	let screen = if screen.is_finite() && screen > 0.0 { screen } else { f32::MAX };
	// Per class (index = class, 0..8): the costliest big card by its UNCAPPED cost (several near cards all cap at the screen: the
	// largest on screen wins, a blast's cloud over its puffs), its distance, its index; nearer wins a tie.
	let mut top: [Option<(f32, f32, u32)>; 8] = [None; 8];
	for (i, c) in cards.iter().enumerate() {
		let Some(p) = pos_at(c, t) else { continue };
		let d = if c.g[2] < 0. {
			dist([c.p0[0], c.p0[1], c.p0[2]], eye)
		} else { dist(p, eye) };
		let s = c.size_at(t);
		// Shared ribbon edges have no square end caps. Charge the projected
		// strip area once, independent of how finely the path was divided.
		let raw = if c.kind() == super::parts::K_SEG && c.g[0] < 0. {
			px_cost(s, d, px_per_m) * extent(c, t) / s.max(1e-3)
		} else {
			px_cost(s, d, px_per_m) * (1.0 + extent(c, t) / s.max(1e-3)).min(64.0)
		};
		// [b128 K] RV127 C n4: a card with a NaN place or size would turn the pixel sum NaN and switch the budget off.
		if !d.is_finite() || !raw.is_finite() {
			continue;
		}
		let cost = raw.min(screen);
		let class = c.class();
		if cost >= BIG_SHARE * screen {
			let slot = &mut top[(class as usize).min(7)];
			if slot.is_none_or(|(tr, td, _)| raw > tr || (raw == tr && d < td)) {
				*slot = Some((raw, d, i as u32));
			}
		}
		scratch.push((class, d, cost, i as u32));
	}
	let (cap, budget) = (cards_cap(q), px_budget(q));
	if scratch.len() <= cap && cards.len() <= u32::MAX as usize && crate::viewer::partfx::walk() {
		// In any class order: one pixel covers truncation of each positive
		// cost, another the rounding of its f32 addition below 2^24 pixels.
		// The cast saturates negative costs to zero and oversized ones above
		// the budget. At most 4096 terms, so the integer bound cannot wrap.
		let upper: u64 = scratch.iter().map(|row| u64::from(row.2 as u32) + 2).sum();
		if budget <= 16_777_216. && upper <= budget as u64 {
			// Every valid card survives. Source indices still increase, so
			// compact forward in retain order before the usual depth sort.
			if scratch.len() != cards.len() {
				for (dst, row) in scratch.iter().enumerate() {
					let src = row.3 as usize;
					if src != dst { cards[dst] = cards[src]; }
				}
				cards.truncate(scratch.len());
			}
			return;
		}
	}
	// Highest class first, near before far.
	scratch.sort_unstable_by(|a, b| b.0.cmp(&a.0).then(a.1.total_cmp(&b.1)));
	keep.clear();
	keep.resize(cards.len(), false);
	let (mut n, mut px) = (0usize, 0.0f32);
	for &(class, _, cost, i) in scratch.iter() {
		let is_top = top[(class as usize).min(7)].is_some_and(|x| x.2 == i);
		if n >= cap || (px + cost > budget && !is_top) {
			continue;
		}
		n += 1;
		px += cost;
		keep[i as usize] = true;
	}
	let mut k = keep.iter().copied();
	cards.retain(|_| k.next().unwrap_or(false));
}

/// Stable depth order inside each pass. Index breaks ties without a second sort.
pub(crate) fn sort_far_to_near(cards: &mut [Card], eye: [f32; 3], forward: [f32; 3], t: f32, keys: &mut Vec<(u32, f32, f32, u32)>) -> u32 {
	keys.clear();
	for (i, c) in cards.iter().enumerate() {
		let mut p = pos_at(c, t).unwrap_or(eye);
		if c.g[2] < 0. {
			p.copy_from_slice(&c.p0[..3]);
		} else if c.kind() == super::parts::K_SEG {
			p = std::array::from_fn(|k| 0.5 * (p[k] + c.b[k]));
		}
		let z = (0..3).map(|k| (p[k] - eye[k]) * forward[k]).sum::<f32>();
		keys.push((u32::from(c.g[2] >= 0.), z, 0., i as u32));
	}
	keys.sort_unstable_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.total_cmp(&a.1)).then(a.3.cmp(&b.3)));
	let marks = keys.partition_point(|k| k.0 == 0);
	// Invert destination -> source in the spare first column, then move each card once per swap.
	for dst in 0..keys.len() {
		let src = keys[dst].3 as usize;
		keys[src].0 = dst as u32;
	}
	for i in 0..keys.len() {
		while keys[i].0 as usize != i {
			let dst = keys[i].0 as usize;
			cards.swap(i, dst);
			keys.swap(i, dst);
		}
	}
	marks as u32
}

#[cfg(test)]
mod tests {
	use super::super::parts::{NO_FLOOR, K_SPRITE};
	use super::super::rows::Class;
	use super::*;

	/// A picture so large that no test card is a big one (the plain budget rules).
	const HUGE: f32 = 1.0e12;

	fn card(class: Class, x: f32, size: f32) -> Card {
		Card { p0: [x, 0.0, 0.0, 0.0], v0: [0.0, 0.0, 0.0, 10.0], m: [0.0, 0.0, size, size], b: [0.0, 0.0, 0.0, (K_SPRITE + 32 * class as u32) as f32], g: [0.0, NO_FLOOR, 0.0, 2.0], ..Default::default() }
	}

	#[test]
	fn the_lowest_class_goes_first() {
		// Each card 1000 x 1000 px at 1 m: the Low budget (4 Mpx) keeps four.
		let mut cards: Vec<Card> = [Class::Debris, Class::Flash, Class::Smoke, Class::Spark, Class::Sprite, Class::Trail].iter().map(|&c| card(c, 1.0, 1.0)).collect();
		fit(&mut cards, &mut Vec::new(), [0.0; 3], 1.0, 1000.0, HUGE, 1);
		let mut kept: Vec<u32> = cards.iter().map(|c| c.class()).collect();
		kept.sort();
		assert_eq!(kept, vec![Class::Spark as u32, Class::Trail as u32, Class::Sprite as u32, Class::Flash as u32]);
	}

	#[test]
	fn far_cards_go_before_near_ones() {
		let mut cards = vec![card(Class::Spark, 1.0, 1.0), card(Class::Spark, 1.1, 1.0), card(Class::Spark, 50.0, 1.0)];
		// At 1500 px per m: 2.25 Mpx at 1 m, 1.86 Mpx at 1.1 m, 900 px at 50 m against the Low budget of 4 Mpx.
		fit(&mut cards, &mut Vec::new(), [0.0; 3], 1.0, 1500.0, HUGE, 1);
		let xs: Vec<f32> = cards.iter().map(|c| c.p0[0]).collect();
		assert_eq!(xs, vec![1.0, 50.0], "2.25 + 1.86 Mpx is over 4 Mpx: the second nearest is dropped, the far small one fits");
	}

	#[test]
	fn caps_and_dead_cards() {
		let mut cards: Vec<Card> = (0..5000).map(|i| card(Class::Spark, 100.0 + i as f32, 0.01)).collect();
		cards.push(Card { v0: [0.0, 0.0, 0.0, 0.5], ..card(Class::Flash, 1.0, 0.01) });
		fit(&mut cards, &mut Vec::new(), [0.0; 3], 1.0, 1000.0, HUGE, 3);
		assert_eq!(cards.len(), 4096);
		assert!(cards.iter().all(|c| c.class() == Class::Spark as u32), "the dead flash is gone");
		assert_eq!((cards_cap(2), px_budget(2), scale(2)), (2048, 8.0e6, 0.5));
	}

	/// [b134 F1] RV133 B M1: a card's cost is capped at the picture, and each class's costliest big card stays over the budget.
	#[test]
	fn a_card_costs_at_most_the_screen_and_the_top_big_card_of_a_class_stays() {
		// 1440p: 3.69 Mpx. A 20 m card at 2 m (1028 px per m) would be ~1e8 px uncapped: capped it is one screen and fits Low's 4 Mpx.
		let (screen, ppm) = (2560.0 * 1440.0, 1028.0);
		let mut cards = vec![card(Class::Smoke, 2.0, 20.0)];
		fit(&mut cards, &mut Vec::new(), [0.0; 3], 1.0, ppm, screen, 1);
		assert_eq!(cards.len(), 1, "capped at the screen it fits");
		// 4K (8.3 Mpx) is over Low's whole budget: the class's costliest big card still stays, a second big one of the class goes,
		// and the small far cards of the class thin out (the budget is spent).
		let screen = 3840.0 * 2160.0;
		let mut cards = vec![card(Class::Smoke, 2.0, 20.0), card(Class::Smoke, 3.0, 20.0), card(Class::Smoke, 60.0, 0.5), card(Class::Flash, 2.5, 20.0)];
		fit(&mut cards, &mut Vec::new(), [0.0; 3], 1.0, ppm, screen, 1);
		let kept: Vec<(u32, f32)> = cards.iter().map(|c| (c.class(), c.p0[0])).collect();
		assert_eq!(kept, vec![(Class::Smoke as u32, 2.0), (Class::Flash as u32, 2.5)], "one big card per class, nearer wins the tie");
		// A small card is never kept over the budget.
		let mut cards = vec![card(Class::Spark, 1.0, 3.0), card(Class::Spark, 1.0, 0.2)];
		fit(&mut cards, &mut Vec::new(), [0.0; 3], 1.0, 1000.0, 1.0e9, 1);
		assert_eq!(cards.len(), 1, "9 Mpx: no big card on a 1e9 px picture, over Low's budget: dropped; the 40 kpx one fits");
		assert_eq!(cards[0].size_at(1.0), 0.2);
	}

	#[test]
	fn sorting_is_far_to_near() {
		let mut cards = vec![card(Class::Spark, 1.0, 1.0), card(Class::Spark, 9.0, 1.0), card(Class::Spark, 4.0, 1.0)];
		cards[0].p0[1] = 12.0;
		sort_far_to_near(&mut cards, [0.0; 3], [1., 0., 0.], 1.0, &mut Vec::new());
		assert_eq!(cards.iter().map(|c| c.p0[0]).collect::<Vec<_>>(), vec![9.0, 4.0, 1.0]);
	}
}
