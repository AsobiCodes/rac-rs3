//! Clip to the actual auxiliary viewport. The projected water and metal
//! rectangles already include the full reach of all distortion and mip taps.
//! Expand them two more pixels to cover rounding and rasterization at edges.
use super::{copy_cull::{self, Frustum}, Scene};
use crate::viewer::{gpuskin, sunshadow::bounds::Aabb};
use std::sync::OnceLock;

pub(super) fn enabled() -> bool {
	static CLIP: OnceLock<bool> = OnceLock::new();
	copy_cull::enabled() && *CLIP.get_or_init(||
		!crate::devtune::turned_off("allcopies"))
}

/// Offset and rescale the four side planes only. The oblique near plane
/// remains the mirror plane. The original slack estimates still bound the
/// error because each new coefficient of w has magnitude at most one.
pub(super) fn view(vp: &[[f32; 4]; 4], colour: &wgpu::TextureView, clip: Option<[u32; 4]>) -> Frustum {
	let mut f = Frustum::new(vp);
	let Some([x, y, w, h]) = clip.filter(|_| enabled()) else { return f };
	let (tw, th) = (colour.texture().width(), colour.texture().height());
	if w == 0 || h == 0 || x.saturating_add(w) > tw || y.saturating_add(h) > th { return f; }
	let edge = |v: u32, size: u32| 2.0 * v as f64 / size as f64 - 1.0;
	let left = edge(x.saturating_sub(2), tw);
	let right = edge(x.saturating_add(w).saturating_add(2).min(tw), tw);
	let top = -edge(y.saturating_sub(2), th);
	let bottom = -edge(y.saturating_add(h).saturating_add(2).min(th), th);
	for (i, factor) in [-left, right, -bottom, top].into_iter().enumerate() {
		let sign = if i & 1 == 0 { 1.0 } else { -1.0 };
		f.planes[i].0 = std::array::from_fn(|j| sign * vp[j][i / 2] as f64 + factor * vp[j][3] as f64);
	}
	f
}

/// Only a skinned model with an up-to-date world bound is eligible.
/// A prompt or missing pose uses the full draw list. This does not change
/// which models cast shadows, which ones animate, or any of their buffers.
pub(super) fn visible(scene: &Scene, s: usize, f: &Frustum) -> bool {
	if !enabled() || scene.props_sj.is_none() || scene.props_inst.len() != scene.slot_runs.len() { return true; }
	let Some((inst, &rad)) = scene.props_inst.get(s).zip(scene.sun_rad.get(s)) else { return true };
	let Some((c, r)) = gpuskin::slot_sphere(inst, rad) else { return true };
	if !r.is_finite() || r < 0.0 || c.iter().any(|x| !x.is_finite()) { return true; }
	let r = r * 1.002 + 0.02;
	!f.rejects(&Aabb { lo: c.map(|x| x - r), hi: c.map(|x| x + r) })
}

