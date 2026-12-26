//! [PC] The whole picture without the game's HUD (gsfull/beside.rs): of what the processor draws after the world, the pieces the pack's rule
//! does not know as part of the scene are left out. What works on the frame itself always stays: copies of a buffer, the small buffers of the
//! glow, masks in the alpha.
use super::super::zlayer;
use super::{Gs, Vtx};
use crate::retail_layer::Policy;

/// What `Gs` keeps for it.
#[derive(Default)]
pub(super) struct Strip {
	/// This GS draws beside another one that serves the shared texture wishes.
	pub on: bool,
	pub own: Option<Policy>,
	/// The shown picture's width in 64 pixels.
	width: u32,
}

impl Gs {
	pub(in crate::gsfull) fn beside(&mut self, own: Option<Policy>, width: u32) {
		self.strip = Strip { on: true, own, width };
	}

	/// The buffer the last prim went into, if it is as wide as the shown picture: (block, width, 0, 0, w, h) by its scissor.
	pub(in crate::gsfull) fn drawn_into(&self, width: u32) -> Option<crate::gsfine::Shown> {
		let c = ((self.attrs() >> 9) & 1) as usize;
		let (frame, sc) = (self.r[0x4c + c], self.r[0x40 + c]);
		let fbw = (frame >> 16 & 0x3f) as u32;
		(fbw != 0 && fbw == width).then(|| ((frame & 0x1ff) as u32 * 32, fbw, 0, 0, (sc >> 16 & 0x7ff) as u32 + 1, (sc >> 48 & 0x7ff) as u32 + 1))
	}

	/// True: the prim is the HUD's.
	pub(super) fn is_hud_piece(&self, own: Policy, ty: u32, at: u64, vs: &[Vtx; 3]) -> bool {
		let c = ((at >> 9) & 1) as usize;
		let (tex, frame, alpha, test) = (self.r[6 + c], self.r[0x4c + c], self.r[0x42 + c], self.r[0x47 + c]);
		if (frame >> 16 & 0x3f) as u32 != self.strip.width || frame >> 32 & 0xff_ffff == 0xff_ffff {
			return false;
		}
		if at & 0x10 != 0 && self.fb_info.contains_key(&((tex & 0x3fff) as u32)) {
			return false;
		}
		if zlayer::is_dst_alpha_pass(at, alpha) || zlayer::is_frame_filter(at, alpha) || zlayer::is_depth_repack(at, frame, tex, self.r[0x4e + c]) {
			return false;
		}
		!own.keeps(self.path, self.prog, ty, at, vs, &self.r, zlayer::is_layer_draw(self.path, at, test, tex, frame, alpha))
	}
}
