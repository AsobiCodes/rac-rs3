//! Staging storage for the original picture and its depth layers.
//! The icon extractor and private captures still require the original alpha.
use crate::smooth::Smooth;
use rac_engine::gsfull::ovl_pipe::Frame;
use rac_engine::viewer::Gpu;

#[derive(Default)]
pub(super) struct Upload(Vec<[u8; 4]>, Option<(u32, u32)>);

impl Upload {
	fn pixels(&mut self, src: &[u8], overlay: bool) -> &[[u8; 4]] {
		self.0.clear();
		self.0.extend(src.chunks_exact(4).map(|p| [p[0], p[1], p[2], if overlay { 255 - p[3] } else { 0 }]));
		&self.0
	}

	pub(super) fn put(&mut self, g: &mut Gpu, f: &Frame, smooth: &mut Smooth) {
		let _clock = rac_engine::viewer::profile::span("r3_overlay");
		// [PC] The picture on the card shows nothing either: it stays (engine gsfull/gs_lean.rs).
		let empty = f.empty.then_some((f.w, f.h));
		if empty.is_some() && self.1 == empty && g.has_retail_overlay() {
			crate::icons::offer(f.w, f.h, &f.rgba);
			return;
		}
		self.1 = empty;
		if let Some(p) = &f.fine {
			// [PC] The PS2 picture at 2x / 4x, already on the card.
			g.set_retail_overlay_fine(p);
			g.set_retail_overlay_depth(0, 0, None);
			g.set_retail_overlay_fill([0.0; 3]);
			g.set_retail_overlay_front(0, 0, None);
			return;
		}
		let px = self.pixels(&f.rgba, f.overlay);
		g.set_retail_overlay(f.w, f.h, px, Default::default(), false);
		crate::icons::offer(f.w, f.h, &f.rgba); // [b25 I] the retail page's icons for the modern pages
		// [R3W15] The overlay's own depth: effects and orphan objects behind the native world are hidden by it.
		// [b16 O3b] A full PS2 picture gets a zero depth plane so the engine's warp (overlay depth path only) can turn it (smooth.rs).
		let zero = if f.overlay { None } else { smooth.zero_plane(f.w, f.h, crate::options::smoothing()) };
		g.set_retail_overlay_depth(f.w, f.h, Some(&f.depth[..]).filter(|d| f.overlay && !d.is_empty()).or(zero));
		g.set_retail_overlay_fill(if f.overlay { f.fill } else { [0.0; 3] }); // a flash over the whole screen (gs_fill.rs)
		// The pass that brightens the picture under an effect (an explosion's flash disc), and the effects in front of the field's
		// mobies as a layer of their own (engine gsfull/gs_front.rs: fire over a piece of debris, not through it).
		g.set_retail_overlay_boost(f.w, f.h, Some(&f.boost[..]).filter(|b| f.overlay && !b.is_empty()));
		// [b14 S2] What a subtracting blend takes off the native picture (the Rift Inducer core, the level 35 orb): a pass after the overlay.
		g.set_retail_overlay_sub(f.w, f.h, Some(&f.sub[..]).filter(|s| f.overlay && !s.is_empty()));
		g.set_retail_overlay_front(f.w, f.h, f.front.as_ref().filter(|_| f.overlay).map(|p| (&p.rgba[..], &p.depth[..], &p.boost[..])));
	}
}

#[test]
fn overlay_reuse_keeps_original_alpha_and_handles_smaller_frames() {
	let mut buf = Upload::default();
	let data = [1, 2, 3, 0, 4, 5, 6, 255, 7, 8, 9, 97];
	assert_eq!(buf.pixels(&data, true), &[[1, 2, 3, 255], [4, 5, 6, 0], [7, 8, 9, 158]]);
	let cap = buf.0.capacity();
	assert_eq!(buf.pixels(&data[..4], false), &[[1, 2, 3, 0]]);
	assert_eq!(buf.0.capacity(), cap);
	assert!(buf.pixels(&[], true).is_empty());
}
