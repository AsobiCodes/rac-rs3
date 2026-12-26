//! A rigid R3 object can carry scale in its basis as well as a scalar.
//! The engine's Prop transform has a uniform scale and an orthogonal
//! rotation. Bake the missing stretch into a per-slot pose, never into
//! the shared class (other instances may have different dimensions).
use rac_engine::viewer::Posed;
use rac_formats::mobies::MobyClass;

type V = [f32; 3];

/// RAC_TUNE live_stretch: the new renderer draws stretched bodies itself. Off: it hands them to the old draw, whose light is another,
/// so a body the game lets breathe changed its draw (and its brightness) several times a second.
pub fn live() -> bool {
	rac_engine::devtune::f32("live_stretch", 1.) > 0.5
}

fn dot(a: V, b: V) -> f32 {
	a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Equal row lengths already go through the class / instance scale.
/// Ignore rounding noise, collapsed matrices and shear. Rotation and
/// reflection are handled by scene_draw::placed as usual.
pub fn factors(rows: [V; 3]) -> Option<V> {
	let s = rows.map(|r| dot(r, r).sqrt());
	if !s.iter().all(|v| v.is_finite() && *v > 1e-5) {
		return None;
	}
	// One draw for every size: the stretch may start where it cannot be seen, without a step in the shape.
	let noise = if live() { 1.002 } else { 1.025 };
	if largest(s) <= noise * s[0].min(s[1]).min(s[2]) {
		return None;
	}
	for (i, j) in [(0, 1), (0, 2), (1, 2)] {
		if dot(rows[i], rows[j]).abs() > 0.02 * s[i] * s[j] {
			return None;
		}
	}
	Some(s)
}

pub fn largest(s: V) -> f32 {
	s[0].max(s[1]).max(s[2])
}

fn normal(n: V, s: V) -> V {
	let v = std::array::from_fn(|i| n[i] / s[i]);
	let length = dot(v, v).sqrt();
	if length > 0.0 { v.map(|x| x / length) } else { v }
}

pub fn pose(c: &MobyClass, s: V) -> Posed {
	let mut ps = c.mesh.positions.clone();
	let mut ns = if c.normals.len() == ps.len() { c.normals.clone() } else { c.mesh.vertex_normals() };
	// The prop renderer expects the reflective passes at the end of
	// the same pose, in packet order, even for an unskinned object.
	for packet in &c.metal {
		ps.extend_from_slice(&packet.positions);
		ns.extend(packet.normals.iter().take(packet.positions.len()).copied());
		ns.resize(ps.len(), [0.0; 3]);
	}
	for p in &mut ps {
		*p = std::array::from_fn(|i| p[i] * s[i]);
	}
	for n in &mut ns {
		*n = normal(*n, s);
	}
	(ps, ns)
}

/// The bent bodies by the game's record: class, factors, pose. A body that keeps its stretch is not bent anew in every picture.
#[derive(Default)]
pub struct Kept {
	of: std::collections::HashMap<u32, (std::sync::Weak<MobyClass>, V, std::sync::Arc<Posed>)>,
	/// Bodies of this picture up to 0.5, 1, 2.5 % and above, and those bent anew; the pictures since the last line.
	count: [usize; 5],
	said: [usize; 4],
	wait: u32,
}

impl Kept {
	pub fn pose(&mut self, record: u32, c: &std::sync::Arc<MobyClass>, s: V) -> std::sync::Arc<Posed> {
		let over = largest(s) / s[0].min(s[1]).min(s[2]) - 1.0;
		self.count[if over <= 0.005 { 0 } else if over <= 0.01 { 1 } else if over <= 0.025 { 2 } else { 3 }] += 1;
		// Rounding of a turning body's rows is no new stretch.
		let same = |a: V| (0..3).all(|i| (a[i] - s[i]).abs() <= 1e-4 * s[i]);
		if let Some((_, _, p)) = self.of.get(&record).filter(|(k, a, _)| std::ptr::eq(k.as_ptr(), std::sync::Arc::as_ptr(c)) && same(*a)) {
			return p.clone();
		}
		self.count[4] += 1;
		if self.of.len() > 1024 {
			self.of.clear();
		}
		let p = std::sync::Arc::new(pose(c, s));
		self.of.insert(record, (std::sync::Arc::downgrade(c), s, p.clone()));
		p
	}

	/// After the last body of a picture: a line when the numbers changed, at most one in 300 pictures.
	pub fn tell(&mut self) {
		self.wait = self.wait.saturating_sub(1);
		let c = std::mem::take(&mut self.count);
		if self.wait == 0 && c[..4] != self.said {
			(self.wait, self.said) = (300, [c[0], c[1], c[2], c[3]]);
			eprintln!("rac3: stretched bodies: {} by 0.2 to 0.5 %, {} to 1 %, {} to 2.5 %, {} more; {} bent anew", c[0], c[1], c[2], c[3], c[4]);
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn comic_lift_and_mirrored_instance_retain_height() {
		for sign in [1.0, -1.0] {
			let rows = [[0.0, 1.0, 0.0], [sign, 0.0, 0.0], [0.0, 0.0, 0.5]];
			let s = factors(rows).unwrap();
			assert_eq!(s, [1.0, 1.0, 0.5]);
			let n = normal([1.0, 0.0, 1.0], s);
			assert!((dot(n, n) - 1.0).abs() < 1e-5);
			assert!(dot(n, [1.0, 0.0, -0.5]).abs() < 1e-5);
			assert_eq!(normal([0.0; 3], s), [0.0; 3]);
		}
	}

	#[test]
	fn skip_uniform_or_invalid_basis() {
		for z in [[0.0, 0.0, 2.0], [0.0, 0.0, 1.99], [0.0; 3], [0.2, 0.0, 1.0], [0.0, 0.0, f32::NAN]] {
			assert!(factors([[2.0, 0.0, 0.0], [0.0, 2.0, 0.0], z]).is_none());
		}
	}
}
