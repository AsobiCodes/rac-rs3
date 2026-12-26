//! The tram door of the Phoenix (maps 3 and 6): four nested glass shells that turn about one hinge. Open, their ribs stand together in the door's
//! plane and the glass of every shell trails behind and narrows to a tip at the hinge: eight spikes side by side on the sill.
//! The glass corners of the largest shell move by the door's angle to a flat ring between the arch and the innermost rib, cut
//! straight at the sill; the glass of the other shells goes to a line. Shut and on most of the way it is the game's glass. Ribs stay the game's.
//! Numbers: disc + RAM of save 0058. RAC_TUNE door_pane=0 = as the game; door_layers, door_in, door_out, door_y.
use crate::scene::MobyRec;
use rac_engine::devtune::f32 as tune;
use rac_engine::viewer::Posed;
use rac_formats::level::Texture;
use rac_formats::mesh::NO_PHASE;
use rac_formats::mobies::MobyClass;
use std::collections::HashMap;

/// (class, corners, faces) of the shells on the disc.
const SHELLS: [(u16, usize, usize); 2] = [(0x18dd, 179, 98), (0x18eb, 240, 134)];
/// Tips per shell: two surfaces, two ends.
const TIPS: usize = 4;
/// Corners between the two surfaces of a shell (outer 5.41, inner 5.27).
const BETWEEN: f32 = 5.34;

type V = [f32; 3];

fn tip(p: V) -> bool {
	p[0].abs() > 5.2 && p[1].hypot(p[2]) < 0.3
}

/// A surface ends in one triangle [side 0, tip, side 1]. A pane cut straight needs two corners there: a second tip and a triangle that has no
/// area as long as both lie at one place. The copies are the last corners and faces of the mesh (`pose` finds them there).
pub fn add_tips(c: &mut MobyClass, tex: &HashMap<u32, Texture>) {
	let (n, f) = (c.mesh.positions.len(), c.mesh.faces.len());
	if c.joints != 0 || !SHELLS.iter().any(|s| (s.1, s.2) == (n, f)) {
		return;
	}
	let mut found = Vec::new();
	for &(key, t) in &c.mesh.faces {
		let p = t.map(|i| c.mesh.positions[i as usize]);
		let Some(k) = (0..3).find(|&k| tip(p[k])) else { continue };
		if (0..3).filter(|&j| tip(p[j])).count() != 1 || !crate::glass_gloss::see_through(tex, key) {
			continue;
		}
		// The two corners after the tip, in the face's order: the first is side 1 when the order runs side 0, tip, side 1.
		let (next, before) = ((k + 1) % 3, (k + 2) % 3);
		found.push((key, t[k], if side(p[next]) { [t[before], u32::MAX, t[k]] } else { [t[k], u32::MAX, t[next]] }));
	}
	if found.len() != TIPS {
		return;
	}
	let phased = c.mesh.strip_phase.len() == f;
	for (key, from, face) in found {
		let (from, new) = (from as usize, c.mesh.positions.len() as u32);
		c.mesh.positions.push(c.mesh.positions[from]);
		twin(&mut c.mesh.uvs, from, new);
		twin(&mut c.mesh.colours, from, new);
		twin(&mut c.mesh.normals, from, new);
		twin(&mut c.normals, from, new);
		twin(&mut c.skin, from, new);
		c.mesh.faces.push((key, face.map(|i| if i == u32::MAX { new } else { i })));
		if phased {
			c.mesh.strip_phase.push(NO_PHASE);
		}
	}
	// No coloured tail: it goes on starting behind the last corner.
	if c.colour_start >= n {
		c.colour_start = c.mesh.positions.len();
	}
}

/// Keeps a list that is parallel to the corners parallel.
fn twin<T: Clone>(list: &mut Vec<T>, from: usize, count: u32) {
	if list.len() == count as usize {
		list.push(list[from].clone());
	}
}

/// The far side of a surface (longitude about the hinge 17 to 24 degrees) or the near one (1.6).
fn side(p: V) -> bool {
	p[1].atan2(p[2]).to_degrees() > 12.0
}

/// The shell in the door's frame: its turn about the hinge, its size, how far the pane has formed.
struct Door {
	sin: f32,
	cos: f32,
	size: f32,
	formed: f32,
	rank: usize,
}

impl Door {
	fn of(m: &MobyRec, size: f32) -> Option<Door> {
		let a = (-m.rows[1][2]).atan2(m.rows[2][2]);
		let t = ((-11.0 - a.to_degrees()) / 11.5).clamp(0.0, 1.0);
		// Beyond the open place (-26) no door stands.
		if t <= 0.0 || a.to_degrees() < -40.0 || size <= 1e-4 {
			return None;
		}
		let rank = [0.985, 0.95, 0.91].iter().filter(|&&s| size < s).count();
		Some(Door { sin: a.sin(), cos: a.cos(), size, formed: t * t * (3.0 - 2.0 * t), rank })
	}

	/// From the door's frame back into the shell's own.
	fn back(&self, p: V) -> V {
		[p[0], p[1] * self.cos - p[2] * self.sin, p[1] * self.sin + p[2] * self.cos]
	}

	fn shift(&self, p: &mut V, n: &mut V, far: bool, ring: &Ring) {
		let arc = p[0].atan2(p[1].hypot(p[2]));
		let layer = 2 * self.rank + usize::from(p[0].hypot(p[1]).hypot(p[2]) < BETWEEN);
		let r = if far && layer < ring.layers { ring.outer } else { ring.inner };
		let to = self.back([r * arc.sin(), ring.y + 0.01 * layer as f32, r * arc.cos()]).map(|x| x / self.size);
		let outward = p[0] * n[0] + p[1] * n[1] + p[2] * n[2] >= 0.0;
		let face = self.back([0.0, if outward { -1.0 } else { 1.0 }, 0.0]);
		for k in 0..3 {
			p[k] += (to[k] - p[k]) * self.formed;
			n[k] += (face[k] - n[k]) * self.formed;
		}
		let long = n[0].hypot(n[1]).hypot(n[2]);
		if long > 1e-4 {
			*n = n.map(|x| x / long);
		}
	}
}

struct Ring {
	inner: f32,
	outer: f32,
	y: f32,
	layers: usize,
}

/// The corners of one shell of a door that is (nearly) open; None = as the class has them.
pub fn pose(m: &MobyRec, c: &MobyClass, size: f32) -> Option<Posed> {
	let shell = SHELLS.iter().find(|s| s.0 == m.retail_id)?;
	let n = c.mesh.positions.len();
	if m.pose.is_some() || (n, c.mesh.faces.len()) != (shell.1 + TIPS, shell.2 + TIPS) || tune("door_pane", 1.) < 0.5 {
		return None;
	}
	let door = Door::of(m, size)?;
	let ring = Ring { inner: tune("door_in", 4.75), outer: tune("door_out", 5.45), y: tune("door_y", -0.12), layers: tune("door_layers", 2.0).clamp(1.0, 8.0) as usize };
	let (mut ps, mut ns) = crate::prop_stretch::pose(c, [1.0; 3]);
	let key = c.mesh.faces.last()?.0;
	let mut glass = vec![false; n];
	c.mesh.faces.iter().filter(|f| f.0 == key).flat_map(|f| f.1).for_each(|i| glass[i as usize] = true);
	for i in 0..ps.len() {
		// Behind the corners of the class: its gloss layer, which lies on the glass.
		if i >= n || glass[i] {
			let far = if tip(ps[i]) { i < n - TIPS || i >= n } else { side(ps[i]) };
			door.shift(&mut ps[i], &mut ns[i], far, &ring);
		}
	}
	Some((ps, ns))
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_open_pane_is_flat_and_straight_at_the_sill() {
		let a = (-23.0f32).to_radians();
		let door = Door { sin: a.sin(), cos: a.cos(), size: 1.0, formed: 1.0, rank: 0 };
		let ring = Ring { inner: 4.75, outer: 5.45, y: -0.12, layers: 1 };
		for (p, far) in [([5.414, 0.006, 0.028], false), ([5.414, 0.006, 0.028], true), ([3.827, 0.104, 3.826], false), ([0.0, 2.155, 4.963], true)] {
			let (mut q, mut n) = (p, [0.0, 0.0, 1.0]);
			door.shift(&mut q, &mut n, far, &ring);
			// Into the door's frame: no depth but the ring's, the radius of its side.
			let (y, z) = (q[1] * a.cos() + q[2] * a.sin(), -q[1] * a.sin() + q[2] * a.cos());
			assert!((y + 0.12).abs() < 1e-3, "{y}");
			assert!((q[0].hypot(z) - if far { 5.45 } else { 4.75 }).abs() < 1e-3);
			if p[0] > 5.0 { assert!(z.abs() < 0.05, "{z}"); }
		}
	}
}
