//! Join finished meshes in clip order, after the installed forms and pages have been selected.
use super::{Weapon, clip};
use rac_formats::mesh::Mesh;

impl Weapon {
	/// An older clip may want the bare body even if the current level has attachments.
	pub fn matches_form(&self, tables: &[clip::Table]) -> bool {
		let m = &self.mesh;
		if !tables.iter().any(|t| t.triangles == m.faces.len()) {
			return false;
		}
		let stamp = clip::stamp(&m.positions, m.faces.iter().map(|f| f.1));
		tables.iter().any(|t| t.triangles == m.faces.len() && t.stamp == stamp)
	}

	/// Pages already have separate keys. Never coalesce vertices, change UV tags or sort faces.
	pub fn append_part(&mut self, part: Self) -> Option<()> {
		let compatible = |m: &Mesh| {
			let n = m.positions.len();
			n > 0 && !m.faces.is_empty() && m.lit.is_none() && m.uvs.len() == n && m.normals.len() == n
				&& (m.colours.is_empty() || m.colours.len() == n)
				&& (m.strip_phase.is_empty() || m.strip_phase.len() == m.faces.len())
		};
		let (m, mut p) = (&mut self.mesh, part.mesh);
		if self.class != part.class || !compatible(m) || !compatible(&p)
			|| m.colours.is_empty() != p.colours.is_empty()
			|| part.textures.keys().any(|k| self.textures.contains_key(k)) {
			return None;
		}
		let base = u32::try_from(m.positions.len()).ok()?;
		let n = u32::try_from(p.positions.len()).ok()?;
		for (_, tri) in &mut p.faces {
			for i in tri {
				if *i >= n { return None; }
				*i = i.checked_add(base)?;
			}
		}
		if !m.strip_phase.is_empty() || !p.strip_phase.is_empty() {
			m.strip_phase.resize(m.faces.len(), rac_formats::mesh::NO_PHASE);
			m.extend_phases(&p, true);
		}
		m.positions.extend(p.positions);
		m.normals.extend(p.normals);
		m.uvs.extend(p.uvs);
		m.colours.extend(p.colours);
		m.faces.extend(p.faces);
		self.textures.extend(part.textures);
		Some(())
	}
}
