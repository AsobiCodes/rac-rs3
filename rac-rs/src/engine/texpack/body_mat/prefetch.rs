//! A speculative body arrival must not take the completed page away from
//! the live texture poll. Reuse the body scan only for its own pack snapshot.
use super::{BODIES, Bodies};
use crate::texpack::{Packs, hudrepl::{Slot, State}};
use std::sync::Arc;

pub(crate) fn enabled() -> bool {
	crate::devtune::f32("paint_prefetch", 0.) > 0.5
}

pub(super) fn index(packs: &Arc<Packs>) -> Option<Arc<Bodies>> {
	let scan = BODIES.try_lock().ok()?;
	scan.as_ref().filter(|b| Arc::ptr_eq(&b.packs, packs)).cloned()
}

pub(crate) fn owns(packs: &Arc<Packs>, id: u64) -> bool {
	if enabled() && let Some(scan) = index(packs) {
		return scan.by.contains_key(&id);
	}
	packs.bodies.keys().any(|k| k.0 == id)
}

// Registry lookup handles most evictions. Like layer_repl::read_slot,
// also handle released images and races with eviction after lookup.
pub(super) fn rearm(slot: &Arc<Slot>) {
	if matches!(slot.state(), State::Released | State::Dropped | State::OverBudget) {
		slot.rearm();
	}
}
