//! A thin clear pane worn before a face: a body of its own whose only picture has the key `KEY`, drawn in the see-through round of the regular
//! draw (depth tested, no depth written, before the effects, over water with the other panes) with the look of `visor.wgsl`. It throws no
//! shadow (see-through) and never goes into the ray scene. The game pack makes the body. RAC_TUNE helmet_glass (strength, 0 = none).
use crate::viewer::{Scene, gpu::moby_fire::PropsMaker};
use rac_formats::level::Texture;
use std::sync::{OnceLock, atomic::{AtomicBool, Ordering}};

pub const KEY: u32 = 0x26_7001;
const TEXT: &str = include_str!("visor.wgsl");
static LOADED: AtomicBool = AtomicBool::new(false);

fn power() -> f32 {
	crate::devtune::f32("helmet_glass", 1.).clamp(0., 3.)
}

/// The level shader knows the look, and it is wanted.
pub fn on() -> bool {
	LOADED.load(Ordering::Relaxed) && power() > 0.
}

/// Tells the draw rounds that the body is see-through everywhere; the look takes nothing from it.
pub fn picture() -> Texture {
	Texture { w: 4, h: 4, rgba: vec![[235, 240, 245, 60]; 16] }
}

/// A file of the pack's own, beside the material library.
pub fn file(name: &str) -> Option<Vec<u8>> {
	crate::slim::read(super::profile()?.dir.join(name)).ok()
}

pub(super) fn source(s: &mut String) {
	if ["fn at_family(", "fn st_irradiance(", "fn st_highlights(", "fn st_axis(", "fn st_max(", "fn moby_alpha("].iter().all(|f| s.contains(f)) {
		s.push_str(&TEXT.replace("const VISOR_POWER:f32=1.;", &format!("const VISOR_POWER:f32={:.3};", power())));
		LOADED.store(true, Ordering::Relaxed);
	}
}

/// Posed bodies, bodies cut at the picture's edge.
#[derive(Default)]
pub(in crate::viewer) struct Pane(OnceLock<[wgpu::RenderPipeline; 2]>);

pub(in crate::viewer) fn programs(d: &wgpu::Device, maker: &PropsMaker) -> [wgpu::RenderPipeline; 2] {
	["fs_visor", "fs_visor_flat"].map(|fs| maker.make(d, fs, Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING), false, wgpu::CompareFunction::LessEqual, None))
}

/// The place of the pane's picture in this scene.
pub(in crate::viewer) fn slot(s: &Scene) -> Option<usize> {
	if on() { s.tex_slots.get(&KEY).copied() } else { None }
}

impl Pane {
	pub(in crate::viewer) fn get(&self, d: &wgpu::Device, maker: &PropsMaker, flat: bool) -> &wgpu::RenderPipeline {
		&self.0.get_or_init(|| programs(d, maker))[flat as usize]
	}
}

#[cfg(test)]
mod tests {
	#[test]
	fn the_picture_is_see_through_and_never_writes_depth() {
		assert!(super::picture().rgba.iter().all(|p| (1..186).contains(&p[3])));
	}
}
