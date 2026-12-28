//! A new view cannot borrow a pose or packet owner from a retired camera.
//! Keep the model cache and weapon generations. They follow their own clock.
use crate::native::NativeState;
use rac_engine::viewer::Gpu;
use std::collections::HashMap;

fn enabled() -> bool {
	rac_engine::devtune::f32("scene_retire", 0.) > 0.5
}

/// Called with the native lock after the old picture pin was revoked.
pub(crate) fn history(s: &mut NativeState) {
	if !enabled() { return; }
	s.mobies.clear();
	s.residual.clear();
}

/// Dropping the CPU pose scratch does not retire the two persistent GPU
/// draw lists. Use their existing empty-frame paths until records resume.
pub(super) fn draws(g: &mut Gpu) {
	if !enabled() { return; }
	g.begin_winner_cast();
	g.set_props(None, &HashMap::new(), &HashMap::new(), &(), &[], &[], &[], &[], &[]);
	g.film_body = None;
}
