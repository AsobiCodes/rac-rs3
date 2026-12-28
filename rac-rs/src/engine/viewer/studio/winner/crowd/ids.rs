//! Which point of the packet stands for a corner of the mesh on a page, while a body is put in. Nearly every corner lies on one page: its answer
//! stands in a list by the corner's number. Only a corner on several pages needs the table for the others; asking a table for each of the
//! 470,000 corners of a suit took 50 ms. RAC_TUNE cast_flat=0: the table for all.
use std::collections::HashMap;

const NONE: u32 = u32::MAX;

pub(super) struct Ids {
	/// By corner: the first page it was asked for, and its point.
	first: Vec<(u32, u32)>,
	more: HashMap<(u32, u32), u32>,
}

impl Ids {
	pub(super) fn new(corners: usize) -> Self {
		if crate::devtune::f32("cast_flat", 1.) > 0.5 {
			Self { first: vec![(NONE, 0); corners], more: HashMap::new() }
		} else {
			Self { first: Vec::new(), more: HashMap::with_capacity(corners) }
		}
	}
	pub(super) fn get(&self, corner: u32, page: u32) -> Option<u32> {
		match self.first.get(corner as usize) {
			Some(&(p, id)) if p == page => Some(id),
			Some(&(NONE, _)) => None,
			_ => self.more.get(&(corner, page)).copied(),
		}
	}
	/// Reserve the next ID on a miss. The caller either accepts this
	/// corner or discards the entire local pack, including this table.
	#[inline]
	pub(super) fn intern(&mut self, corner: u32, page: u32, next: u32) -> Option<u32> {
		if let Some(s) = self.first.get_mut(corner as usize) {
			if s.0 == page { return Some(s.1); }
			if s.0 == NONE {
				*s = (page, next);
				return None;
			}
		}
		use std::collections::hash_map::Entry;
		match self.more.entry((corner, page)) {
			Entry::Occupied(e) => Some(*e.get()),
			Entry::Vacant(e) => { e.insert(next); None }
		}
	}
	/// Once for each pair that `get` did not know.
	pub(super) fn put(&mut self, corner: u32, page: u32, id: u32) {
		match self.first.get_mut(corner as usize) {
			Some(s) if s.0 == NONE => *s = (page, id),
			_ => {
				self.more.insert((corner, page), id);
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn a_corner_on_two_pages_has_two_points() {
		for mut ids in [Ids { first: vec![(NONE, 0); 3], more: HashMap::new() }, Ids { first: Vec::new(), more: HashMap::new() }] {
			assert_eq!(ids.get(1, 7), None);
			ids.put(1, 7, 0);
			ids.put(1, 9, 1);
			ids.put(2, 9, 2);
			assert_eq!((ids.get(1, 7), ids.get(1, 9), ids.get(2, 9), ids.get(2, 7), ids.get(0, 7), ids.get(5, 7)), (Some(0), Some(1), Some(2), None, None, None));
		}
	}
}
