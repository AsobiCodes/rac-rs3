//! [R3W9] The GS textures of the classes the game DRAWS are kept alive (R&C2's tex_guard.rs without its pack-copy and churn
//! checks). The hole [C: run ck3_09, level 9 field 6109: the wooden crates and the crates in the hall are plain grey in the native
//! picture while the PS2 picture of the same field draws them textured]: scene_draw.rs asks for a class's TEX0 words once, when the
//! class is decoded or its words move. A word no draw used within 3 fields is read AFTER the field (`texreq` holds it unshown: VRAM
//! there holds what the game's texture ring parked) and nothing asked again, so the class was built with the grey stand-in after
//! TEX_WAIT fields and stayed so for good. Here, once per game field: the words of the classes drawn now and not the field before
//! are asked for again (read at their next draw), a few drawn classes in rotation too, and a word that stayed unshown while its
//! class was drawn for RELEASE_FIELDS fields in a row is released (`texreq::show_after`).

use crate::scene::{MobyRec, RamClass};
use rac_engine::gsfull::texreq;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// The VU1 program of the moby draws (scene_draw.rs `MOBY_PROG`).
const MOBY_PROG: u8 = 11;
/// Drawn classes whose words are asked for again per field in rotation.
const SWEEP: usize = 4;
/// Dropped undrawn refresh wants of a drawn class's after-field word before it is shown anyway (R&C2 tex_guard.rs).
const SHOW_AFTER_MISSES: u8 = 3;
/// Fields in a row a class must be drawn with its word unshown before the after-field texels are released.
const RELEASE_FIELDS: u32 = 12;
/// Fields a drawn class's word may stay unshown before the log names it (once per word).
const UNHELD_FIELDS: u32 = 120;

#[derive(Default)]
pub struct Guard {
	/// Class headers drawn the field before, and this field's (swapped).
	drawn: HashSet<u32>,
	now: HashSet<u32>,
	last_field: Option<u64>,
	sweep: usize,
	/// Per drawn word: fields in a row it was not shown by texreq.
	unheld: HashMap<u64, u32>,
	logged: HashSet<u64>,
}

impl Guard {
	/// Once per game field (`frame` runs per redraw: a redraw of the same field returns at once).
	pub fn field(&mut self, field: u64, classes: &[Arc<RamClass>], list: &[MobyRec]) {
		if self.last_field == Some(field) {
			return;
		}
		self.last_field = Some(field);
		self.now.clear();
		self.now.extend(list.iter().map(|m| m.class));
		let drawn: Vec<&Arc<RamClass>> = classes.iter().filter(|c| self.now.contains(&c.hdr) && !c.tex0.is_empty()).collect();
		let n = drawn.len();
		let mut words: HashSet<u64> = HashSet::new();
		for (i, c) in drawn.iter().enumerate() {
			if in_sweep(i, n, self.sweep) || !self.drawn.contains(&c.hdr) {
				c.tex0.iter().for_each(|&t| texreq::want_prog(t, MOBY_PROG));
			}
			words.extend(c.tex0.iter().copied());
		}
		self.sweep = self.sweep.wrapping_add(SWEEP);
		for &t in &words {
			let held = texreq::maybe(t) && texreq::get_versioned(t).is_some();
			let c = self.unheld.entry(t).or_insert(0);
			*c = unheld_step(*c, held);
			if release_due(*c, held) && texreq::show_after(t, SHOW_AFTER_MISSES) {
				*c = 0;
			}
			if *c == UNHELD_FIELDS && self.logged.insert(t) {
				eprintln!("rac3: texture stale TEX0 {t:016x} field {field}: drawn class word asked for, not read for {UNHELD_FIELDS} fields");
			}
		}
		self.unheld.retain(|t, _| words.contains(t));
		std::mem::swap(&mut self.drawn, &mut self.now);
	}
}

/// Is drawn class `i` of `n` in this field's rotation window (`sweep` = the cursor, SWEEP classes wide)?
fn in_sweep(i: usize, n: usize, sweep: usize) -> bool {
	n > 0 && (i + n - sweep % n) % n < SWEEP
}

/// Fields in a row a drawn word was not shown (`held`: texreq shows it now).
fn unheld_step(count: u32, held: bool) -> u32 {
	if held {
		0
	} else {
		count.saturating_add(1)
	}
}

/// May a drawn word's after-field texels be released now (`count`: fields in a row drawn and not shown)?
fn release_due(count: u32, held: bool) -> bool {
	!held && count >= RELEASE_FIELDS
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn unheld_counts_up_and_resets_on_a_read() {
		let mut c = 0;
		for _ in 0..5 {
			c = unheld_step(c, false);
		}
		assert_eq!(c, 5);
		assert_eq!(unheld_step(c, true), 0);
		assert_eq!(unheld_step(u32::MAX, false), u32::MAX);
	}

	#[test]
	fn after_texels_are_released_only_after_drawn_unshown_fields() {
		let mut c = 0;
		for _ in 0..RELEASE_FIELDS - 1 {
			c = unheld_step(c, false);
			assert!(!release_due(c, false));
		}
		c = unheld_step(c, false);
		assert!(release_due(c, false));
		assert!(!release_due(c, true), "a shown word needs no release");
	}

	#[test]
	fn the_rotation_reaches_every_drawn_class() {
		let n = 11;
		let mut hit = vec![0u32; n];
		let mut sweep = 0usize;
		for _ in 0..n {
			for (i, h) in hit.iter_mut().enumerate() {
				*h += u32::from(in_sweep(i, n, sweep));
			}
			sweep += SWEEP;
		}
		assert!(hit.iter().all(|&h| h > 0), "{hit:?}");
		assert!(!in_sweep(0, 0, 0));
		// Fewer drawn classes than the window: each one every field.
		assert!((0..3).all(|i| in_sweep(i, 3, 7)));
	}
}
