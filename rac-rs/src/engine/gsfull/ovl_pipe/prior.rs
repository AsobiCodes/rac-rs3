//! One optional packet sample for hosts that smooth world layers. Never
//! retain a skipped picture's screen planes or a chain of older samples.
use super::{Frame, GsPipe};
use crate::gsfull::layer_tris::LayerTri;

pub struct PriorLayers {
	pub field: u64,
	pub layers: Vec<LayerTri>,
}

#[derive(Default)]
pub(super) struct Slot {
	frame: Option<Frame>,
	prior: Option<PriorLayers>,
	requested: bool,
}

fn live(f: &Frame) -> bool {
	f.overlay && !f.no_world && !f.frozen && !f.layers.is_empty()
}

impl GsPipe {
	/// The request applies until the next take, including when there was
	/// no new picture. Both samples change hands under the same lock.
	pub fn take_with_prior(&self, requested: bool) -> Option<(Frame, Option<PriorLayers>)> {
		let mut slot = self.slot.lock().ok()?;
		slot.requested = requested;
		let frame = slot.frame.take()?;
		let prior = slot.prior.take();
		drop(slot);
		Some((frame, prior.filter(|_| requested)))
	}

	pub(super) fn publish(&self, frame: Frame) {
		let Ok(mut slot) = self.slot.lock() else { return };
		let mut old = slot.frame.take();
		let expired = slot.prior.take();
		if slot.requested && live(&frame) && let Some(prev) = old.as_mut()
			&& prev.field.checked_add(1) == Some(frame.field) && live(prev)
		{
			slot.prior = Some(PriorLayers { field: prev.field, layers: std::mem::take(&mut prev.layers) });
		}
		slot.frame = Some(frame);
		drop(slot);
		drop((expired, old));
	}
}
