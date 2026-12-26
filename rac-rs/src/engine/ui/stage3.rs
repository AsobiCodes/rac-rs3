//! Optional, page-owned 3D presentation. No global selection or retail input routing.
//! Upload the posed mesh on selection, advance Motion on display time and draw before
//! the page's ordinary kit foreground. All positions (including hit tests) use window pixels.
#[path = "stage3/gpu.rs"]
mod gpu;
#[path = "stage3/model.rs"]
mod model;
#[path = "stage3/style.rs"]
mod style;
#[path = "stage3/finish.rs"]
pub mod finish;

pub use gpu::{PanelContent, Stage};
pub use model::Subject;
pub use style::Style;

use super::{MouseButton, MouseEvent, UiKey, prim::Rect};
use std::f32::consts::TAU;

/// The entire region to composite, and the unobstructed space for the subject (not the plinth).
#[derive(Clone, Copy, Debug)]
pub struct View {
	pub clip: Rect,
	pub subject: Rect,
}

impl View {
	/// Keep the entire front bevel visible even if the available area is very short.
	/// Fit within the caller's subject box without moving its horizontal centre.
	pub fn fitted(mut self, style: &Style) -> Self {
		let lens = style.camera.max(style.radius + 2.).max(3.);
		let front = (style.floor + style.thickness) * lens / (lens - style.radius);
		let width = style.radius * lens / (lens * lens - style.radius * style.radius).sqrt();
		let r = self.subject;
		let c = self.clip;
		let top = r.y.max(c.y);
		let side = (r.cx() - c.x).min(c.right() - r.cx());
		let size = r.w.min(r.h).min((c.bottom() - top) / (0.5 + 0.49 * front)).min(side / (0.49 * width)).max(0.);
		self.subject = Rect::new(r.cx() - size * 0.5, top, size, size);
		self
	}
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Motion {
	yaw: f32,
	pitch: f32,
	time: f32,
	hold: f32,
	velocity: f32,
	drag: Option<(f32, f32)>,
	keys: [bool; 4],
	progress: f32,
	direction: f32,
}

impl Motion {
	/// Start a slide-in when a selection changes. The particle clock stays continuous.
	pub fn enter(&mut self, heading: f32, backwards: bool) {
		let time = self.time;
		*self = Self { time, yaw: heading, direction: if backwards { -1. } else { 1. }, ..Self::default() };
	}

	pub fn cancel_input(&mut self) {
		self.drag = None;
		self.keys = [false; 4];
		self.velocity = 0.;
	}

	/// Pass only when the stage has arrow-key focus. Release focus via cancel_input.
	pub fn key(&mut self, key: UiKey, down: bool) -> bool {
		let i = match key {
			UiKey::Left | UiKey::A => 0,
			UiKey::Right | UiKey::D => 1,
			UiKey::Up | UiKey::W => 2,
			UiKey::Down | UiKey::S => 3,
			_ => return false,
		};
		self.keys[i] = down;
		true
	}

	/// Own a drag that began over the subject until release (including outside the page).
	pub fn mouse(&mut self, view: View, event: MouseEvent) -> bool {
		let r = view.subject;
		match event {
			MouseEvent::Down { button: MouseButton::Left, x, y } if view.clip.contains(x, y) && r.contains(x, y) => {
				self.drag = Some((x, y));
				self.velocity = 0.;
			}
			MouseEvent::Move { x, y } if self.drag.is_some() => {
				let (px, py) = self.drag.replace((x, y)).unwrap();
				self.rotate((x - px) / r.w.max(1.) * TAU, (y - py) / r.h.max(1.) * 2.);
			}
			MouseEvent::Up { button: MouseButton::Left } if self.drag.is_some() => self.drag = None,
			_ => return false,
		}
		self.hold = 2.;
		true
	}

	fn rotate(&mut self, left_right: f32, up_down: f32) {
		self.yaw = (self.yaw + left_right).rem_euclid(TAU);
		self.pitch = (self.pitch + up_down).clamp(-1.1, 1.1);
	}

	/// Signed right-stick axes, right and down positive. This never polls a device.
	pub fn advance(&mut self, seconds: f32, stick: [f32; 2], style: &Style) {
		let dt = seconds.clamp(0., 0.1);
		self.time = (self.time + dt).rem_euclid(3600.);
		self.progress = (self.progress + dt / style.enter_seconds.max(0.001)).min(1.);
		let axis = |n: usize| {
			let v = stick[n];
			let pad = v.signum() * ((v.abs() - 0.18) / 0.82).clamp(0., 1.);
			(pad + self.keys[n * 2 + 1] as u8 as f32 - self.keys[n * 2] as u8 as f32).clamp(-1., 1.)
		};
		let (dx, dy) = (axis(0), axis(1));
		if self.drag.is_some() {
			return;
		}
		self.hold = if dx != 0. || dy != 0. { 2. } else { (self.hold - dt).max(0.) };
		let goal = if self.hold > 0. { dx * 3.6 } else { style.idle_speed };
		self.velocity += (goal - self.velocity) * (1. - (-16. * dt).exp());
		self.rotate(self.velocity * dt, dy * 1.9 * dt);
		if self.hold <= 0. {
			self.pitch *= (-3. * dt).exp();
		}
	}

	pub fn reveal(&self) -> f32 {
		self.progress * self.progress * (3. - 2. * self.progress)
	}

	pub fn angles(&self) -> [f32; 2] {
		[self.yaw, self.pitch]
	}
}

/// A tilted plane. Its projected boundary and inverse picking share the same transform.
/// Positive depth recedes to the right. Texture coordinates are local to the panel.
pub struct Panel<'a> {
	pub rect: Rect,
	pub depth: f32,
	pub content: Option<&'a PanelContent>,
}

impl Panel<'_> {
	pub fn placement(&self, motion: &Motion, style: &Style) -> (Rect, f32) {
		let mut r = self.rect;
		r.x += motion.direction * (1. - motion.reveal()) * r.w * style.slide;
		(r, (self.depth * style.tilt).clamp(-0.3, 0.3))
	}

	pub fn pick(&self, motion: &Motion, style: &Style, x: f32, y: f32) -> Option<[f32; 2]> {
		let (r, k) = self.placement(motion, style);
		if !(r.w > 0. && r.h > 0. && motion.reveal() > 0.) {
			return None;
		}
		let u = 2. * (x - r.cx()) / r.w;
		let inv = 1. - k * u;
		if inv <= 0. {
			return None;
		}
		let p = [u / inv * r.w * 0.5, (y - r.cy()) / inv];
		let d = [r.w * 0.5 - p[0].abs(), r.h * 0.5 - p[1].abs()];
		let cut = r.w.min(r.h) * style.cut;
		(d[0] >= 0. && d[1] >= 0. && d[0] + d[1] >= cut).then_some([p[0] + r.w * 0.5, p[1] + r.h * 0.5])
	}
}

pub(crate) fn boot(d:&wgpu::Device,q:&crate::viewer::presenter::GatedQueue,f:wgpu::TextureFormat) {gpu::boot(d,q,f);}
