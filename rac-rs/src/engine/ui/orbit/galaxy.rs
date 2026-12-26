//! A projected chart. Only the owner supplies destinations or decides what activating one means.
#[path = "galaxy/gpu.rs"]
mod gpu;
#[path = "galaxy/deep.rs"]
mod deep;
#[path = "galaxy/markers.rs"]
pub mod markers;
#[path = "galaxy/panels.rs"]
mod panels;
#[path = "galaxy/actions.rs"]
mod actions;
#[path = "galaxy/travel.rs"]
pub mod travel;
pub use actions::Controls;
use super::{Page, Prim, Rect};
pub use gpu::Sky;

#[derive(Clone, Copy, Debug)]
pub enum Kind {
	World,
	Moon,
	Station,
	Ship,
	Asteroid,
}
#[derive(Clone, Copy, Debug)]
pub struct Surface {
	pub kind: Kind,
	pub sea: u32,
	pub land: u32,
	pub air: u32,
	pub seed: u32,
	pub terrain: f32,
	pub model: Option<markers::Model>,
}
pub struct Destination<'a> {
	pub name: &'a str,
	/// Place over the galaxy's floor and its height (travel.rs).
	pub place: [f32; 3],
	pub surface: Surface,
	pub done: bool,
}
pub struct Chart<'a> {
	pub rows: Vec<Destination<'a>>,
	pub selected: usize,
	pub here: Option<usize>,
	pub title: &'a str,
	pub note: &'a str,
	pub amount: &'a str,
	pub photo: Option<u32>,
	pub secondary: &'a str,
	pub travel: &'a str,
	pub local: &'a str,
	pub keyboard: bool,
	/// [P90 UI] The leads of the secondary and the travel button (`inline::lead`).
	pub leads: [String; 2],
}
#[derive(Clone, Debug)]
pub struct Frame {
	pub eye: [f32; 4],
	pub time: [f32; 4],
	pub bodies: Vec<[[f32; 4]; 5]>,
	pub models: Vec<markers::Model>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit {
	Destination(usize),
	Secondary,
	Travel,
	Cancel,
}
#[derive(Default)]
pub struct Flight {
	clock: f32,
	zoom: f32,
	voyage: travel::Camera,
	selected: Option<usize>,
	focus: Vec<f32>,
	intro: f32,
	close: f32,
	push: Option<f32>,
	hits: Vec<(Rect, Hit, bool)>,
}
impl Flight {
	pub fn hit(&self, x: f32, y: f32) -> Option<Hit> {
		self.hits
			.iter()
			.rev()
			.find(|(r, _, disc)| {
				if *disc {
					(x - r.cx()).hypot(y - r.cy()) <= r.w * 0.5
				} else {
					r.contains(x, y)
				}
			})
			.map(|p| p.1)
	}
	pub fn travel(&mut self) {
		self.push = Some(0.);
	}
	pub fn settled(c: &Chart) -> Self {
		let mut f = Self::default();
		for _ in 0..70 {
			f.update(c, 0.06);
		}
		f
	}
	fn update(&mut self, c: &Chart, dt: f32) {
		let dt = dt.clamp(0., 0.1);
		self.clock += dt;
		self.intro = (self.intro + dt / 0.46).min(1.);
		let i = c.selected;
		if self.selected != Some(i) {
			self.close = 0.;
			self.selected = Some(i);
			self.push = None;
		}
		self.close = (self.close + dt / 0.49).min(1.);
		self.focus.resize(c.rows.len(), 0.);
		self.voyage.step(c.rows[i].place, dt);
		for (j, w) in self.focus.iter_mut().enumerate() {
			*w += ((j == i) as u8 as f32 - *w) * (1. - (-dt * if j == i { 6.5 } else { 10. }).exp());
		}
		self.zoom = 0.;
		if let Some(t) = &mut self.push {
			*t += dt;
			self.zoom = smooth(*t / 0.20) * (1. - smooth((*t - 0.23) / 0.38));
			if *t >= 0.62 {
				self.push = None;
			}
		}
	}
	pub fn page(&mut self, c: &Chart, dt: f32) -> (Page, Vec<Prim>) {
		self.page_with_controls(c, dt, None)
	}
	pub fn page_with_controls(&mut self, c: &Chart, dt: f32, keys: Option<&Controls>) -> (Page, Vec<Prim>) {
		let mut p = Page::new(0x47414c);
		p.tilt = false;
		if c.selected >= c.rows.len() || c.rows.len() > 30 {
			return (p, vec![]);
		}
		self.hits.clear();
		self.update(c, dt);
		let mut frame = self.project(c);
		// Keep the opening camera move. Dust and bodies must already be opaque.
		if keys.is_some() { frame.time[1] = 1.; }
		let prims = panels::paint(self, c, keys);
		p.galaxy = Some(frame);
		(p, prims)
	}
}
fn rgb(v: u32, a: f32) -> [f32; 4] {
	[
		((v >> 16) & 255) as f32 / 255.,
		((v >> 8) & 255) as f32 / 255.,
		(v & 255) as f32 / 255.,
		a,
	]
}
fn smooth(t: f32) -> f32 {
	let v = t.clamp(0., 1.);
	v * v * (3. - 2. * v)
}
pub(crate) fn boot(d:&wgpu::Device,f:wgpu::TextureFormat) {gpu::boot(d,f);}
