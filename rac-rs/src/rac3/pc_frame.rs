//! [PC] [b16 O3c] The PC side of one redraw, in ONE place for host.rs (R&C2 spreads it over `host/frame_start.rs`,
//! `host/frame.rs`, `host/ov_hold.rs`):
//! - `begin` (top of `redraw`): the options file poll (options.rs), Display mode + Resolution (pc_display.rs), the sharp HUD's
//!   target height for the next GS pictures (`gscap::set_hd_target`, from the picture rectangle in the HUD pass size).
//! - `take_hd` (where a new GS picture is taken; replaces the old `g.clear_retail_hd()` every frame): the sharp HUD picture goes to
//!   `RETAIL_HD_TEX` when it changed (its content number), is kept while no new GS picture arrives, and is dropped when the HUD row
//!   says Original or the capture sent the HUD inside the overlay. hud_layout.rs's keep-whole test runs here on the CPU texels,
//!   before they are moved to the GPU.
//! - `push_hud` (after the `RETAIL_OV_TEX` quad): the sharp HUD's quads (HUD position / HUD scale).
//! - `start_sharp` (lib.rs, before the GS pipe starts): the sharp HUD flag for `ovl_pipe::start_from`.

use crate::addrs::View;
use crate::hud_layout::{self, Opts};
use rac_engine::hud_boxes;
use rac_engine::gscap::{self, Hd};
use rac_engine::viewer::Gpu;

/// What one redraw learnt, kept across redraws by the host (`App` field, `Default`).
#[derive(Default)]
pub struct PcFrame {
	pub sight: crate::aim_hud::Display,
	/// The HUD row in force this redraw (Sharp).
	pub sharp: bool,
	/// The window is fullscreen (after the Display mode sync).
	pub fullscreen: bool,
	/// The content number of the sharp HUD picture on the GPU (0 = none or not stamped).
	seq: u64,
	/// None keeps the entire sharp layer together (menu or no safe gap).
	zone: Option<hud_boxes::Zone>,
	/// [b17 F, RV16 B m4] The HUD position / scale rows are greyed (None = not set yet).
	layout_dim: Option<(bool,bool)>,
}

/// [b17 F, RV16 B m4] R&C3's HUD rows (PAL frame, notes: the sharp HUD needs HD_MIN_PX_PER_ROW window pixels per row).
static GS_PICTURE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn running_picture() -> Option<i32> {
	Some(GS_PICTURE.load(std::sync::atomic::Ordering::Relaxed) as i32)
}

const HUD_ROWS: f32 = 448.0;

/// The HUD position / HUD scale rows do nothing: they act on the sharp HUD picture only, which the capture makes when the HUD row
/// is Sharp and the picture rectangle is `rect_h` >= 2 pixels per HUD row (`gscap::set_hd_target`), and never for the PS2 picture.
/// (HUD Original greys them through the rows' own `SHARP_ONLY`.)
pub fn layout_dead(sharp: bool, rect_h: f32, ps2_picture: bool) -> bool {
	sharp && (ps2_picture || rect_h < HUD_ROWS * gscap::HD_MIN_PX_PER_ROW)
}

/// HUD position / HUD scale do nothing: Modern 3.0 draws its own HUD and follows both rows at every size; the game's HUD follows them only as
/// a sharp picture.
pub fn place_dead(own_hud: bool, sharp: bool, rect_h: f32, ps2_picture: bool) -> bool {
	ps2_picture || !own_hud && (!sharp || layout_dead(sharp, rect_h, ps2_picture))
}

/// lib.rs, before `ovl_pipe::start_from`: the sharp HUD flag; with it the GPU capture is told a window will come and starts early
/// (R&C2 `rac2/host.rs` start).
pub fn start_sharp() -> bool {
	let sharp = crate::options::hud_sharp();
	if sharp {
		gscap::gpu_expect_window();
		gscap::gpu_prestart(|| {});
	}
	sharp
}

/// The size the HUD pass draws at: the window's when an upscaler renders the world smaller (`hud_height` differs from the
/// swap chain's), else the swap chain's.
fn hud_pass_size(hud_h: u32, config: (u32, u32), win: (u32, u32)) -> (u32, u32) {
	if hud_h != config.1 { win } else { config }
}

/// Upload the sharp HUD picture: unstamped pictures always, stamped ones when the number changed.
fn needs_upload(on_gpu: u64, seq: u64) -> bool {
	seq == 0 || seq != on_gpu
}

impl PcFrame {
	/// Top of `redraw`: options poll, Display mode, Resolution, the sharp HUD target. `view` / `aspect` = the host's newest view
	/// and configured shape (the picture rectangle's shape, pc_display.rs); `test` = a hidden test window.
	/// [b18 F3, RV17 B n8] `emu_flip` = F1 shows the emulated PS2 picture (host `shared.emu`): the HUD layout is dead then too.
	pub fn begin(&mut self, g: &mut Gpu, view: Option<&View>, aspect: f32, test: bool, emu_flip: bool) {
		crate::options::poll();
		self.fullscreen = crate::pc_display::sync_display_mode(&g.window, test);
		crate::pc_display::frame(&g.window, self.fullscreen, test);
		self.sharp = crate::options::hud_sharp();
		if !self.sharp && g.has_retail_hd() {
			g.clear_retail_hd();
			self.seq = 0;
		}
		let (w, h) = hud_pass_size(g.hud_height(), (g.config.width, g.config.height), g.win_size());
		let rect = crate::pc_display::picture_rect(w as f32, h as f32, view, aspect);
		// [b76 TX] a texture pack needs the sharp HUD (its textures reach the HUD only there): never below 2 px per row.
		let wide = hud_boxes::wide(rect[2] / rect[3].max(1.0));
		let correct = self.sharp && wide && hud_boxes::square(&crate::options::get());
		let hud_h = gscap::hd_pack_floor(hud_boxes::sharp_height(rect[3].max(0.0), g.win_size().1, HUD_ROWS, correct));
		gscap::set_hd_target(hud_h as u32, self.sharp);
		let ps2 = crate::native::picture() == crate::native::Picture::Gs || emu_flip;
		GS_PICTURE.store(ps2, std::sync::atomic::Ordering::Relaxed);
		static FORCED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
		let framegen_dead = ps2 || g.box_map().is_some() || !rac_engine::viewer::fgen_follow::available_now()
			|| *FORCED.get_or_init(|| std::env::var("RAC_FG").is_ok_and(|s| !s.trim().is_empty()));
		if rac_engine::ui::live::dim("framegen") != framegen_dead {
			rac_engine::ui::live::set_dim("framegen", framegen_dead);
		}
		let dead = place_dead(crate::modern2_style::orbit(), self.sharp, hud_h, ps2);
		// The player must be able to re-enable Square on a small display
		// even when PS2 shape has already released its sharp HUD target.
		let available = hud_boxes::sharp_height(hud_h, g.win_size().1, HUD_ROWS, wide);
		let shape_dead = !wide || !self.sharp || layout_dead(self.sharp, available, ps2);
		if self.layout_dim != Some((dead,shape_dead)) {
			self.layout_dim = Some((dead,shape_dead));
			rac_engine::ui::live::set_dim(crate::opt_rows::KEY_SHAPE, shape_dead);
			rac_engine::ui::live::set_dim(crate::opt_rows::KEY_POS, dead);
			rac_engine::ui::live::set_dim(crate::opt_rows::KEY_SCALE, dead);
		}
	}

	/// A new GS picture was taken: its sharp HUD (`Frame::hd`, moved out) and whether the picture is a frozen menu / has no world.
	pub fn take_hd(&mut self, g: &mut Gpu, hd: Option<Hd>, frozen: bool, no_world: bool) {
		// [b17 F, RV16 B n6] With the HUD row Original an arriving picture goes back to the capture's pool.
		let hd = match hd {
			Some(h) if !self.sharp => {
				gscap::hd_recycle(h.rgba);
				None
			}
			h => h,
		};
		match hd {
			Some(h) => {
				self.zone = if frozen || no_world { None } else { hud_layout::zone(&h.rgba, h.w, h.rows) };
				if needs_upload(self.seq, h.seq) || !g.has_retail_hd() {
					self.seq = h.seq;
					g.set_retail_hd_owned(h.w, h.rows, h.rgba);
				} else {
					gscap::hd_recycle(h.rgba);
				}
			}
			// The overlay holds the whole HUD (Original, or the capture had no sharp picture for this field).
			None => {
				g.clear_retail_hd();
				self.seq = 0;
				self.zone = None;
			}
		}
	}

	/// Compose the two retail planes. In ultrawide mode the outer columns
	/// also carry fades and pause dimming into the side margins.
	pub fn push_retail(&self, g: &mut Gpu, sw: f32, sh: f32, rect: [f32; 4], wide: bool) {
		use rac_engine::viewer::targets::{RETAIL_HD_TEX, RETAIL_OV_TEX};
		g.hud.push(rac_engine::overlay::Quad { tex: RETAIL_OV_TEX, rect, uv: [0.0, 0.0, 1.0, 1.0], colour: [1.0; 4], angle: 0.0, corners: None });
		if wide { g.hud.extend(crate::uw_sides::quads(RETAIL_OV_TEX, sw, sh, rect)); }
		self.push_hud(g, sw, sh, rect);
		let sharp = g.has_retail_hd();
		if wide && sharp { g.hud.extend(crate::uw_sides::quads(RETAIL_HD_TEX, sw, sh, rect)); }
		if crate::debug_keys::hidden() && !crate::menu_keys::paused() {
			g.hud.retain(|q| q.tex != RETAIL_HD_TEX && (sharp || q.tex != RETAIL_OV_TEX));
		}
	}

	/// After the `RETAIL_OV_TEX` quad: the sharp HUD over it, at the same picture rectangle `rect` (`[x, y, w, h]`).
	pub fn push_hud(&self, g: &mut Gpu, sw: f32, _sh: f32, rect: [f32; 4]) {
		if !g.has_retail_hd() {
			return;
		}
		let options = crate::options::get();
		let o = Opts::of(&options);
		let square = hud_boxes::square(&options);
		for q in hud_boxes::compose(sw, rect, self.zone, o.corners, o.scale, square) {
			g.hud.push(q);
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_hud_pass_size_follows_an_upscaler() {
		assert_eq!(hud_pass_size(1080, (1920, 1080), (1920, 1080)), (1920, 1080));
		assert_eq!(hud_pass_size(1440, (1280, 720), (2560, 1440)), (2560, 1440), "upscaled: the window's size");
	}

	#[test]
	fn uploads_only_on_a_new_picture() {
		assert!(needs_upload(0, 0), "unstamped: always");
		assert!(needs_upload(5, 0));
		assert!(needs_upload(5, 6));
		assert!(!needs_upload(6, 6));
	}

	/// [b17 F, RV16 B m4] The layout rows are dead under 896 picture rows (1280x720, the Steam Deck's 1280x800) and in the PS2 picture.
	#[test]
	fn layout_rows_dead_where_no_sharp_picture_is_made() {
		assert!(layout_dead(true, 720.0, false));
		assert!(layout_dead(true, 800.0, false));
		assert!(!layout_dead(true, 1080.0, false));
		assert!(layout_dead(true, 1440.0, true), "PS2 picture");
		assert!(!layout_dead(false, 720.0, false), "Original: the rows' own rule greys them");
	}

	#[test]
	fn a_fresh_frame_state_has_no_hud() {
		let f = PcFrame::default();
		assert!(!f.sharp && !f.whole && f.seq == 0);
	}
}
