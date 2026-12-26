//! Sharp HUD placement. An anamorphic 2D layer has square-pixel proportions
//! at 4:3. Leave the effects, reticle and text below its top boxes untouched.
use crate::overlay::Quad;
use crate::pcopts::PcOptions;
use crate::viewer::targets::RETAIL_HD_TEX;

pub const KEY: &str = "hudshape";

pub fn square(o: &PcOptions) -> bool {
	!o.extra_get(KEY).is_some_and(|s| s.trim().eq_ignore_ascii_case("ps2"))
}

pub fn wide(aspect: f32) -> bool {
	aspect > 4.0 / 3.0 * 1.01
}

/// The sharp layer must exist even on small widescreen displays. A player
/// deliberately reducing the render size on a large display retains that choice.
pub fn sharp_height(pic_h: f32, win_h: u32, rows: f32, correct: bool) -> f32 {
	let least = rows * crate::gscap::HD_MIN_PX_PER_ROW;
	if correct && (win_h as f32) < least { pic_h.max(least) } else { pic_h }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zone { pub width: f32, pub height: f32 }

impl Zone {
	/// The overlay alpha is the fraction showing through. Look both sides
	/// of each cut so bilinear filtering cannot leave a stray line.
	pub fn crossed(self, rgba: &[[u8; 4]], w: u32, rows: u32) -> bool {
		let (w, rows) = (w as usize, rows as usize);
		if w < 4 || rows < 4 || rgba.len() < w * rows { return false; }
		let left = ((self.width * w as f32) as usize).clamp(1, w-1);
		let right = (((1.0-self.width) * w as f32) as usize).clamp(1, w-1);
		let bottom = ((self.height * rows as f32) as usize).clamp(1, rows-1);
		let ink = |x: usize, y: usize| rgba[y*w+x][3] < 0xf0;
		(0..=bottom).any(|y| ink(left-1,y) || ink(left,y) || ink(right-1,y) || ink(right,y))
			|| (0..w).any(|x| ink(x,bottom-1) || ink(x,bottom))
	}
}

fn quad(rect: [f32; 4], uv: [f32; 4]) -> Quad {
	Quad { tex: RETAIL_HD_TEX, rect, uv, colour: [1.0; 4], angle: 0.0, corners: None }
}

pub fn compose(sw: f32, rect: [f32; 4], zone: Option<Zone>, corners: bool, scale: f32, square: bool) -> Vec<Quad> {
	let [rx, ry, rw, rh] = rect;
	let aspect = rw / rh.max(1.0);
	let sx = if square && wide(aspect) { (4.0 / 3.0 / aspect).clamp(0.25, 1.0) } else { 1.0 };
	let Some(z) = zone.filter(|_| corners || (scale-1.0).abs() > 0.0001 || sx != 1.0) else {
		return vec![quad(rect, [0.0, 0.0, 1.0, 1.0])];
	};
	let (zw, zh) = (z.width * rw, z.height * rh);
	let mid = (rw - 2.0 * zw) * sx;
	let (left, right, top) = if corners { (0.0, sw, 0.0) } else { (rx, rx + rw, ry) };
	let (w, h) = (zw * scale * sx, zh * scale);
	vec![
		quad([rx + (rw - mid) * 0.5, ry, mid, zh], [z.width, 0.0, 1.0 - z.width, z.height]),
		quad([rx, ry + zh, rw, rh - zh], [0.0, z.height, 1.0, 1.0]),
		quad([left, top, w, h], [0.0, 0.0, z.width, z.height]),
		quad([right - w, top, w, h], [1.0 - z.width, 0.0, 1.0, z.height]),
	]
}
