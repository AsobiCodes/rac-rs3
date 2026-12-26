//! Adapt the pack's device and language preferences to the engine's list vendor.
use rac_engine::vendor_page as vp;
use rac_engine::ui::{kit::Scale, prim::Rect};
use rac_engine::viewer::Gpu;
use std::sync::OnceLock;

#[path = "vendor_model.rs"]
pub(crate) mod preview;

static ISO: OnceLock<String> = OnceLock::new();

pub fn disc(iso: &str) {
	if !iso.is_empty() { ISO.get_or_init(|| iso.to_owned()); }
}

/// Capture on the game thread. Missing animation data during a transition
/// must not enter the thumbnail, missing-class or GPU preview caches.
pub(crate) fn armor_pose(ram: &[u8]) {
	preview::armor_pose(ram);
}

#[path = "vendor_queue2.rs"]
mod queue;

pub(crate) fn stage_asset(class:u16) -> Option<(rac_formats::mesh::Mesh,std::collections::HashMap<u32,rac_formats::level::Texture>)> {
	if !preview::ready(class) { return None; }
	let (mut mesh,textures)=queue::selected(class)?;
	for (key,_) in &mut mesh.faces { *key &= rac_formats::mobies::KEY_MASK; }
	Some((mesh,textures))
}

pub fn prepare(classes: impl Iterator<Item = u16>) {
	queue::prepare(classes);
}

pub fn turntable(g: &mut Gpu, class:u16, rect:Rect) -> bool {
	if !preview::ready(class) || !g.ensure_item_preview(class, || queue::selected(class)) { return false; }
	show_model(g,class,rect);
	true
}

pub(crate) fn show_model(g:&mut Gpu, class:u16, rect:Rect) {
	static START: OnceLock<std::time::Instant> = OnceLock::new();
	let t = START.get_or_init(std::time::Instant::now).elapsed().as_secs_f32();
	let r = Scale::fit(g.config.width, g.config.height).to_window(rect);
	let viewport = [r.x, r.y, r.w, r.h];
	rac_engine::overlay::rect(&mut g.hud, viewport, [0.02, 0.055, 0.09, 1.0]);
	g.preview = Some((u32::from(class), viewport, t, None));
}

pub fn page(f: &vp::Facts, look: crate::modern2_pause::Look, ready: bool) -> vp::Built {
	vp::page_with_preview(f, vp::Look { lang: look.lang, device: look.device, glyphs: look.glyphs }, ready)
}
