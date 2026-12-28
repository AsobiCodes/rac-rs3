//! Estimate peak use before binding the scene. The native output, UI and
//! history survive even if DLSS shrinks the 3D input during a fight.
pub(super) fn enabled() -> bool {
	crate::devtune::f32("vram_fit", 0.) > 0.5
}

pub(super) fn pixels(render: (u32, u32), output: (u32, u32)) -> u64 {
	let area = |(w,h): (u32,u32)| u64::from(w.saturating_mul(h));
	area(render) | (area(output) << 32)
}

pub(super) fn battle_margin(margin: usize, low: usize) -> usize {
	// Two 64 MiB staging pieces can overlap with geometry and weapon uploads.
	// Keep the low-water threshold separate. No change to a manual choice,
	// the emergency retry or the allocation-failure path.
	margin.max(low) + (128 << 20)
}
