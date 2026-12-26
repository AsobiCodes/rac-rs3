//! PAL top HUD zones. The ammo panel can be wider than the health bar
//! and its vertical quick-select strip can extend below the usual row.
//! Only split a sharp HUD if the entire cut lies in transparent space.
use rac_engine::hud_boxes::Zone;
use rac_engine::pcopts::PcOptions;

const STANDARD: Zone = Zone { width: 0.30, height: 0.22 };
const AMMO: Zone = Zone { width: 0.35, height: 0.32 };

#[derive(Debug, PartialEq)]
pub struct Opts { pub corners: bool, pub scale: f32 }

impl Opts {
	pub fn of(o: &PcOptions) -> Self {
		Self { corners: crate::opt_rows::hud_corners(o), scale: crate::opt_rows::hud_scale_pct(o) as f32 / 100.0 }
	}

	#[cfg(test)]
	pub fn is_plain(&self) -> bool { !self.corners && (self.scale - 1.0).abs() < 0.0001 }
}

pub fn zone(rgba: &[[u8; 4]], w: u32, rows: u32) -> Option<Zone> {
	if w < 4 || rows < 4 || rgba.len() < w as usize * rows as usize { return None; }
	[STANDARD, AMMO].into_iter().find(|z| !z.crossed(rgba, w, rows))
}

#[cfg(test)]
mod tests {
	use super::*;
	use rac_engine::viewer::targets::RETAIL_HD_TEX;

	fn crossed(rgba: &[[u8;4]], w: u32, h: u32) -> bool { STANDARD.crossed(rgba,w,h) }

	fn quads(sw: f32, _: f32, rect: [f32;4], o: Opts, whole: bool) -> Vec<rac_engine::overlay::Quad> {
		rac_engine::hud_boxes::compose(sw, rect, (!whole).then_some(STANDARD), o.corners, o.scale, true)
	}

	const CLEAR: [u8; 4] = [0, 0, 0, 255];
	const INK: [u8; 4] = [255, 255, 255, 0];

	fn pic(w: u32, rows: u32, ink: &[(u32, u32, u32, u32)]) -> Vec<[u8; 4]> {
		let mut p = vec![CLEAR; (w * rows) as usize];
		for &(x0, y0, x1, y1) in ink {
			for y in y0..y1 {
				for x in x0..x1 {
					p[(y * w + x) as usize] = INK;
				}
			}
		}
		p
	}

	fn opts(pos: Option<&str>, scale: Option<&str>) -> Opts {
		let mut o = PcOptions::default();
		o.extra_set("hudpos", pos.map(str::to_owned));
		o.extra_set("hudscale", scale.map(str::to_owned));
		Opts::of(&o)
	}

	#[test]
	fn keys_and_defaults() {
		assert_eq!(opts(None, None), Opts { corners: true, scale: 1.0 });
		assert!(opts(Some("4:3"), None).is_plain());
		assert_eq!(opts(Some("corners"), Some("125")), Opts { corners: true, scale: 1.25 });
		assert_eq!(opts(None, Some("300")).scale, 1.5, "clamped");
		assert_eq!(opts(None, Some("x")).scale, 1.0);
	}

	#[test]
	fn boxes_inside_the_zones_are_not_crossed() {
		// 400 x 200: zones x < 120 / x >= 280, y < 44. Health top-left, bolts top-right, a subtitle at the bottom.
		let p = pic(400, 200, &[(10, 10, 100, 30), (300, 8, 390, 40), (100, 170, 300, 190)]);
		assert!(!crossed(&p, 400, 200));
	}

	#[test]
	fn a_menu_across_a_zone_edge_keeps_the_picture_whole() {
		let p = pic(400, 200, &[(40, 20, 360, 180)]);
		assert!(crossed(&p, 400, 200), "a menu panel");
		let p = pic(400, 200, &[(10, 10, 130, 30)]);
		assert!(crossed(&p, 400, 200), "a box wider than the zone");
		let p = pic(400, 200, &[(300, 30, 390, 60)]);
		assert!(crossed(&p, 400, 200), "a box taller than the zone");
		let p = pic(400, 200, &[(0, 0, 400, 25)]);
		assert!(crossed(&p, 400, 200), "a letterbox bar");
		assert!(!crossed(&p[..10], 400, 200), "too short a buffer");
	}

	#[test]
	fn faint_texels_do_not_count() {
		let mut p = pic(400, 200, &[]);
		p[10 * 400 + 120] = [255, 255, 255, 250];
		assert!(!crossed(&p, 400, 200));
		p[10 * 400 + 120] = [255, 255, 255, 200];
		assert!(crossed(&p, 400, 200));
	}

	#[test]
	fn plain_or_whole_is_one_quad() {
		let rect = [240.0, 0.0, 1440.0, 1080.0];
		let q = quads(1920.0, 1080.0, rect, opts(Some("4:3"), None), false);
		assert_eq!(q.len(), 1);
		assert_eq!((q[0].rect, q[0].uv, q[0].tex), (rect, [0.0, 0.0, 1.0, 1.0], RETAIL_HD_TEX));
		assert_eq!(quads(1920.0, 1080.0, rect, opts(Some("corners"), None), true).len(), 1);
	}

	#[test]
	fn corners_move_the_zones_to_the_window_corners() {
		let rect = [240.0, 0.0, 1440.0, 1080.0];
		let q = quads(1920.0, 1080.0, rect, opts(Some("corners"), None), false);
		assert_eq!(q.len(), 4);
		let (zw, zh) = (0.30 * 1440.0, 0.22 * 1080.0);
		// The rest stays in place and the four pieces cover the picture once.
		assert_eq!(q[0].rect, [240.0 + zw, 0.0, 1440.0 - 2.0 * zw, zh]);
		assert_eq!(q[1].rect, [240.0, zh, 1440.0, 1080.0 - zh]);
		assert_eq!(q[2].rect, [0.0, 0.0, zw, zh]);
		assert_eq!(q[3].rect, [1920.0 - zw, 0.0, zw, zh]);
		assert!((q[3].uv[0] - 0.7).abs() < 1e-6 && q[3].uv[2] == 1.0 && (q[3].uv[3] - 0.22).abs() < 1e-6);
	}

	#[test]
	fn the_scale_grows_each_zone_from_its_corner() {
		let rect = [240.0, 0.0, 1440.0, 1080.0];
		let q = quads(1920.0, 1080.0, rect, opts(Some("4:3"), Some("150")), false);
		let (zw, zh) = (0.30 * 1440.0 * 1.5, 0.22 * 1080.0 * 1.5);
		assert_eq!(q[2].rect, [240.0, 0.0, zw, zh], "the picture's top-left corner");
		assert!((q[3].rect[0] + q[3].rect[2] - 1680.0).abs() < 1e-3, "right edge on the picture's right edge");
		assert_eq!(q[3].rect[3], zh);
	}
}
