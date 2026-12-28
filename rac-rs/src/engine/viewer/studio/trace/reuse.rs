//! Keep the body ranges with the submitted geometry they describe.
//! A pose may change without changing topology. A skipped frame may clear and
//! collect several times without ever recording a build.
#[derive(Default)]
pub(super) struct Previous {
	pos: Vec<[f32; 3]>,
	tri: Vec<[u32; 3]>,
	/// What stands at the front of these buffers (kept.rs).
	slots: Vec<super::kept::Slot>,
	bodies: super::kept::bodies::Bodies,
	submitted: bool,
	errors: u32,
}

impl Previous {
	pub(super) fn begin_bodies(&mut self, current: &mut super::kept::bodies::Bodies) {
		if self.submitted {
			std::mem::swap(current, &mut self.bodies);
		}
	}

	pub(super) fn bodies(&self) -> (&super::kept::bodies::Bodies, &[[f32; 3]], &[[u32; 3]]) {
		(&self.bodies, &self.pos, &self.tri)
	}

	pub(super) fn known(&self, slots: &[super::kept::Slot], bodies: &super::kept::bodies::Bodies) -> Option<super::kept::Known> {
		if self.submitted { return None; }
		let known = if crate::devtune::f32("moved_keep", 1.) > 0.5 {
			super::kept::known(&self.slots, slots)
		} else { None };
		if bodies.enabled() && crate::devtune::f32("ray_known", 1.) > 0.5 {
			bodies.extend_known(&self.bodies, known)
		} else { known }
	}

	#[cfg(feature = "scene-winner")]
	pub(super) fn scenery(&self) -> super::kept::Snapshot<'_> {
		super::kept::Snapshot { pos: &self.pos, slots: &self.slots }
	}

    #[cfg(feature = "scene-winner")]
    pub(super) fn preview(&self) -> Option<(&[[f32;3]], &[[u32;3]])> {
        (!self.submitted).then_some((&self.pos, &self.tri))
    }

	pub(super) fn begin(&mut self, pos: &mut Vec<[f32; 3]>, tri: &mut Vec<[u32; 3]>, slots: &mut Vec<super::kept::Slot>) {
		if std::mem::take(&mut self.submitted) {
			std::mem::swap(slots, &mut self.slots);
			std::mem::swap(pos, &mut self.pos);
			std::mem::swap(tri, &mut self.tri);
		}
	}

	pub(super) fn appending(&mut self) {
		// Appending directly after record without a clear invalidates both snapshots.
		if std::mem::take(&mut self.submitted) {
			self.pos.clear();
			self.tri.clear();
			self.slots.clear();
			self.bodies = Default::default();
		}
	}

	/// Chunked builds share the same alternating allocations. An immediate
    /// second record refers to the current buffers until begin or appending.
    pub(super) fn chunked(&mut self)->Option<(&[[f32;3]],&[[u32;3]],&[super::kept::Slot])>{
        if std::mem::replace(&mut self.submitted,true){None}
        else {Some((&self.pos,&self.tri,&self.slots))}
    }

    pub(super) fn changes(&mut self, pos: &[[f32; 3]], tri: &[[u32; 3]]) -> (bool, bool) {
		let errors = crate::viewer::gpu_errors::count();
		let retry = self.errors != errors;
		self.errors = errors;
		if std::mem::replace(&mut self.submitted, true) { return (retry, retry); }
		// Byte equality preserves signed zero. Compare in place, no host mirror copy.
		let vertices = retry || bytemuck::cast_slice::<_, u8>(pos) != bytemuck::cast_slice::<_, u8>(&self.pos);
		let indices = retry || tri != self.tri;
		(vertices, indices)
	}
}
