//! Only already prepared, fresh runtime slots. No scene builder, active
//! body installer, error scope, direct queue or existing texture writes.
use super::{Gpu, GatedQueue, Ready};
use crate::viewer::gpu::plan64::TextureSet;

pub(super) fn enabled(queue: &GatedQueue) -> bool {
	cfg!(feature = "scene-winner")
		&& crate::devtune::f32("fresh_slots", 0.) > 0.5
		&& crate::devtune::f32("body_ready", 0.) < 0.5
		&& queue.defers_writes()
}

// The pending list owns a texture handle and copies the original pixels.
// Also budget row padding as if wgpu staged every mip separately. Reject
// malformed levels here so their handling stays on the immediate path.
fn cost(r: &Ready, textures: &impl TextureSet, limit: usize) -> Option<usize> {
	let mut total = 0usize;
	let mut next = None;
	let mut level = |w: usize, h: usize, len: usize| {
		if w == 0 || h == 0 || w > limit || h > limit || w.checked_mul(h)? != len
			|| next.is_some_and(|dims| dims != (w, h))
		{
			return None;
		}
		next = Some(if w == 1 && h == 1 { (0, 0) } else { ((w / 2).max(1), (h / 2).max(1)) });
		let pitch = w.checked_mul(4)?.checked_next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as usize)?;
		total = total.checked_add(pitch.checked_mul(h)?)?;
		Some(())
	};
	if let Some(chain) = &r.chain {
		if chain.is_empty() { return None; }
		for t in chain.iter() { level(t.w, t.h, t.rgba.len())?; }
	} else {
		let t = textures.get(&(r.key & crate::mobies::KEY_MASK))?;
		level(t.w, t.h, t.rgba.len())?;
		if r.wrap == 0 {
			for (w, h, rgba) in r.mips.as_ref()?.iter() {
				level(*w as usize, *h as usize, rgba.len())?;
			}
		}
	}
	Some(total)
}

pub(super) fn fits(gpu: &Gpu, ready: &[Ready], textures: &impl TextureSet) -> bool {
	let limit = gpu.device.limits().max_texture_dimension_2d as usize;
	ready.iter().try_fold(0usize, |n, r| n.checked_add(cost(r, textures, limit)?))
		.is_some_and(|bytes| gpu.queue.room_for_writes(bytes))
}
