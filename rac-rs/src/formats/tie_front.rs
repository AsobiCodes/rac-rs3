//! The side a tie is drawn from. The game leaves a triangle out that shows its back while the tie is nearer than the triangle's packet says
//! [C level 4: the tie draw 0x4c4928..0x4c4978 compares the instance's distance byte (at most 127; metres [I]) with packet entry byte +5 and
//! starts VU1 at 0x10 instead of 0x00 when it is smaller; VU1 L_1de8 then drops every strip triangle whose screen winding is not the
//! strip's]. A packet with 0 there is always drawn from both sides [C level 4: 4 of 75 classes have some or all such faces].
//! Seen by the winding `ties::tie_mesh_full` gives the faces, the right-hand normal points out of the body [C level 4: signed volume of
//! the closed classes is +0.9 to +1.0 of its largest value].

use crate::bytes::{span, u32_at, R};
use std::sync::Arc;

/// The one-sided triangles of a class (its nearest form, class units, right-hand normal = the side it is seen from).
pub type Faces = Arc<Vec<[[f32; 3]; 3]>>;

/// The one-sided triangles of a placed tie: `faces` through the column-major matrix `to`. Empty = nothing known. `both`: the ones that are
/// always drawn from both sides.
#[derive(Clone, Default)]
pub struct Front {
	pub faces: Faces,
	pub both: Faces,
	pub to: [f32; 16],
}

/// Per face of the class's nearest form whether the game knows a back of it; `count` = the faces the mesh decode made.
fn one_sided(data: &[u8], header: &[u8], count: usize) -> R<Vec<bool>> {
	let table = u32_at(header, 0)? as usize;
	let mut out = Vec::with_capacity(count);
	for entry in span(data, table, header[0x20] as usize * 16)?.chunks_exact(16) {
		let control = span(data, table + u32_at(entry, 0)? as usize, entry[8] as usize * 16)?;
		let strips = span(control, 0x2c, *control.get(0x23).ok_or("tie packet: short control block")? as usize * 4)?;
		let faces: usize = strips.chunks_exact(4).map(|s| (s[0] as usize).saturating_sub(2)).sum();
		out.resize(out.len() + faces, entry[5] > 0);
	}
	if out.len() != count { return Err(format!("tie sides: {} faces in the packets, {count} in the mesh", out.len())); }
	Ok(out)
}

/// The class's one-sided faces, and those with two sides; none where the packets do not agree with the mesh.
pub(crate) fn faces(data: &[u8], header: &[u8], mesh: &crate::mesh::Mesh) -> [Faces; 2] {
	let Ok(side) = one_sided(data, header, mesh.faces.len()) else { return Default::default() };
	[true, false].map(|one| Arc::new(mesh.faces.iter().zip(&side).filter(|(_, s)| **s == one).map(|((_, f), _)| f.map(|i| mesh.positions[i as usize])).collect()))
}

impl Front {
	fn turned(&self) -> bool {
		let m = &self.to;
		let c = |i: usize| [m[4 * i], m[4 * i + 1], m[4 * i + 2]];
		let (a, b, d) = (c(0), c(1), c(2));
		a[0] * (b[1] * d[2] - b[2] * d[1]) - a[1] * (b[0] * d[2] - b[2] * d[0]) + a[2] * (b[0] * d[1] - b[1] * d[0]) < 0.0
	}

	/// The triangles where they stand, each seen from the side of its right-hand normal, also in a mirrored placement.
	pub fn placed(&self) -> Vec<[[f32; 3]; 3]> {
		self.put(&self.faces)
	}

	/// The triangles with two sides where they stand.
	pub fn placed_both(&self) -> Vec<[[f32; 3]; 3]> {
		self.put(&self.both)
	}

	fn put(&self, faces: &[[[f32; 3]; 3]]) -> Vec<[[f32; 3]; 3]> {
		let m = &self.to;
		let at = |p: [f32; 3]| -> [f32; 3] { std::array::from_fn(|r| m[r] * p[0] + m[4 + r] * p[1] + m[8 + r] * p[2] + m[12 + r]) };
		let turned = self.turned();
		faces.iter().map(|t| if turned { [at(t[2]), at(t[1]), at(t[0])] } else { t.map(at) }).collect()
	}
}
