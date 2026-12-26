//! [PC] Fire on a burning body (`FireKind::Skin`): the game dresses a body set alight in puffs that are born on its bones and drift up. A single
//! column of fire over the body (firefx_burn.rs) would hide it, one flame per puff is a swarm of sprites. Here the young puffs, the ones
//! still on the body, are thinned to a few places a body (`spots`), and each place is a small flame of its own that licks up from there.
//! The size follows the body: places stand further apart and their flames are taller on a big one. The puffs that already left the body
//! draw nothing: our flames rise by themselves. One fire per body goes to the embers and to the lights of the scene.
//! The puffs change places every field, a flame must not: a flame once lit stays (`Lick`), goes along with its body, leans to the puff next to
//! it and dies down when no puff has been near it for a while. Dev knobs (`RAC_TUNE`): burn_skin_h, burn_skin_r,
//! burn_skin_gap, burn_skin_most, burn_skin_light, burn_skin_front, burn_skin_spark.
//! With the fire simulation on a flame is a flipbook tongue (firebook.rs) and the simulation adds its embers: as simulated licks these small
//! flames fell apart into flakes. A flame that stands between the eye and the body is thin (`front`): the body must stay readable.

use super::firefx::{tune, Emit};
use super::firefx_burn::{clusters, Puff};
use super::firefx_grid::dist2;
use super::firefx_vol::{self, Vol};

/// How the flames of one picture are drawn. `wearer`: the place of the one who wears this fire himself; `book`: flipbook tongues go here.
pub(super) struct Look<'a> {
	pub eye: [f32; 3],
	pub wearer: Option<[f32; 3]>,
	pub worn: bool,
	pub book: Option<&'a mut Vec<super::firebook::Spr>>,
}

/// The same for the fire he wears: only the newest puffs, few flames, out at once (a swung tool leaves no cloud), none bigger than this.
const YOUNG_WORN: f32 = 0.85;
const DIE_WORN: f32 = 0.06;
const MOST_WORN: f32 = 7.0;
const GAP_WORN: f32 = 0.34;
/// The middle of him over his feet (m).
const WAIST: f32 = 0.8;

/// The glowing spark one puff in three trails: half side (m) and strength, from the puff's own strength.
pub(super) fn spark(p: &Puff) -> Option<(f32, f32)> {
	let k = tune("burn_skin_spark", 1.0);
	(k > 0.0 && p.slot % 3 == 0).then(|| (0.035 + 0.02 * (p.slot % 7) as f32 / 6.0, (2.0 * k * p.colour[3]).min(1.0)))
}

/// How much of a flame at `at` is left when it stands before the body with the middle `mid`, `r` m across, for `eye`: 1 = all.
fn front(at: [f32; 3], mid: [f32; 3], r: f32, least: f32, eye: [f32; 3]) -> f32 {
	let d: [f32; 3] = std::array::from_fn(|k| mid[k] - eye[k]);
	let a: [f32; 3] = std::array::from_fn(|k| at[k] - eye[k]);
	let far = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).max(1e-3);
	let t = (a[0] * d[0] + a[1] * d[1] + a[2] * d[2]) / far;
	let side = (0..3).map(|k| (a[k] - t * d[k]).powi(2)).sum::<f32>().sqrt();
	let smooth = |x: f32| {
		let x = x.clamp(0.0, 1.0);
		x * x * (3.0 - 2.0 * x)
	};
	// 0 before him, 1 behind him; 0 on the line to him, 1 beside him.
	let (behind, beside) = (smooth((t - 1.0) * far.sqrt() / (0.3 * r) + 0.3), smooth((side / r - 0.6) / 0.7));
	least + (1.0 - least) * behind.max(beside)
}

/// Share of its own first strength a puff must still have to count as on the body: a swung tool leaves whole clouds of old ones behind.
const YOUNG: f32 = 0.62;
/// The strength of a puff at which a body burns in full (the game's puffs start at about a third and fade to nothing).
const FULL: f32 = 0.2;
/// The colour of the fire: the game's puffs are tinted for its own blend, a flame has its own.
const WARM: [f32; 3] = [1.0, 0.52, 0.16];

/// Seconds a flame takes to rise, to die down, and to lean to its puff.
const RISE: f32 = 0.12;
const DIE: f32 = 0.16;
const LEAN: f32 = 0.3;
/// Metres a body's middle may move between two pictures and still be the same body.
const FOLLOW: f32 = 1.5;

/// A flame that stays lit: its foot, how strongly it burns, its own pattern, the body's spacing when it was lit.
struct Lick {
	at: [f32; 3],
	power: f32,
	seed: f32,
	gap: f32,
	tall: f32,
	/// `front` of this picture.
	thin: f32,
}

#[derive(Default)]
pub(super) struct Skin {
	puffs: Vec<Puff>,
	order: Vec<usize>,
	licks: Vec<Lick>,
	/// The strength each pool slot's puff began with, and its strength in the last picture.
	born: std::collections::HashMap<u16, (f32, f32)>,
	/// The bodies' middles in the last picture, and its time.
	mids: Vec<[f32; 3]>,
	at: f64,
	lit: u32,
}

/// One body's fire: the puffs its flames stand at, the space between them, the strength.
struct Body {
	spots: Vec<usize>,
	young: Vec<[f32; 3]>,
	mid: [f32; 3],
	gap: f32,
	fade: f32,
	lo: [f32; 3],
	hi: [f32; 3],
}

/// The places of one body's flames, strongest puffs first, none nearer than `gap` to another.
fn body(p: &[Puff], m: &[usize], young: &[bool], order: &mut Vec<usize>, most: usize, worn: bool) -> Body {
	let top = m.iter().map(|&i| p[i].colour[3]).fold(0.0, f32::max);
	order.clear();
	order.extend(m.iter().copied().filter(|&i| young[i]));
	order.sort_by(|&a, &b| p[b].colour[3].total_cmp(&p[a].colour[3]).then(p[a].slot.cmp(&p[b].slot)));
	let edge = |k: usize, f: fn(f32, f32) -> f32, s: f32| order.iter().map(|&i| p[i].pos[k]).fold(s, f);
	let lo: [f32; 3] = std::array::from_fn(|k| edge(k, f32::min, f32::INFINITY));
	let hi: [f32; 3] = std::array::from_fn(|k| edge(k, f32::max, f32::NEG_INFINITY));
	let long = (0..3).map(|k| hi[k] - lo[k]).fold(0.0, f32::max);
	let gap = (0.17 * long).clamp(0.24, if worn { GAP_WORN } else { 1.2 }) * tune("burn_skin_gap", 1.0);
	let mut spots: Vec<usize> = Vec::new();
	for &i in order.iter() {
		if spots.len() >= most {
			break;
		}
		if spots.iter().all(|&j| dist2(p[i].pos, p[j].pos) >= gap * gap) {
			spots.push(i);
		}
	}
	let young: Vec<[f32; 3]> = order.iter().map(|&i| p[i].pos).collect();
	let mid = std::array::from_fn(|k| young.iter().map(|q| q[k]).sum::<f32>() / young.len().max(1) as f32);
	Body { spots, young, mid, gap, fade: (top / FULL).clamp(0.0, 1.0), lo, hi }
}

impl Skin {
	pub(super) fn add(&mut self, p: Puff) {
		self.puffs.push(p);
	}

	/// The picture's flames at the game time `now` into `out` (at most `room`), one fire a body into `fires` (at most `most_fires` in the
	/// list). Clears the puffs.
	pub(super) fn flush(&mut self, now: f64, room: usize, look: Look<'_>, out: &mut Vec<Vol>, fires: &mut Vec<Emit>, most_fires: usize) {
		let dt = (now - self.at) as f32;
		self.at = now;
		if self.puffs.is_empty() && self.licks.is_empty() {
			self.born.clear();
			self.mids.clear();
			return;
		}
		if !(0.0..1.0).contains(&dt) {
			self.licks.clear();
			self.mids.clear();
		}
		let dt = dt.clamp(0.0, 0.1);
		let bodies = self.bodies(room, look.worn);
		self.follow(&bodies, dt, if look.worn { DIE_WORN } else { DIE });
		self.light(&bodies);
		self.thin(&bodies, &look);
		self.mids = bodies.iter().map(|b| b.mid).collect();
		let (kh, kr) = (tune("burn_skin_h", 1.0), tune("burn_skin_r", 1.0));
		let mut book = look.book;
		for l in self.licks.iter().take(room) {
			let grown = l.tall * (0.35 + 0.65 * l.power);
			let (h, r) = (2.1 * l.gap * kh * grown, 0.5 * l.gap * kr);
			let noise = firefx_vol::noise_of(2.1 * l.gap, 0.5 * l.gap);
			let foot = [l.at[0], l.at[1], l.at[2] - 0.35 * r];
			let flame = firefx_vol::flame_own(foot, h, r, l.seed, l.power * l.thin, WARM, noise);
			let Some(book) = book.as_deref_mut() else {
				out.push(flame);
				continue;
			};
			let (tall, turn) = (1.45 * h, l.seed * 16.0);
			let wide = tall * super::firebook::ASPECT * 1.2 * kr;
			book.push(super::firebook::Spr { a: [foot[0], foot[1], foot[2], tall], b: [wide, turn.fract() * super::firebook::FRAMES as f32, if l.seed < 0.5 { -1.0 } else { 1.0 }, l.power * l.thin], c: [WARM[0], WARM[1], WARM[2], l.seed] });
			out.push(firefx_vol::ember_tongue(flame));
		}
		for b in &bodies {
			if fires.len() < most_fires && b.fade > 0.2 {
				let (w, tall) = ((b.hi[0] - b.lo[0]).max(b.hi[1] - b.lo[1]).max(0.3), (b.hi[2] - b.lo[2]).max(0.3) + 2.1 * b.gap * kh);
				let base = [0.5 * (b.lo[0] + b.hi[0]), 0.5 * (b.lo[1] + b.hi[1]), b.lo[2]];
				fires.push(Emit { base, h: tall, w: w * b.fade * tune("burn_skin_light", 0.5), seed: 0.37 });
			}
		}
		self.puffs.clear();
	}

	/// The flames that stand before the body are thin.
	fn thin(&mut self, bodies: &[Body], look: &Look<'_>) {
		let k = tune("burn_skin_front", 1.0);
		for l in &mut self.licks {
			let least = if look.worn { 0.12 } else { 0.4 };
			let near = bodies.iter().min_by(|a, b| dist2(a.mid, l.at).total_cmp(&dist2(b.mid, l.at)));
			let mid = look.wearer.map(|w| ([w[0], w[1], w[2] + WAIST], 0.8)).or(near.map(|b| (b.mid, (2.0 * b.gap).max(0.5))));
			l.thin = mid.map_or(1.0, |(m, r)| 1.0 - k * (1.0 - front(l.at, m, r, least, look.eye)));
		}
	}

	fn bodies(&mut self, room: usize, worn: bool) -> Vec<Body> {
		let mut born = std::collections::HashMap::new();
		let young: Vec<bool> = self.puffs.iter().map(|p| {
			let a = p.colour[3];
			// A slot whose strength went up holds a new puff.
			let first = self.born.get(&p.slot).filter(|b| a <= b.1 + 0.02).map_or(a, |b| b.0.max(a));
			born.insert(p.slot, (first, a));
			a >= first * if worn { YOUNG_WORN } else { YOUNG }
		}).collect();
		self.born = born;
		let of = clusters(&self.puffs);
		let mut lists: Vec<(usize, Vec<usize>)> = Vec::new();
		for (i, &r) in of.iter().enumerate() {
			match lists.iter_mut().find(|b| b.0 == r) {
				Some(b) => b.1.push(i),
				None => lists.push((r, vec![i])),
			}
		}
		let most = (tune("burn_skin_most", 10.0).min(if worn { MOST_WORN } else { 99.0 }).max(1.0) as usize).min((room / lists.len().max(1)).max(1));
		lists.iter().filter(|(_, m)| m.iter().any(|&i| young[i])).map(|(_, m)| body(&self.puffs, m, &young, &mut self.order, most, worn)).collect()
	}

	/// The lit flames go along with their bodies, lean to the puffs and rise or die down.
	fn follow(&mut self, bodies: &[Body], dt: f32, die: f32) {
		let near = |p: [f32; 3], l: &[[f32; 3]]| l.iter().copied().min_by(|a, b| dist2(*a, p).total_cmp(&dist2(*b, p)));
		for l in &mut self.licks {
			// The step of the body it burns on.
			if let Some(was) = near(l.at, &self.mids) {
				if let Some(b) = bodies.iter().min_by(|a, b| dist2(a.mid, was).total_cmp(&dist2(b.mid, was))).filter(|b| dist2(b.mid, was) < FOLLOW * FOLLOW) {
					(0..3).for_each(|k| l.at[k] += b.mid[k] - was[k]);
				}
			}
			let puff = bodies.iter().filter_map(|b| near(l.at, &b.young).map(|p| (p, b.fade))).min_by(|a, b| dist2(a.0, l.at).total_cmp(&dist2(b.0, l.at)));
			let fed = puff.filter(|p| dist2(p.0, l.at) < l.gap * l.gap);
			let (goal, tau) = match fed {
				Some((p, fade)) => {
					let k = 1.0 - (-dt / LEAN).exp();
					(0..3).for_each(|i| l.at[i] += (p[i] - l.at[i]) * k);
					(fade, if fade > l.power { RISE } else { die })
				}
				None => (0.0, die),
			};
			l.power += (goal - l.power) * (1.0 - (-dt / tau).exp());
			if fed.is_none() && l.power < 0.04 {
				l.power = -1.0;
			}
		}
		self.licks.retain(|l| l.power >= 0.0);
	}

	/// New flames where a body burns and has none.
	fn light(&mut self, bodies: &[Body]) {
		for b in bodies {
			for &i in &b.spots {
				let at = self.puffs[i].pos;
				if self.licks.iter().any(|l| dist2(l.at, at) < b.gap * b.gap) {
					continue;
				}
				self.lit = self.lit.wrapping_add(1);
				let dice = |k: f32| (self.lit as f32 % 4096.0 * k).fract();
				self.licks.push(Lick { at, power: 0.0, seed: dice(0.618_034), gap: b.gap, tall: 0.75 + 0.5 * dice(0.754_877), thin: 1.0 });
			}
		}
		// Two that drifted into one place: the later one goes.
		let mut i = 0;
		while i < self.licks.len() {
			let l = &self.licks[i];
			let (at, near) = (l.at, 0.3 * l.gap);
			if self.licks[..i].iter().any(|o| dist2(o.at, at) < near * near) {
				self.licks.remove(i);
			} else {
				i += 1;
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn plain() -> Look<'static> {
		Look { eye: [0.0, -9.0, 1.0], wearer: None, worn: false, book: None }
	}

	fn burn(s: &mut Skin, shift: f32) {
		for i in 0..60 {
			let up = i >= 40;
			s.born.entry(i as u16).or_insert((0.35, 0.35));
			let pos = [shift + (i % 5) as f32 * 0.2, 0.0, if up { 3.0 + (i - 40) as f32 * 0.1 } else { (i / 5) as f32 * 0.25 }];
			s.add(Puff { pos, size: 0.5, colour: [0.5, 0.6, 0.02, if up { 0.05 } else { 0.35 }], slot: i as u16 });
		}
	}

	#[test]
	fn a_body_wears_few_flames_that_stay_and_then_go_out() {
		let mut s = Skin::default();
		let (mut out, mut fires) = (Vec::new(), Vec::new());
		let mut seeds = Vec::new();
		for k in 0..30 {
			burn(&mut s, k as f32 * 0.05);
			(out, fires) = (Vec::new(), Vec::new());
			s.flush(1.0 + k as f64 * 0.02, 100, plain(), &mut out, &mut fires, 8);
			let now: Vec<u32> = out.iter().map(|v| v.b[1].to_bits()).collect();
			if k == 5 {
				seeds = now;
			} else if k > 5 {
				assert!(seeds.iter().filter(|x| now.contains(x)).count() * 4 >= seeds.len() * 3, "the flames stay");
			}
		}
		assert!((4..=24).contains(&out.len()) && fires.len() == 1);
		assert!(out.iter().all(|v| v.a[2] < 2.3), "nothing over the body");
		for k in 0..100 {
			out.clear();
			s.flush(1.6 + k as f64 * 0.02, 100, plain(), &mut out, &mut fires, 8);
		}
		assert!(out.is_empty(), "out with the last puffs");
	}
}
