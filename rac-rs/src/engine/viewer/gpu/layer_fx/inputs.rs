//! A snapshot of the view-independent terms used by partfx::lights_with.
//! The fourth corner repeats the third for captured triangles. Keep it
//! in both expressions, just as for real four-corner particle sprites.
use crate::viewer::Vertex;

#[derive(Clone, Copy)]
pub(in crate::viewer) struct LightInput {
	pub center: [f32; 3],
	pub area: f32,
	pub colour: [f32; 4],
}

impl LightInput {
	pub(in crate::viewer) fn center(q: &[Vertex]) -> [f32; 3] {
		std::array::from_fn(|k| (q[0].pos[k] + q[1].pos[k] + q[2].pos[k] + q[3].pos[k]) * 0.25)
	}

	pub(in crate::viewer) fn area(q: &[Vertex]) -> f32 {
		let d2 = |a: [f32; 3], b: [f32; 3]| (0..3).map(|k| (a[k] - b[k]) * (a[k] - b[k])).sum::<f32>();
		(d2(q[0].pos, q[2].pos) * d2(q[1].pos, q[3].pos)).sqrt() * 0.5
	}

	pub(super) fn capture(q: &[Vertex; 4]) -> Self {
		Self { center: Self::center(q), area: Self::area(q), colour: q[0].colour }
	}
}
