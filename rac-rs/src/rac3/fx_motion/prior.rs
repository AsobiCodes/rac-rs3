//! Recover only display positions. The current sample has already passed
//! through History::push with its real gap, including the ordnance reset.
use super::{Billboard, History, WorldTri, motion};
use crate::fx_smoke::Puffs;
use std::collections::HashMap;

fn candidate(t: &WorldTri) -> bool {
	t.effect && t.additive && !t.replace && !t.zwrite && t.id != 0
}

fn quad(a: Billboard, b: Billboard) -> bool {
	a.centre == b.centre
		&& a.xy.iter().filter(|p| b.xy.contains(p)).count() == 2
		&& b.xy.iter().filter(|p| a.xy.contains(p)).count() == 2
}

impl History {
	pub(crate) fn at_level(&self, field: u64, level: usize) -> bool {
		self.key == Some((field, level as u32))
	}

	pub(crate) fn has_glows(&self) -> bool {
		self.latest.iter().zip(&self.sprites).any(|(t, b)| candidate(t) && b.is_some())
	}

	/// Same texture/blend/depth, UVs, corner distance, nearest and strip
	/// rules as a regular field. Also require stable group sizes and a
	/// complete match throughout. A mixed or pool-owned group stays put.
	pub(crate) fn recover_glows(
		&mut self, mut old: Vec<WorldTri>, boards: Vec<Option<Billboard>>,
		old_pool: &Puffs, new_pool: &Puffs,
	) -> usize {
		self.partners.clear();
		let mut groups = HashMap::<(u64, bool), ([usize; 2], bool)>::new();
		let key = |t: &WorldTri| (t.id, t.depth);
		for (side, (tris, sprites, pool)) in [
			(&old, &boards, old_pool), (&self.latest, &self.sprites, new_pool),
		].into_iter().enumerate() {
			for (i, t) in tris.iter().enumerate().filter(|(_, t)| candidate(t)) {
				let (counts, valid) = groups.entry(key(t)).or_insert(([0; 2], true));
				counts[side] += 1;
				if counts[side] % 2 == 0 { continue; }
				// Every accepted sprite consists of two adjacent halves.
				// An unrelated triangle, clipped strip or missing half falls back.
				*valid &= tris.get(i + 1).is_some_and(|u| candidate(u) && key(t) == key(u))
					&& sprites[i].zip(sprites[i + 1]).is_some_and(|(a, b)|
						quad(a, b) && !pool.contains_key(&a.centre.map(f32::to_bits)));
			}
		}
		for ([a, b], valid) in groups.values_mut() {
			*valid &= *a == *b && *a >= 2 && *a % 2 == 0;
		}
		if groups.values().any(|g| g.1) {
			self.matcher.pair(&old, &self.latest, motion::Selection::Effects, &mut self.partners);
			for (i, t) in self.latest.iter().enumerate().filter(|(_, t)| candidate(t)) {
				let Some((_, valid)) = groups.get_mut(&key(t)) else { continue };
				if !*valid { continue; }
				*valid = self.partners[i].is_some_and(|j| {
					let (Some(a), Some(b)) = (boards[j], self.sprites[i]) else { return false };
					old[j].alpha == t.alpha && (0..3).map(|k| (a.centre[k] - b.centre[k]).powi(2)).sum::<f32>() <= 4.
				});
			}
			for (t, partner) in self.latest.iter().zip(&mut self.partners) {
				if !candidate(t) || !groups.get(&key(t)).is_some_and(|g| g.1) { *partner = None; }
			}
		}
		let paired = self.partners.iter().flatten().count();
		self.older.clear();
		if paired != 0 { self.older.extend(old.iter().map(|t| t.pos)); }
		self.old_sprites = boards;
		old.clear();
		self.spare = old;
		paired
	}
}
