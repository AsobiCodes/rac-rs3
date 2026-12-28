//! A display-only adapter for the kit. The kit still owns focus, editing, scroll,
//! localization and dialog priority. The GPU and the pointer use the same projection.
#[path = "orbit/exhibits.rs"]
pub mod exhibits;
#[path = "orbit/galaxy.rs"]
pub mod galaxy;
#[path = "orbit/pages.rs"]
pub mod pages;
#[path = "orbit/paint.rs"]
pub mod paint;
pub mod passage;
pub mod front;
pub mod live;
pub mod sign;
pub mod interrupt;
pub mod screens;
pub mod c09_pages;
use super::{
	MouseEvent, UiKey,
	kit::Scale,
	prim::{Prim, Rect},
	stage3::{Motion, Stage, Style, Subject, View},
};
use crate::{fmv::present::QueueWrites, level::Texture, mesh::Mesh};
use std::collections::HashMap;
use std::time::Instant;

pub type Asset = (Mesh, HashMap<u32, Texture>);

#[derive(Clone, Debug)]
pub struct Page {
	pub id: u32,
	pub model: Option<u16>,
	pub fallback: Option<u32>,
	pub heading: f32,
	/// Optional local basis applied to the private stage upload only.
	pub model_basis: Option<[[f32; 3]; 3]>,
	/// Optional bottom edge of text above the exhibit, in design coordinates.
	pub model_top: Option<f32>,
	pub body: Rect,
	pub wheel: Option<usize>,
	pub tilt: bool,
	pub maps: Vec<(Rect, Rect)>,
	pub list: Option<(Rect, Vec<usize>, usize)>,
	pub stand: bool,
	pub grounded: bool,
	pub window: bool,
	pub preview: bool,
	pub galaxy: Option<galaxy::Frame>,
	/// [P86 UI] No turning by itself: it faces the player.
	pub still: bool,
	/// Width of the stand against the usual one.
	pub ring: f32,
	left_shift: f32,
}
impl Page {
	pub fn new(id: u32) -> Self {
		Self {
			id,
			model: None,
			fallback: None,
			heading: -0.58,
			model_basis: None,
			model_top: None,
			body: Rect::new(447., 119., 386., 386.),
			wheel: None,
			tilt: true,
			maps: Vec::new(),
			list: None,
			stand: false,
			grounded: false,
			window: false,
			preview: false,
			galaxy: None,
			still: false,
			ring: 1.,
			left_shift: 0.,
		}
	}
	pub fn model(&mut self, model: Option<u16>, fallback: Option<u32>) {
		self.model = model;
		self.fallback = fallback;
		self.stand = true;
	}
	pub fn map(&mut self, new: Rect, old: Rect) {
		self.maps.push((new, old));
	}
	/// Move the short column and its clip together. Keep the header, footer and side preview fixed.
	pub fn center_short(&mut self, prims: &mut [Prim], dy: f32) {
		self.left_shift = dy;
		let inside = |x: f32, y: f32| x < 745. && (139. ..637.).contains(&y);
		for prim in prims {
			match prim {
				Prim::Text(t) if inside(t.x, t.y) => t.y += dy,
				Prim::ClipPush { rect, .. }
				| Prim::RRect { rect, .. }
				| Prim::Glyph { rect, .. }
				| Prim::Chevron { rect, .. }
				| Prim::Image { rect, .. }
				| Prim::Chamfer { rect, .. }
				| Prim::Art { rect, .. }
					if rect.w < 760. && inside(rect.cx(), rect.cy()) =>
				{
					rect.y += dy
				}
				_ => {}
			}
		}
	}
	fn projection(&self) -> Style {
		let mut style = Style::default();
		if self.grounded {
			style.floor = 0.98;
			style.grounded = true;
			style.idle_speed = 0.16;
		}
		if self.still {
			style.idle_speed = 0.;
		}
		style.radius *= self.ring;
		style
	}
	fn point(&self, win: (u32, u32), x: f32, y: f32) -> (f32, f32) {
		let s = Scale::fit(win.0, win.1);
		let (x, mut y) = s.to_design(x, y);
		if self.tilt && self.wheel.is_none() {
			y -= (y - 360.)
				* Style::default().tilt
				* (((x - 640.).abs() - 160.) / 400.).clamp(0., 1.)
				* ((y - 100.).min(655. - y) / 72.).clamp(0., 1.);
		}
		(x, y)
	}
}

struct Scene {
	sky: Option<galaxy::Sky>,
	stage: Stage,
	sheet: wgpu::Texture,
	model: Option<(u16, Subject)>,
	model_basis: Option<[[f32; 3]; 3]>,
}

#[derive(Default)]
pub struct Orbit {
	current: Option<Page>,
	pending: Option<Page>,
	asset: Option<(u16, Asset)>,
	steps: Option<(u16, Vec<live::Step>)>,
	motion: Motion,
	scene: Option<Scene>,
	last: Option<Instant>,
	stick: [f32; 2],
	pointer: Option<(f32, f32)>,
}
impl Orbit {
	/// Deterministic isolated-page capture or a host that requests no intro.
	pub fn settle(&mut self, page: &Page) {
		self.current = Some(page.clone());
		self.motion.enter(page.heading, false);
		let style = Style {
			idle_speed: 0.,
			..Default::default()
		};
		for _ in 0..3 {
			self.motion.advance(0.1, [0., 0.], &style);
		}
	}
	pub fn show(&mut self, page: Page) {
		self.pending = Some(page);
	}
	pub(super) fn discard_pending(&mut self) {
		self.pending = None;
	}

	pub fn scheduled(&self) -> bool {
		self.pending.is_some()
	}
    /// The radial layout has no caption until a wedge is selected.
    pub fn wheel_scheduled(&self) -> bool {
        self.pending.as_ref().is_some_and(|page| page.wheel.is_some())
    }
	pub fn chart_open(&self) -> bool {
		self.current.as_ref().is_some_and(|p| p.galaxy.is_some())
	}
	pub fn active(&self) -> bool {
		self.current.is_some()
	}
	pub fn repeat(&mut self) {
		self.pending = self.current.clone();
	}
	pub fn requested(&self) -> Option<u16> {
		let page = self.pending.as_ref()?;
		let id = page.model?;
		let cached = self.scene.as_ref().filter(|s| s.model_basis == page.model_basis);
		(cached.and_then(|s| s.model.as_ref()).map(|m| m.0) != Some(id)).then_some(id)
	}
	pub fn supply(&mut self, id: u16, asset: Asset) {
		self.asset = Some((id, asset));
	}
	pub fn stick(&mut self, axes: [u8; 2]) {
		self.stick = axes.map(|a| (a as f32 - 128.) / 128.);
	}
	pub fn cancel(&mut self) {
		self.motion.cancel_input();
		self.pointer = None;
	}
	pub fn key(&mut self, key: UiKey, down: bool) -> bool {
		self.current.as_ref().is_some_and(|p| p.model.is_some() && p.wheel.is_none()) && self.motion.key(key, down)
	}
	pub fn mouse(&mut self, win: (u32, u32), e: MouseEvent) -> bool {
		let Some(p) = &self.current else { return false };
		if let MouseEvent::Move { x, y } = e {
			self.pointer = Some((x, y));
		}
		if p.wheel.is_some() || p.model.is_none() {
			return false;
		}
		self.motion.mouse(view(win, p, &p.projection()), e)
	}
	pub fn pointer(&self) -> Option<(f32, f32)> {
		self.pointer
	}
	pub fn remap(&self, win: (u32, u32), x: f32, y: f32) -> (f32, f32) {
		let Some(p) = &self.current else { return (x, y) };
		let s = Scale::fit(win.0, win.1);
		let raw_y = y;
		let (mut x, mut y) = p.point(win, x, y);
		if p.wheel.is_none() && p.galaxy.is_none() {
			let wing = (x - 640.).signum() * (((x - 640.).abs() - 260.) / 300.).clamp(0., 1.);
			let dy = s.to_design(0., raw_y).1;
			x += wing * 14. * (1. - self.motion.reveal()) * ((dy - 100.).min(655. - dy) / 72.).clamp(0., 1.);
		}
		if p.left_shift > 0. && x < 745. && (139. ..637.).contains(&y) {
			y = (y - p.left_shift).max(139.);
		}
		if let Some((_, r)) = p.maps.iter().find(|(r, _)| r.contains(x, y)) {
			(x, y) = (r.cx(), r.cy());
		} else if !p.maps.is_empty() && y < 650. {
			// A new panel's negative space must never hit the hidden old grid.
			(x, y) = (-100., -100.);
		}
		(x * s.s + s.ox, y * s.s + s.oy)
	}
	pub fn scroll(&self, win: (u32, u32), lines: i32) -> Option<usize> {
		let p = self.current.as_ref()?;
		let (r, ids, selected) = p.list.as_ref()?;
		let (x, y) = self.pointer?;
		let (x, y) = p.point(win, x, y);
		if !r.contains(x, y) || ids.is_empty() {
			return None;
		}
		let at = ids.iter().position(|v| v == selected).unwrap_or(0);
		ids.get((at as i32 - lines).clamp(0, ids.len() as i32 - 1) as usize).copied()
	}
	pub fn close(&mut self) {
		if self.current.is_some() || self.pending.is_some() {
			*self = Self::default();
		}
	}

	/// The caller paints the normal kit into a transparent texture. A single filtered
	/// projection covers text, glyphs, focus plates and clip rectangles together.
	pub fn render(
		&mut self,
		d: &wgpu::Device,
		q: &dyn QueueWrites,
		enc: &mut wgpu::CommandEncoder,
		target: &wgpu::Texture,
		mut prims: Vec<Prim>,
		paint: impl FnOnce(&mut wgpu::CommandEncoder, &wgpu::Texture, Vec<Prim>),
	) -> bool {
		let Some(page) = self.pending.take() else { return false };
		let win = (target.width(), target.height());
		let mut style = page.projection();
		if !page.tilt {
			style.tilt = 0.;
		}
		style.mode = if page.wheel.is_some() {
			2.
		} else if page.stand {
			1.
		} else {
			0.
		};
		if page.preview && target.usage().contains(wgpu::TextureUsages::TEXTURE_BINDING) {
			style.mode = 4.;
		}
		if page.window {
			style.mode = 3.;
			style.particle_count = 0;
		}
		if page.stand && !page.grounded && page.wheel.is_none() {
			style.zoom = 1.17;
		}
		if let Some(slot) = page.wheel {
			style.slot = slot as f32;
			style.particle_count = 0;
		}
		let now = Instant::now();
		let dt = self
			.last
			.replace(now)
			.map_or(1. / 60., |t| now.saturating_duration_since(t).as_secs_f32());
		if self.current.as_ref().is_none_or(|p| p.model != page.model || p.id != page.id) {
			self.motion.enter(page.heading, false);
		}
		self.motion.advance(dt, self.stick, &style);
		if self.scene.as_ref().is_none_or(|s| s.sheet.format() != target.format()) {
			let stage = Stage::new(d, q, target.format());
			self.scene = Some(Scene {
				sky: None,
				stage,
				sheet: sheet(d, target),
				model_basis: None,
				model: None,
			});
		}
		let scene = self.scene.as_mut().unwrap();
		if scene.sheet.size() != target.size() {
			scene.sheet = sheet(d, target);
			scene.sky = None;
			scene.stage.sheet = None;
		}
		if let Some((id, (mut mesh, pages))) = self.asset.take().filter(|(id, _)| Some(*id) == page.model) {
			if let Some(rows) = page.model_basis {
				for p in mesh.positions.iter_mut().chain(&mut mesh.normals) {
					let [x, y, z] = *p;
					*p = rows.map(|[a, b, c]| a*x + b*y + c*z);
				}
			}
			scene.model_basis = page.model_basis;
			scene.model = Subject::upload(&scene.stage, d, q, &mesh, &pages).map(|m| (id, m));
			if crate::serve::on() && crate::devtune::f32("preview_log", 0.) > 0.5 {
				eprintln!("orbit: preview {id:04x} basis={} uploaded={}", page.model_basis.is_some(), scene.model.is_some());
			}
		}
		if let (Some((id, steps)), Some((shown, m))) = (self.steps.take(), scene.model.as_mut()) && id == *shown {
			m.move_to(q, &steps);
		}
		let subject = scene.model.as_ref().filter(|(id, _)| Some(*id) == page.model && scene.model_basis == page.model_basis).map(|(_, m)| m);
		// Our own exhibits are made to size.
		if page.stand && !page.grounded && page.wheel.is_none() && page.model.is_some_and(|id| id < exhibits::PAD) {
			style.zoom *= subject.map_or(1., |m| m.fill);
		}
		if page.stand && subject.is_none() && !(page.grounded && page.fallback.is_none()) {
			paint::fallback(&mut prims, &page);
		}
		if scene.stage.sheet.is_none() {
			scene.stage.sheet = Some(scene.stage.content(d, &scene.sheet.create_view(&Default::default())));
		}
		let attachment = scene.sheet.create_view(&Default::default());
		drop(enc.begin_render_pass(&wgpu::RenderPassDescriptor {
			label: Some("clear interface glass"),
			color_attachments: &[Some(wgpu::RenderPassColorAttachment {
				view: &attachment,
				depth_slice: None,
				resolve_target: None,
				ops: wgpu::Operations {
					load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
					store: wgpu::StoreOp::Store,
				},
			})],
			depth_stencil_attachment: None,
			timestamp_writes: None,
			occlusion_query_set: None,
			multiview_mask: None,
		}));
		paint(enc, &scene.sheet, prims);
		if let Some(frame) = &page.galaxy {
			let sky = scene.sky.get_or_insert_with(|| galaxy::Sky::new(d, q, target, &scene.sheet));
			sky.draw(d, q, enc, target, frame);
			self.current = Some(page);
			return true;
		}
		let frame = view(win, &page, &style);
		if let (Some(top), Some(model)) = (page.model_top, subject) {
			let scale = Scale::fit(win.0, win.1);
			let room = frame.subject.cy() - (scale.oy + top * scale.s);
			fit_below_header(&mut style, frame.subject, model.half_height, self.motion.angles()[1], room);
		}
		let ok = scene
			.stage
			.draw(d, q, enc, target, frame, &self.motion, &style, subject, &[]);
		self.current = Some(page);
		ok
	}
}
/// Limit just the exhibit's magnification. Its platform and hit area stay put.
/// Uploaded points lie inside the unit sphere, with |y| <= half_height.
/// Allow any yaw and the current pitch. In the stage camera a point at
/// height y, depth z fits if zoom * (y * radius / room + z / camera) <= 1.
/// The largest such sum is on the sphere or on the top of the tilted mesh.
fn fit_below_header(style: &mut Style, frame: Rect, half_height: f32, pitch: f32, room: f32) {
	let (s, c) = pitch.abs().sin_cos();
	let h = half_height.clamp(0., 1.);
	let top = if h >= c { 1. } else { h * c + (1. - h * h).sqrt() * s };
	let a = 0.49 * frame.w.min(frame.h) / room.max(1.);
	let b = 1. / style.camera.max(style.radius + 2.).max(3.);
	let y = top.min(a / a.hypot(b));
	let bound = a * y + b * (1. - y * y).max(0.).sqrt();
	style.zoom = style.zoom.min(1. / bound);
}

fn view(win: (u32, u32), p: &Page, style: &Style) -> View {
	let scale = Scale::fit(win.0, win.1);
	let clip = Rect::new(0., 0., win.0 as f32, win.1 as f32);
	let mut view = View {
		clip,
		subject: scale.to_window(p.body),
	};
	if p.stand && p.wheel.is_none() && !p.window {
		// Reserve the hint rail in design space, including the projected front bevel.
		view.clip.h = scale.oy + 630. * scale.s;
		view = view.fitted(style);
		view.clip = clip;
	}
	view
}
fn sheet(d: &wgpu::Device, t: &wgpu::Texture) -> wgpu::Texture {
	d.create_texture(&wgpu::TextureDescriptor {
		label: Some("interface glass"),
		size: t.size(),
		mip_level_count: 1,
		sample_count: 1,
		dimension: wgpu::TextureDimension::D2,
		format: t.format(),
		usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
		view_formats: &[],
	})
}
