//! The sight comes directly from the game's current draw list. Its art and
//! tint follow the item, while its display position is independent of the
//! world camera, motion smoothing and asynchronous picture delivery.
use ee_oracle::gs::Job;
use rac_engine::overlay::hud_icon::{Icon, Slot};
use rac_engine::viewer::Gpu;
use rac_formats::level::Texture;
use std::sync::{Arc, Mutex};

mod packets;
mod asked;
mod marker;
// [UI-H]
use rac_engine::ui::hud_sight::{Shape,sight};
// [/UI-H]
#[cfg(test)]
mod captures;

/// The VU1 and GS threads can still have jobs in flight while the next
/// field's sight is decoded. Do not mix an old view with a future icon.
const KEEP: usize = 16;
#[derive(Default)]
pub struct Live(Mutex<[Frame; KEEP]>, Mutex<State>, Mutex<State>);

#[derive(Default)]
struct Frame {
// [UI-H]
	hud: Option<Arc<rac_engine::ui::hud::Frame>>,
	sights: bool,
	opening: bool,
	targets: Option<[Icon;3]>,
	shape: Option<Shape>,
// [/UI-H]
	field: u64,
	icon: Option<Icon>,
	mark: Option<crate::aim3::Mark>,
	key: Option<(u32, u32)>,
}

/// The window owns this copy while it interpolates the same game field.
#[derive(Default)]
pub struct Display {
// [UI-H]
	hud: Option<Arc<rac_engine::ui::hud::Frame>>,
	sights: bool,
	opening: bool,
	targets: Option<[Icon;3]>,
	shape: Option<Shape>,
	target_slot: Slot,
// [/UI-H]
	icon: Option<Icon>,
	mark: Option<crate::aim3::Mark>,
	prior_mark: Option<crate::aim3::Mark>,
	prior_hud: Option<Arc<rac_engine::ui::hud::Frame>>,
	slot: Slot,
}

#[derive(Default)]
struct State {
// [UI-H]
	recognized: Option<(Arc<Texture>, Option<Shape>)>,
// [/UI-H]
	art: Option<(Vec<u32>, Vec<u32>, Arc<Texture>)>,
}

impl State {
// [UI-H]
	// Same decoded RGBA fingerprint as the B40 / B49 packet fixtures.
	// A new palette is new art. Never infer a sight from colour alone.
	fn shape(&mut self, tex:&Arc<Texture>) -> Option<Shape> {
		if let Some((old,shape)) = &self.recognized {
			if Arc::ptr_eq(old,tex) { return *shape; }
		}
		let key = tex.rgba.iter().flatten().fold(0xcbf2_9ce4_8422_2325u64,
			|h,&b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
		let shape = match key {
			0x8544_44ee_b8ff_c695 => Some(Shape::Ring),
			0x0f27_84fb_e255_1969 => Some(Shape::Wide),
			0xc9bc_2975_cd53_5ab6 => Some(Shape::Dial),
			0x63b9_07dc_d9c0_1e7f => Some(Shape::Cross),
			0xbaaa_0613_9f36_e330 => Some(Shape::Focus),
			0x93cb_70fb_488b_064a => Some(Shape::Target),
			_ => None,
		};
		self.recognized = Some((tex.clone(),shape));
		shape
	}
// [/UI-H]
	fn last(&self) -> Arc<Texture> {
		static BLANK: std::sync::OnceLock<Arc<Texture>> = std::sync::OnceLock::new();
		self.art.as_ref().map(|a| a.2.clone())
			.unwrap_or_else(|| BLANK.get_or_init(|| Arc::new(Texture { w: 1, h: 1, rgba: vec![[0; 4]] })).clone())
	}
	fn texture(&mut self, pixels: &[u32], palette: &[u32]) -> Option<Arc<Texture>> {
		if let Some((p, c, tex)) = &self.art {
			if p == pixels && c == palette { return Some(tex.clone()); }
		}
		let bytes = |words: &[u32]| words.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<_>>();
		let tex = Arc::new(Texture::new(64, 64, &bytes(pixels), &bytes(palette)).ok()?);
		self.art = Some((pixels.to_vec(), palette.to_vec(), tex.clone()));
		Some(tex)
	}
}

impl Live {
	/// One sight per game field. Switching pictures or releasing aim clears it
	/// immediately. Only suppress a strip after accepting its actual texture.
	pub fn route(&self, field: u64, jobs: &mut [Job], native: bool) {
		self.route_opening(field, jobs, native, false);
	}

	pub(crate) fn route_opening(&self, field: u64, jobs: &mut [Job], native: bool, opening: bool) {
// [UI-H]
		let hud = crate::native_hud::finish(field);
        if crate::retail_ui::locked(field) {crate::retail_ui::stage_hud(field,hud.as_ref());}
        if rac_engine::draw_gate::diagnostic(){eprintln!("panel38 route={field} jobs={} native={native} frame={}",jobs.len(),hud.is_some());}
// [/UI-H]
		// A no-job vblank leaves the same picture on screen (ovl_pipe).
		if native && jobs.is_empty() { return; }
// [UI-H]
		// Under Modern 3.0 the game's strip is never made: what it asked for stands in its place.
		let asked = crate::retail_ui::locked(field) && crate::retail_ui::cut::sight();
		let mut strips = if asked { crate::retail_ui::sight::of(field) } else { Vec::new() };
		let targets = if native && hud.is_some() {
			let mut producer = self.2.lock().unwrap_or_else(|e| e.into_inner());
			if asked { asked::targets(&mut strips, &mut producer) } else { packets::targets(jobs,&mut producer) }
		} else { None };
// [/UI-H]
		// The renderer can keep reading the preceding field while the
		// producer checks its DMA marks and decodes a changed texture.
		let icon = if native {
			let mut producer = self.1.lock().unwrap_or_else(|e| e.into_inner());
			if asked { asked::take(&strips, &mut producer) } else {
				let icon = packets::take(jobs, &mut producer, crate::retail_ui::locked(field));
				asked::compare(field, icon.as_ref(), targets.is_some(), &mut State::default());
				icon
			}
		} else { None };
		let found = icon.is_some();
// [UI-H]
		let shape = icon.as_ref().and_then(|v| {
			if hud.is_none() || v.uv != [1./64.,1./64.,63./64.,63./64.] { return None; }
			self.1.lock().unwrap_or_else(|e| e.into_inner()).shape(&v.texture)
		});
// [/UI-H]
		let sights = native && hud.is_some();
		let hud = hud.filter(|h| h.request[0].is_some() || h.panels.iter().any(Option::is_some));
		let hud = if native { hud.map(Arc::new) } else { None };
		let mark = native.then(|| crate::aim3::marker(field)).flatten();
		self.0.lock().unwrap_or_else(|e| e.into_inner())[field as usize % KEEP] = Frame {
// [UI-H]
			hud, sights, targets, shape, opening,
// [/UI-H]
			field, icon, mark: mark.map(|m| m.0), key: mark.and_then(|m| m.1),
		};
		if found && crate::smooth_cam::log_on() { eprintln!("aim HUD: native icon field {field}"); }
	}

	#[cfg(test)]
	fn at(&self, field: u64) -> Option<Icon> {
		let frames = self.0.lock().unwrap_or_else(|e| e.into_inner());
		let f = &frames[field as usize % KEEP];
		if f.field == field { f.icon.clone() } else { None }
	}
}

/// The drawn sight for a strip whose picture is none of the known ones: by its proportions, the wide spread or the plain ring.
fn stand_in(icon: &Icon) -> Shape {
	let side = |a: usize, b: usize| ((icon.corners[a][0] - icon.corners[b][0]) * 512.).hypot((icon.corners[a][1] - icon.corners[b][1]) * 448.);
	let (w, h) = (side(0, 1), side(1, 2));
	if w.max(h) > w.min(h) * 1.4 { Shape::Wide } else { Shape::Ring }
}

impl Display {
	pub fn receive(&mut self, live: &Live, field: u64) {
		let frames = live.0.lock().unwrap_or_else(|e| e.into_inner());
		let f = &frames[field as usize % KEEP];
		let frame = (f.field == field).then_some(f);
		self.icon = frame.and_then(|v| v.icon.clone());
		self.mark = frame.and_then(|v| v.mark);
// [UI-H]
		self.hud = frame.and_then(|v| v.hud.clone());
        if rac_engine::draw_gate::diagnostic(){eprintln!("panel38 receive={field} slots={:?}",self.hud.as_ref().map(|h|h.panels.each_ref().map(Option::is_some)));}
		self.sights = frame.is_some_and(|v| v.sights);
		self.opening = frame.is_some_and(|v| v.opening && v.hud.is_some());
		self.targets = frame.and_then(|v| v.targets.clone());
		self.shape = frame.and_then(|v| v.shape);
		let prev = field.checked_sub(1).and_then(|n| {
			let old = &frames[n as usize % KEEP];
			(rac_engine::viewer::pace::presentation_fixes() && old.field == n && frame.is_some()).then_some(old)
		});
		self.prior_mark = prev.filter(|p| p.key.is_some() && p.key == f.key).and_then(|p| p.mark);
		self.prior_hud = prev.and_then(|p| p.hud.clone());
// [/UI-H]
	}

	fn display_mark(&self, t: Option<f32>) -> Option<crate::aim3::Mark> {
		use crate::aim3::Mark::Lock;
		if let (Some(Lock(a)), Some(Lock(b)), Some(t)) = (self.prior_mark, self.mark, t)
			&& (0..3).map(|k| (b[k] - a[k]).powi(2)).sum::<f32>() <= 16.0
		{
			return Some(Lock(std::array::from_fn(|k| a[k] + t * (b[k] - a[k]))));
		}
		self.mark
	}

	fn display_hud(&self, t: Option<f32>) -> Option<Arc<rac_engine::ui::hud::Frame>> {
		let current = self.hud.as_ref()?;
		let (Some(old), Some(t)) = (&self.prior_hud, t) else { return Some(current.clone()) };
		let mut out = current.as_ref().clone();
		let mix = |x: f32, y: f32| x + t * (y - x);
		for (i, (a, b)) in old.panels.iter().zip(&mut out.panels).enumerate() {
			let (Some(a), Some(b)) = (a, b) else { continue };
			if (6..=10).contains(&i) { continue; }
            if a.models != b.models || a.icons != b.icons || a.icon_names != b.icon_names
                || a.vehicle_percent != b.vehicle_percent { continue; }
            if i == 0 && (a.lines[0] != b.lines[0] || a.lines[1] != b.lines[1]) { continue; }
			b.alpha = mix(a.alpha, b.alpha);
			b.warning = mix(a.warning, b.warning);
			b.flash = mix(a.flash, b.flash);
			for (x, y) in a.line_alpha.iter().zip(&mut b.line_alpha) { *y = mix(*x, *y); }
			for (x, y) in a.fill.iter().zip(&mut b.fill) { *y = mix(*x, *y); }
			if let (Some(x), Some(y)) = (a.extra, &mut b.extra) { *y = mix(x, *y); }
		}
		Some(Arc::new(out))
	}

	// This belongs to the latched GS field, including its smooth redraws.
	pub(crate) fn opening(&self) -> bool { self.opening }

	pub fn draw(&mut self, g: &mut Gpu, rect: [f32; 4], cam: &rac_engine::viewer::Camera) {
		if crate::debug_keys::hidden() || rac_engine::ui::is_open() { return; }
		// The live stack may be one step ahead of this exact world picture.
		// Restore its verified panels alone. Never draw aim marks over a menu.
		if crate::menu_keys::paused() {
			if self.opening() && self.sights && crate::modern2_style::orbit()
				&& crate::modern2_style::style() == crate::modern2_style::Style::Modern3
				&& !rac_engine::ui::gpu::refused() && !crate::comic_pause::active()
				&& !crate::story_menu::active() && !crate::story_menu::card::title()
				&& let Some(hud) = self.display_hud(None) {
				g.ui_gpu.set_world_hud(hud);
			}
			return;
		}
		let screen = [g.config.width as f32, g.config.height as f32];
// [UI-H]
		// Under Modern 3.0 the game's own art never goes on the screen, whatever was read for it (its upload address can hold another picture by now).
		let native = crate::modern2_style::orbit() && !rac_engine::ui::gpu::refused()
			&& crate::modern2_style::style() == crate::modern2_style::Style::Modern3;
		let modern = native && self.sights && (self.opening || !crate::pause_root::paused());
		let t = if rac_engine::viewer::pace::presentation_fixes() { crate::smooth::fraction() } else { None };
		if let Some(hud) = self.display_hud(t) {
			if modern {
				// The menu worker belongs to the window thread. Drain it on cold fields too.
				if hud.request[0].is_some() && hud.panels[0].as_ref().is_none_or(|p| p.icons.iter().flatten().any(|&id| !rac_engine::ui::images::has(id))) {
					crate::modern2_vendor_page::prepare(hud.request.iter().flatten().copied());
				}
				if hud.panels.iter().any(Option::is_some) {
					g.ui_gpu.set_world_hud(hud);
				}
			}
		}
// [/UI-H]
		let placed = self.display_mark(t).and_then(|m| marker::place(self.icon.as_ref(), m, cam, screen, rect));
// [UI-H]
		if let Some(targets) = &self.targets {
			for target in targets {
				if native { self.target_slot.draw(g,&sight(target,Shape::Target,false),rect); }
				else { self.target_slot.draw(g,target,rect); }
			}
		}
		if native {
			let locked = placed.is_some() && matches!(self.mark,Some(crate::aim3::Mark::Lock(_)));
			let shape = if let Some(icon) = &self.icon { Some(self.shape.unwrap_or_else(|| stand_in(icon))) }
				else if locked { Some(Shape::Lock) } else { Some(Shape::Direct) };
			if let (Some(icon),Some(shape)) = (placed.as_ref().or(self.icon.as_ref()),shape) {
				self.target_slot.draw(g,&sight(icon,shape,locked),rect);
			}
			return;
		}
// [/UI-H]
		if let Some(icon) = placed.as_ref().or(self.icon.as_ref()) { self.slot.draw(g, icon, rect); }
	}
}
