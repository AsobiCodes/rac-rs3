//! An address can change while the body keeps its page. Each address still has its own refresh state.
use super::{From, Plain, Set};
use std::collections::HashMap;

impl Plain {
	pub(crate) fn full(&self) -> bool {
		self.pages.len() >= 0xffff
	}

	/// The page's original material slot and set, only for a finished page.
	pub(crate) fn source(&self, key: u32) -> Option<(Set, u32)> {
		let (&at, p) = self.pages.iter().find(|(_, p)| p.key == key)?;
		if !p.turn.done || p.turn.bare || !matches!(p.from, From::Gs(_)) || self.calming.contains_key(&key) {
			return None;
		}
		Some(at)
	}

	/// Keep the old descriptor with the new word. The old word can return or be repainted separately.
	pub(crate) fn exchange(&mut self, raw: &HashMap<u32, u32>, private: &HashMap<u32, u32>) {
		if !private.is_empty() {
			for p in self.pages.values_mut() {
				if let Some(&key) = private.get(&p.key) {
					p.key = key
				}
			}
		}
		if !raw.is_empty() {
			for ((set, key), p) in std::mem::take(&mut self.pages) {
				self.pages.insert((set, raw.get(&key).copied().unwrap_or(key)), p);
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::plain_page::{Page, Turn};

	#[test]
	fn later_paints_follow_the_new_word_only() {
		let mut plain = Plain::default();
		let set = Set::Body(7);
		for (source, key, word) in [(1, 11, 100), (2, 12, 200)] {
			plain.pages.insert((set, source), Page { key, from: From::Gs(word), set, turn: Turn::new(true, false, None), name: None, worn: true });
		}
		plain.exchange(&HashMap::from([(1, 2), (2, 1)]), &HashMap::from([(11, 12), (12, 11)]));
		let page = |word| plain.pages.values().find(|p| matches!(p.from, From::Gs(t) if t == word)).unwrap().key;
		assert_eq!((page(200), page(100)), (11, 12));
		assert_eq!(plain.pages[&(set, 1)].key, 11);
	}
}
