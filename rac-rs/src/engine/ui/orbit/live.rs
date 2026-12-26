//! A subject that moves: the mesh stays on the card, the caller sends joint matrices. No game named; the caller knows whose they are.
use super::{Orbit, Page};
use rac_formats::mobies::Skin;
use std::sync::Arc;

/// Vertices `first..` of the uploaded mesh in their rest pose. `scale` and `shift` put a posed body beside another one.
pub struct Body {
	pub first: usize,
	pub positions: Vec<[f32; 3]>,
	pub normals: Vec<[f32; 3]>,
	pub skin: Vec<Skin>,
	/// The class's scale / 1024, as the skinning wants it.
	pub unit: f32,
	pub scale: f32,
	pub shift: [f32; 3],
}
/// A body and its joint matrices for the next picture.
pub type Step = (Arc<Body>, Arc<Vec<[f32; 12]>>);

impl Orbit {
	/// The model that is on the stage now (not one that is still being read).
	pub fn standing(&self) -> Option<u16> {
		let id = self.scene.as_ref()?.model.as_ref()?.0;
		self.current.as_ref().is_some_and(|p| p.model == Some(id)).then_some(id)
	}
	/// Used by the next `render` if `id` still stands there.
	pub fn move_bodies(&mut self, id: u16, steps: Vec<Step>) {
		self.steps = Some((id, steps));
	}
	/// Changes the page that is about to be drawn.
	pub fn dress(&mut self, change: impl FnOnce(&mut Page)) {
		if let Some(p) = &mut self.pending {
			change(p);
		}
	}
}
