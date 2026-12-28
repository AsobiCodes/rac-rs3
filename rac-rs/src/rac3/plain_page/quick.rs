//! Mesh runs usually repeat one GS picture. Cache negative decisions too:
//! the lookup can poll a loader or create a private page on its first call.
use std::collections::HashMap;

pub(super) fn on() -> bool {
	rac_engine::devtune::f32("body_quick", 0.) > 0.5
}

#[derive(Default)]
pub(super) struct Remap {
	last: Option<(u32, Option<u32>)>,
	all: HashMap<u32, Option<u32>>,
}

impl Remap {
	pub(super) fn get(&mut self, key: u32, make: impl FnOnce() -> Option<u32>) -> Option<u32> {
		if let Some((prior, page)) = self.last && prior == key { return page; }
		let page = *self.all.entry(key).or_insert_with(make);
		self.last = Some((key, page));
		page
	}

	pub(super) fn assigned(&self) -> usize {
		self.all.values().flatten().count()
	}
}
