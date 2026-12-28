//! The optional object pipeline uses the open camera pass. Both attachments
//! stay bound, but only the vector target has writes enabled for objects.
//! Build all matching draw variants together or keep the independent pass.
use super::{Pipes, SHADER};

// Use the very same depth function as fs_motion, including liquid coverage.
// Any missing marker or a developer override keeps the independent passes.
fn source() -> Option<String> {
	if crate::viewer::scene_msaa::msaa() != 1 || std::env::var_os("RAC_WGSL_DIR").is_some() {
		return None;
	}
	let camera = super::super::motion::SHADER;
	let bindings = camera.split_once("// begin motion depth bindings")?.1.split_once("// end motion depth bindings")?.0;
	let depth = camera.split_once("// begin motion depth functions")?.1.split_once("// end motion depth functions")?.0;
	let (before, tail) = SHADER.split_once("// begin object depth")?;
	let after = tail.split_once("// end object depth")?.1;
	Some(format!("{before}// motion_join: sample the level without reading an attachment\n{bindings}{depth}{after}"))
}

pub(super) fn build(device: &wgpu::Device, l_props: &wgpu::BindGroupLayout, separate: &Pipes, mode: f32) -> Option<Pipes> {
	use std::sync::atomic::{AtomicBool, Ordering};
	static REJECTED: AtomicBool = AtomicBool::new(false);
	if mode <= 0.5 || REJECTED.load(Ordering::Acquire) { return None; }
	let src = source()?;
	let result = crate::viewer::pipe_guard::optional(device, "motion join", || {
		Pipes::new(device, l_props, Some(src), separate.fetch_pipe.is_some())
	});
	if result.is_none() { REJECTED.store(true, Ordering::Release); }
	result
}
