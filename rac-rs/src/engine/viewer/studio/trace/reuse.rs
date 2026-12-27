//! Cache only the previous submitted geometry, never a mesh identity or a hash.
//! A pose may change without changing topology. A skipped frame may clear and
//! collect several times without ever recording a build.
#[derive(Default)]
pub(super) struct Previous {
	pos: Vec<[f32; 3]>,
	tri: Vec<[u32; 3]>,
	/// What stands at the front of these buffers (kept.rs).
	slots: Vec<super::kept::Slot>,
	submitted: bool,
	errors: u32,
}

impl Previous {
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
