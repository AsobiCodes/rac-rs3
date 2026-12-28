//! Glass over water. The water pass paints its surface over the finished level, and glass writes no depth, so a pane between the eye and the
//! water vanished under it (R&C3 map 8: the round floor pane over the slime). Whole see-through bodies that stand above a water surface the
//! eye is above too, and that have that water behind them as the eye sees it, leave the level pass and are drawn after the water
//! (`gpu/draw/pass_panes.rs`), as retail's order has it. RAC_TUNE panes_late (default 1).
use super::*;

/// A body this far above the surface is a pane over it; nearer ones are the water's own sheets (metres).
const GAP: f32 = 0.02;

mod rect;
pub(super) use rect::bounds;

/// The water of the last picture: the eye and the boxes of its surfaces (min x, y, z, max x, y, z).
#[derive(Default)]
pub(in crate::viewer) struct Waters {
	eye: [f32; 3],
	boxes: Vec<[f32; 6]>,
	/// Copies the picture into the multisampled target (`pass_panes.rs`).
	copy: std::sync::OnceLock<wgpu::RenderPipeline>,
	/// Puts the effects back over the glass (`pass_panes.rs`).
	pub(super) fx: std::sync::OnceLock<wgpu::RenderPipeline>,
	said: std::sync::Mutex<std::collections::HashSet<u32>>,
}

pub(in crate::viewer) fn on() -> bool {
	crate::devtune::f32("panes_late", 1.) > 0.5
}

impl Waters {
	pub(in crate::viewer) fn see(&mut self, eye: [f32; 3], boxes: impl Iterator<Item = [f32; 6]>) {
		self.eye = eye;
		self.boxes.clear();
		if on() {
			self.boxes.extend(boxes);
		}
	}

	/// The copy into the multisampled target, made at its first use.
	pub(super) fn blit(&self, device: &wgpu::Device, make: impl FnOnce(&wgpu::Device) -> wgpu::RenderPipeline) -> wgpu::RenderPipeline {
		self.copy.get_or_init(|| make(device)).clone()
	}

	/// Never below a surface that covers its place, above one of them, the eye above that one too.
	fn under(&self, low: f32, at: [f32; 2], corners: &[[f32; 3]]) -> bool {
		let over = |b: &&[f32; 6]| (b[0]..=b[3]).contains(&at[0]) && (b[1]..=b[4]).contains(&at[1]);
		self.boxes.iter().any(|b| self.eye[2] > b[5] && low > b[5] + GAP && behind(self.eye, corners, b)) && !self.boxes.iter().filter(over).any(|b| low <= b[5] + GAP)
	}
}

/// Does the shadow the body throws from the eye onto the water's height reach the water's box? A corner level with the eye or above it
/// throws its shadow as far as one just below (the horizon).
fn behind(eye: [f32; 3], corners: &[[f32; 3]], b: &[f32; 6]) -> bool {
	let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
	let mut below = false;
	for p in corners {
		below |= p[2] < eye[2];
		let flat = (p[0] - eye[0]).hypot(p[1] - eye[1]);
		let t = (eye[2] - b[5]) / (eye[2] - p[2]).max(0.01 * flat).max(1e-4);
		for k in 0..2 {
			let at = eye[k] + (p[k] - eye[k]) * t;
			(lo[k], hi[k]) = (lo[k].min(at), hi[k].max(at));
		}
	}
	below && (0..2).all(|k| lo[k] <= b[3 + k] && hi[k] >= b[k])
}

/// `set_props`, after the records are built and before the clipper: the shown slots that go behind the water pass.
pub(super) fn mark(w: &Waters, scene: &mut Scene, props: usize, shown: &[bool], inst: &[super::gpuskin::PropInst], pose: &[super::gpuskin::PoseEntry], jobs: Option<&[super::pose_reuse::PoseJob]>) {
	if w.boxes.is_empty() {
		return;
	}
	let n = props.min(scene.props_ranges.len()).min(inst.len()).min(scene.props_class.len()).min(shown.len());
	let mut corners = Vec::new();
	for s in 0..n {
		if !shown[s] || scene.tail.in_add(s) || !scene.glass_whole(s) || super::moby_liquid::listed(scene.props_class[s]) {
			continue;
		}
		let Some(model) = scene.props_model.get(scene.props_ranges[s].clone()).filter(|m| !m.is_empty()) else { continue };
		let (rec, entries) = super::pose_reuse::slot_pose(pose, jobs, &inst[s]);
		let (mut low, mut at) = (f32::MAX, [0.0f32; 2]);
		corners.clear();
		for (j, v) in model.iter().enumerate() {
			let p = super::gpuskin::emulate_pos(&rec, &entries, v.pos, j);
			corners.push(p);
			low = low.min(p[2]);
			at = [at[0] + p[0], at[1] + p[1]];
		}
		let k = 1.0 / model.len() as f32;
		let class = scene.props_class[s];
		if w.under(low, [at[0] * k, at[1] * k], &corners) {
			scene.tail.over_water(s, shown.len());
			if w.said.lock().unwrap_or_else(|e| e.into_inner()).insert(class) {
				eprintln!("water: glass of class {class:x} drawn over the water, its lowest point {low:.2}");
			}
		}
	}
}

impl Scene {
	/// Every face of props slot `s` has a picture that is nowhere solid.
	fn glass_whole(&self, s: usize) -> bool {
		self.slot_runs.get(s).is_some_and(|runs| !runs.is_empty() && runs.iter().all(|&(di, _, n)| n == 0 || self.props.draws.get(di as usize).is_some_and(|d| (1..=250).contains(&self.tie_alpha.bound(d.texture).1))))
	}
}

/// A render pass or a recorded bundle.
pub(in crate::viewer) trait Sink<'r> {
	fn pipe(&mut self, p: &'r wgpu::RenderPipeline);
	fn bind(&mut self, at: u32, g: &'r wgpu::BindGroup);
	fn run(&mut self, indices: std::ops::Range<u32>, inst: u32);
}

impl<'r> Sink<'r> for wgpu::RenderPass<'_> {
	fn pipe(&mut self, p: &'r wgpu::RenderPipeline) {
		self.set_pipeline(p);
	}
	fn bind(&mut self, at: u32, g: &'r wgpu::BindGroup) {
		self.set_bind_group(at, g, &[]);
	}
	fn run(&mut self, indices: std::ops::Range<u32>, inst: u32) {
		self.draw_indexed(indices, 0, inst..inst + 1);
	}
}

impl<'r> Sink<'r> for wgpu::RenderBundleEncoder<'r> {
	fn pipe(&mut self, p: &'r wgpu::RenderPipeline) {
		self.set_pipeline(p);
	}
	fn bind(&mut self, at: u32, g: &'r wgpu::BindGroup) {
		self.set_bind_group(at, g, &[]);
	}
	fn run(&mut self, indices: std::ops::Range<u32>, inst: u32) {
		self.draw_indexed(indices, 0, inst..inst + 1);
	}
}

#[cfg(test)]
mod tests {
	use super::behind;
	#[test]
	fn only_water_behind_the_body() {
		let pool = [10., -5., 0., 20., 5., 0.];
		let pane = |x: f32, y: f32| [[x, y, 1.], [x + 1., y, 1.], [x, y + 1., 2.]];
		assert!(behind([0., 0., 3.], &pane(8., 0.), &pool), "the pool lies behind it");
		assert!(!behind([0., 0., 3.], &pane(-8., 0.), &pool), "the pool lies at the eye's back");
		assert!(!behind([0., 0., 3.], &pane(0., 8.), &pool), "beside it");
		assert!(!behind([0., 0., 3.], &pane(25., 0.), &pool), "the pane stands beyond the pool");
	}
}
