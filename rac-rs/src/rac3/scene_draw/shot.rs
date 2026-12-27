//! A held picture still has a camera. Its slots and poses belong to that view.
use super::{Gpu, MobyRec, Props, append_on};
use crate::studio::alias;
use rac_engine::view_cull;
use std::collections::{HashMap, HashSet};

pub(super) fn eye(g: &Gpu, staging: bool) -> Option<[f32; 3]> {
	// The studio normally learns the eye in draw, which a hold skips.
	if staging { view_cull::eye().or_else(|| g.studio_viewpoint()) } else { g.studio_viewpoint() }
}

impl Props {
	/// The final mesh already exists while its pages are in flight. The pose cache keys it by Arc.
	pub(super) fn prepare_shells(&self, list: &[MobyRec]) {
		if rac_engine::devtune::f32("film_shell", 1.) <= 0.5 { return }
		for (unit, _, _) in &self.page_wait {
			if let Some(class) = self.decoded.get(unit)
				&& list.iter().any(|m| alias(m.class) == *unit && m.pose.is_some() && m.alpha >= 64 && !m.additive)
			{
				let _ = rac_engine::viewer::pose_cache::lean::form(class);
			}
		}
	}

	/// Does the game draw a weapon now whose pages are still being read?
	fn gear_open(&self, class: u32) -> bool {
		self.gear_wait.iter().any(|w| w.0 == class && self.pages_open(&w.1))
	}

	pub(super) fn settle(&self, field: u64, classes: usize, list: &[MobyRec]) {
		let gear = self.gear_wait.iter().filter(|w| self.gear_open(w.0) && list.iter().any(|m| m.class == w.0 && m.alpha != 0)).count();
		let calm = self.plain.calming() + gear;
		crate::first_picture::settle(field + crate::field_lag::mobies(), classes, self.waiting.len(), self.page_wait.len() + calm, || {
			let mut bodies: HashSet<_> = self.waiting.iter().map(|(c, _)| alias(c.hdr)).collect();
			let missing: HashSet<_> = self.waiting.iter().flat_map(|(c, _)| c.tex0.iter().copied())
				.filter(|&t| super::texreq::get_versioned(t).is_none()).collect();
			let mut pages = HashSet::new();
			for (unit, keys, _) in &self.page_wait {
				bodies.insert(*unit);
				for &(k, t) in keys {
					if self.plain.open(k) || self.file_wait.contains(&k) || t.is_some_and(|t| !self.repl_done.contains(&t)) {
						pages.insert(k);
					}
				}
			}
			(bodies.len(), missing.len() + pages.len() + calm)
		});
	}

	/// Test the actual records after page refresh. Unknown geometry stays on the old gate.
	pub(super) fn visible_ready(&self, list: &[MobyRec], chosen: Option<[f32; 3]>) -> bool {
		let Some(eye) = view_cull::eye() else { return false };
		if chosen != Some(eye) || self.plain.calming() != 0 { return false }
		let cull = view_cull::on();
		let close = 6. * view_cull::zoom();
		let mut seen = false;
		for m in list.iter().filter(|m| m.alpha != 0) {
			let waiting = self.waiting.iter().find(|(w, _)| w.hdr == m.class);
			let Some(c) = waiting.map(|(w, _)| &w.class).or_else(|| self.decoded.get(&m.class)) else { return false };
			let unit = alias(m.class);
			// Keep the same close range as Casting, even at the edge of a long lens.
			let distance = (0..3).map(|k| (eye[k] - m.pos[k]).powi(2)).sum::<f32>().sqrt();
			let radius = c.bsphere[3].abs() * m.scale.abs() / c.scale.abs().max(0.0001);
			if cull && distance >= close && view_cull::aside(m.pos, radius) {
				continue;
			}
			if self.gear_open(m.class) || self.cast.pending(unit) || waiting.is_some() || self.late.iter().any(|c| c.hdr == m.class) {
				return false;
			}
			if !m.additive && m.alpha >= 64 && self.cast.applies(unit, m.addr) {
				if !self.decoded.contains_key(&unit) { return false }
				seen = true;
			} else if !m.additive && m.alpha >= 64 && distance < close && self.cast.has(unit) {
				// A full vertex budget can leave a ready model without a place.
				return false;
			}
		}
		seen
	}

	/// Only limit growth on a redraw already covered by the hold. Leave the full cast and
	/// its place counts intact so the next redraw fills the same slots in record order.
	pub(super) fn stage(&self, shot: &mut crate::first_picture::Draw, ready: bool, list: &[MobyRec]) -> Option<Vec<MobyRec>> {
		if !shot.staging(ready) || self.stale || !append_on() { return None }
		let mut used = HashMap::<u32, usize>::new();
		let mut left = 2;
		let mut staged = Vec::new();
		for m in list {
			let class = m.class;
			let have = self.by_class.get(&class).map_or(0, Vec::len);
			let count = used.entry(class).or_default();
			*count += 1;
			// A temporary base mesh would pay for both inserts before anything is shown.
			if !admit(*count, have, self.cast.pending(alias(class)), self.cast.has(class), &mut left) {
				shot.partial = true;
				continue;
			}
			staged.push(m.clone());
		}
		shot.partial.then_some(staged)
	}
}

fn admit(copy: usize, have: usize, pending: bool, detailed: bool, left: &mut usize) -> bool {
	if copy <= have { return true }
	if pending { return false }
	if !detailed { return true }
	if *left == 0 { return false }
	*left -= 1;
	true
}

#[test]
fn each_new_copy_costs_a_place() {
	let mut left = 2;
	assert!(admit(1, 1, false, true, &mut left));
	assert!(!admit(1, 0, true, false, &mut left));
	assert!(admit(2, 1, false, true, &mut left));
	assert!(admit(3, 1, false, true, &mut left));
	assert!(!admit(4, 1, false, true, &mut left));
	assert!(admit(1, 0, false, false, &mut left));
}
