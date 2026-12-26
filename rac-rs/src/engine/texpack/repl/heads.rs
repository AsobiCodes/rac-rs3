//! [PC] The sizes of a level's pack files, read before the first of them is loaded (repl.rs `LevelRepl::plan`).
use super::{planned_chain, Item, PlannedChain};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

// Opaque replacements are decoded to RGBA8 even on a BC-capable device.
pub(super) fn measured((key, levels, files, force_opaque): Item<'_>, bc: bool) -> Option<(u32, PlannedChain)> {
	planned_chain(levels, files, bc && !force_opaque).map(|c| (key, c))
}

/// [062 TRAVEL] `measured` of every texture, by several threads: it opens each file of the level, on a cold drive 3 of the 4 s a pack took, and
/// every loader thread waits for the plan. The order is that of `items`.
pub(super) fn measure_all(items: &[Item<'_>], bc: bool, threads: usize) -> Vec<(u32, PlannedChain)> {
	let next = AtomicUsize::new(0);
	let mut all: Vec<(usize, (u32, PlannedChain))> = std::thread::scope(|s| {
		let work = || {
			let mut out = Vec::new();
			loop {
				let i = next.fetch_add(1, Relaxed);
				let Some(&item) = items.get(i) else { return out };
				if let Some(c) = measured(item, bc) { out.push((i, c)); }
			}
		};
		// A thread that does not start leaves its share to the others: the calling one always works.
		let more: Vec<_> = (1..threads).filter_map(|_| std::thread::Builder::new().name("texpack-heads".into()).spawn_scoped(s, work).ok()).collect();
		let mut all = work();
		more.into_iter().for_each(|t| all.extend(t.join().unwrap_or_else(|e| std::panic::resume_unwind(e))));
		all
	});
	all.sort_by_key(|c| c.0);
	all.into_iter().map(|c| c.1).collect()
}
