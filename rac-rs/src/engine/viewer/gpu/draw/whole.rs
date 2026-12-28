//! [061] A picture that is one scene of its own (`viewer/levelup.rs`): the window image is taken and presented as always, but nothing of the
//! level is culled, lit or drawn.
use super::*;

impl Gpu {
	pub(super) fn draw_levelup(&mut self, capture: bool) -> Option<crate::render::Image> {
		// The next picture of the level starts its history again.
		self.upscale.missed_target();
		if crate::splitview::classic() {
			return None;
		}
		let frame = self.acquire_frame(false)?;
		let view = self.rscale_view().or_else(|| self.abox_view()).unwrap_or_else(|| frame.texture().create_view(&Default::default()));
		let (frame, view) = self.frame_sizes_check(Some(frame), view)?;
		let mut enc = self.device.create_command_encoder(&Default::default());
		self.levelup_draw(&mut enc, &view);
		let (sw, sh) = (self.config.width as f32, self.config.height as f32);
		let dt = DrawTarget { late_window: false, frame, view, enc, cuts: super::presenter::Cuts::new(), gi_level: 0, rs: false, fire_rows: None };
		self.frame_finish(dt, sw, sh, capture)
	}
}
