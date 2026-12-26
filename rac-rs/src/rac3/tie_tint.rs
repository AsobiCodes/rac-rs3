//! Lamps the game lets pulse or switches (tie records whose colour it sets while the level runs). Setter [C map 8 0x49a3a8 (record, r, g, b)]:
//! the colour / 4 goes into the low six bits of the record's first three words (the places of its sphere), bit 2 of +0x1e is set, and every
//! word of the tie's colours becomes that one colour. Called on map 8 by moby class 3305 (update 0x31d0d8): a cosine between two colours,
//! 0x3c to 0xa0, for a group of ties (the turquoise lamps at the windows). The bit is read of every record on every map.
use rac_engine::viewer::Gpu;
use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

const REC_SIZE: usize = 0x20;
const FLAG_BYTE: usize = 0x1e;
const SET: u8 = 2;

/// Record -> the colour the game gave it (0x80 = the picture's own).
pub type Tints = BTreeMap<usize, [u8; 3]>;

/// This field's tints; `recs` = the tie records (`tie_hide::Reader::records_now`).
pub fn read(recs: Option<&[u8]>) -> Tints {
	recs.unwrap_or(&[]).chunks_exact(REC_SIZE).enumerate().filter(|(_, c)| c[FLAG_BYTE] & SET != 0).map(|(i, c)| (i, [0, 4, 8].map(|k| (c[k] & 63) * 4))).collect()
}

/// Keeps a changed set only.
pub fn note(all: &mut VecDeque<(u64, Arc<Tints>)>, field: u64, now: Tints, keep: usize) {
	if all.back().is_some_and(|x| x.0 >= field) {
		all.clear();
	}
	if all.back().is_none_or(|x| *x.1 != now) {
		all.push_back((field, Arc::new(now)));
		while all.len() > keep {
			all.pop_front();
		}
	}
}

/// Render-thread side: what the engine was told.
#[derive(Default)]
pub struct TieTint {
	seen: Option<Arc<Tints>>,
}

impl TieTint {
	/// `engine` = the engine's index of a tie record.
	pub fn apply(&mut self, g: &mut Gpu, now: Option<&Arc<Tints>>, engine: impl Fn(usize) -> Option<usize>) {
		let Some(now) = now else { return };
		if self.seen.as_ref().is_some_and(|s| Arc::ptr_eq(s, now)) {
			return;
		}
		g.tint_ties(now.iter().filter_map(|(&rec, &c)| Some((engine(rec)?, c))).collect());
		self.seen = Some(now.clone());
	}
}

#[cfg(test)]
mod tests {
	#[test]
	fn the_setters_words() {
		// Map 8, save 0061, record 0x6f: 159.6 185.2 481.7 with 26 in the low bits.
		let mut r = vec![0u8; 0x40];
		r[0x20..0x2c].copy_from_slice(&[0x1a, 0x5c, 0x1f, 0x43, 0xda, 0x23, 0x39, 0x43, 0x5a, 0xf2, 0xf0, 0x43]);
		r[0x3e] = 2;
		let t = super::read(Some(&r));
		assert_eq!(t.into_iter().collect::<Vec<_>>(), vec![(1, [104; 3])]);
	}
}
