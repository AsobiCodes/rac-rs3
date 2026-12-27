//! Keep a finished class only when its bindings differ by exclusive texture addresses.
use super::{HashMap, MobyClass, Props, RAM_GROUP, RamClass, WHITE_KEY, texreq};
use rac_engine::viewer::{gpu, studio::equal_bindings};
use rac_formats::mobies::KEY_MASK;

// Match by the original AD slot. A split, merge or permutation can change the next animation frame.
fn addresses(old: &[u32], new: &[u32]) -> Option<Vec<(u32, u32)>> {
	if old.len() != new.len() {
		return None;
	}
	let mut moves = Vec::new();
	for (&a, &b) in old.iter().zip(new) {
		let (x, y) = (a & KEY_MASK, b & KEY_MASK);
		if x == WHITE_KEY || y == WHITE_KEY || (a ^ b) & !KEY_MASK != 0 {
			return None;
		}
		if x == y || moves.contains(&(x, y)) {
			continue;
		}
		if old.iter().any(|k| k & KEY_MASK == y) || new.iter().any(|k| k & KEY_MASK == x) || moves.iter().any(|&(i, j)| i == x || j == y) {
			return None;
		}
		moves.push((x, y));
	}
	Some(moves)
}

impl Props {
	pub(super) fn keep(&mut self, c: &RamClass, last: &[u32], base: &MobyClass, high: Option<&MobyClass>) -> bool {
		let alias = crate::studio::alias(c.hdr);
		if high.is_some() != self.decoded.contains_key(&alias)
			|| self.models.get(&c.hdr) != Some(&c.model)
			|| self.page_wait.iter().any(|w| w.0 == alias)
			|| self.ram_tex.len() >= 0xffff
			|| self.plain.full()
		{
			return false;
		}
		let Some(keys) = self.last_keys.get(&c.hdr) else { return false };
		let Some(moves) = addresses(last, keys) else { return false };
		if moves.is_empty()
			|| c.tex0.iter().any(|&t| {
				let Some(&(key, ver)) = self.ram_tex.get(&t) else { return true };
				texreq::get_versioned(t).is_none_or(|(_, now)| now != ver) || self.pages_open(&[(key, Some(t))])
			}) {
			return false;
		}
		// Other units can still use either end, including a hidden body waiting for its textures.
		if self.last_keys.iter().any(|(&unit, words)| {
			unit != c.hdr
				&& words.iter().any(|k| {
					let k = k & KEY_MASK;
					moves.iter().any(|&(x, y)| k == x || k == y)
				})
		}) {
			return false;
		}

		let mut raw = HashMap::new();
		let mut private = HashMap::new();
		for (unit, class) in [(c.hdr, Some(base)), (alias, high)] {
			let Some(class) = class else { continue };
			let Some(old) = self.decoded.get(&unit) else { return false };
			let Some(pairs) = equal_bindings(old, class, &self.tex) else { return false };
			for (a, b) in pairs {
				if a == b {
					continue;
				}
				if a >> 16 == RAM_GROUP && b >> 16 == RAM_GROUP {
					if !moves.contains(&(a, b)) || !gpu::same_runtime_levels(a, b) {
						return false;
					}
					raw.extend([(a, b), (b, a)]);
				} else {
					let (Some((set, x)), Some((other, y))) = (self.plain.source(a), self.plain.source(b)) else { return false };
					if set != other || !moves.contains(&(x, y)) {
						return false;
					}
					private.extend([(a, b), (b, a)]);
				}
			}
		}
		// Commit together. Versions stay with TEX0. Equal pixels and mip chains stay at their GPU keys.
		self.plain.exchange(&raw, &private);
		if !raw.is_empty() {
			for (key, _) in self.ram_tex.values_mut() {
				if let Some(&other) = raw.get(key) {
					*key = other
				}
			}
			for key in self.last_keys.get_mut(&c.hdr).unwrap() {
				if let Some(&other) = raw.get(&(*key & KEY_MASK)) {
					*key = (*key & !KEY_MASK) | other
				}
			}
		}
		true
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn only_disjoint_one_to_one_moves() {
		assert_eq!(addresses(&[1, 1, 3], &[2, 2, 3]), Some(vec![(1, 2)]));
		assert_eq!(addresses(&[1, 2], &[2, 1]), None);
		assert_eq!(addresses(&[1, 2], &[3, 3]), None);
		assert_eq!(addresses(&[1, 1], &[2, 3]), None);
		assert_eq!(addresses(&[1], &[2 | 1 << 28]), None);
		assert_eq!(addresses(&[WHITE_KEY], &[2]), None);
	}
}
