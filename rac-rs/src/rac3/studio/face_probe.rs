//! RAC_TUNE=face_probe=1. Relate a film's retail actor to the model picked for its draw.
//! A prepared form on the worker can still be rejected or held for pages on the window.
use super::{Gpu, MobyRec, alias, studio::Casting};
use std::cell::RefCell;
use std::collections::BTreeSet;

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Entry {
	level: usize,
	class: u16,
	unit: u32,
	record: u32,
	key: Option<u64>,
	state: &'static str,
	joints: usize,
}

thread_local! {
	static FACE_CAST: RefCell<BTreeSet<Entry>> = const { RefCell::new(BTreeSet::new()) };
}

pub(super) fn selection(cast: &Casting, g: &Gpu, list: &[MobyRec], active: bool) {
	FACE_CAST.with_borrow_mut(|previous| {
		let mut now = BTreeSet::new();
		for m in list {
			if m.alpha == 0 || m.class != m.hdr { continue }
			// The first encounter's lab coat is class 1965. Keep other film actors
			// as well, so the later outfit is identifiable without assuming its key.
			if m.retail_id != 0x1965 && (!g.fog_film || m.pose.is_none()) { continue }
			let unit = alias(m.class);
			let key = cast.form_key(unit);
			let state = if active && cast.applies(unit, m.addr) && !m.additive && m.alpha >= 64 {
				"detail"
			} else if key.is_none() {
				"no-cast-form"
			} else if cast.pending(unit) {
				"base-pages-pending"
			} else {
				"base"
			};
			now.insert(Entry { level: g.level, class: m.retail_id, unit, record: m.addr, key, state,
				joints: m.pose.as_ref().map_or(0, |p| p.len()) });
		}
		for row in now.difference(previous) {
			let key = row.key.map_or_else(|| "-".to_owned(), |id| format!("{id:016x}"));
			eprintln!("face_probe: level={} t={:.3} class={:04x} record={:#x} alias={:#x} key={key} {} joints={}",
				row.level, g.studio_anchor[3], row.class, row.record, row.unit, row.state, row.joints);
		}
		*previous = now;
	});
}
