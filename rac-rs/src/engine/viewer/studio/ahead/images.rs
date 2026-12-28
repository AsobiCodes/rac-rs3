//! The model reader has face indices. Its caller owns the level and GS sources.
use crate::viewer::gpu::pixels;
use rac_formats::{level::Texture, mobies::MobyClass};
use std::sync::{Arc, Mutex, Weak};

pub trait Images: Send + Sync {
	fn visit(&self, class: &MobyClass, read: &mut dyn FnMut(&Texture));
}

type Source = (Weak<MobyClass>, Weak<dyn Images>, pixels::Epoch);
const LIMIT: usize = (6 << 10) / std::mem::size_of::<Source>();
static SOURCES: Mutex<Vec<Source>> = Mutex::new(Vec::new());

pub fn offer(class: &Arc<MobyClass>, owner: Arc<dyn Images>) {
	if !pixels::enabled("cover_batch") && !pixels::enabled("slot_batch") {
		return;
	}
	if let Ok(mut list) = SOURCES.try_lock() {
		if list.len() >= LIMIT {
			list.drain(..LIMIT / 2);
		}
		list.push((Arc::downgrade(class), Arc::downgrade(&owner), pixels::epoch()));
	}
}

pub(super) fn warm(class: &MobyClass) {
	let at = pixels::epoch();
	let source = SOURCES.lock().ok().and_then(|list| {
		list.iter()
			.rev()
			.find(|p| p.2 == at && std::ptr::eq(p.0.as_ptr(), class))
			.and_then(|p| p.1.upgrade())
	});
	if let Some(source) = source {
		prepare(at, class, source.as_ref());
	}
}

pub(super) fn prepare(at: pixels::Epoch, class: &MobyClass, source: &dyn Images) {
	if at != pixels::epoch() || (!pixels::enabled("slot_batch") && !pixels::enabled("cover_batch")) {
		return;
	}
	let _ = pixels::attempt(|| {
		source.visit(class, &mut |t| {
			if at != pixels::epoch() {
				return;
			}
			#[cfg(feature = "scene-winner")]
			let _ = crate::viewer::studio::winner::pages::warm_cover(at, t.w, t.h, &t.rgba);
			crate::viewer::gpu::slot_pixels::warm(at, t);
		})
	});
}
