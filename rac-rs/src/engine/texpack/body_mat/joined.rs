//! The last reader can prepare the stacked image without taking either page.
use super::Pixels;
use crate::texpack::hudrepl::Slot;
use crate::viewer::gpu::{pixels, slot_pixels};
use rac_formats::level::Texture;
use std::sync::{Arc, Mutex, OnceLock, Weak};

type Data = OnceLock<Option<Pixels>>;
struct Pair {
	slot: Weak<Slot>,
	data: Weak<Data>,
	at: pixels::Epoch,
}
const LIMIT: usize = (4 << 10) / std::mem::size_of::<Pair>();
static PAIRS: Mutex<Vec<Pair>> = Mutex::new(Vec::new());

pub(super) fn link(slot: &Arc<Slot>, data: &Arc<Data>) {
	if !pixels::enabled("slot_batch") {
		return;
	}
	let Ok(mut pairs) = PAIRS.lock() else { return };
	let at = pixels::epoch();
	pairs.retain(|p| p.at == at && p.slot.strong_count() > 0 && p.data.strong_count() > 0 && p.slot.as_ptr() != Arc::as_ptr(slot));
	if pairs.len() >= LIMIT {
		pairs.remove(0);
	}
	pairs.push(Pair {
		slot: Arc::downgrade(slot),
		data: Arc::downgrade(data),
		at,
	});
}

pub(super) fn data(data: &Arc<Data>) {
	finish(|p| p.data.as_ptr() == Arc::as_ptr(data));
}

pub(in crate::texpack) fn colour(slot: &Arc<Slot>) {
	finish(|p| p.slot.as_ptr() == Arc::as_ptr(slot));
}

fn finish(matches: impl Fn(&Pair) -> bool) {
	if !pixels::enabled("slot_batch") {
		return;
	}
	let Some((at, slot, data)) = PAIRS.lock().ok().and_then(|pairs| {
		let p = pairs.iter().find(|p| p.at == pixels::epoch() && matches(p))?;
		Some((p.at, p.slot.upgrade()?, p.data.upgrade()?))
	}) else {
		return;
	};
	let (Some(img), Some(Some(low))) = (slot.peek(), data.get()) else {
		return;
	};
	let w = img.w as usize;
	if w == 0 || w > 2048 || img.w != img.h || low.len() != w * w || img.rgba.len() != w * w * 4 {
		return;
	}
	let Ok(mut pairs) = PAIRS.lock() else { return };
	let Some(i) = pairs
		.iter()
		.position(|p| p.at == at && p.data.as_ptr() == Arc::as_ptr(&data) && p.slot.as_ptr() == Arc::as_ptr(&slot))
	else {
		return;
	};
	pairs.swap_remove(i);
	drop(pairs);
	let mut rgba = Vec::with_capacity(w * w * 2);
	rgba.extend_from_slice(img.rgba.as_chunks::<4>().0);
	rgba.extend_from_slice(low);
	let t = Texture { w, h: w * 2, rgba };
	if crate::devtune::f32("paint_prime", 0.) > 0.5 && crate::devtune::f32("slot_fast", 0.) > 0.5 {
		slot_pixels::prime(at, &t);
	} else {
		slot_pixels::warm(at, &t);
	}
}
