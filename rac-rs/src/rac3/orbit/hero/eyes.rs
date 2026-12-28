//! RAC_TUNE=face_probe=1. Use the same posed positions as stage3/reshape.
//! A front orthographic ray through each iris sample tests the white surface
//! independently of stage yaw, lighting and textures. It cannot test the lids.
use super::{Act, Body, MobyClass};

pub(super) struct Probe {
	centres: [usize; 2],
	white: Vec<[usize; 3]>,
	last: Option<(Act, [Option<bool>; 2])>,
}

impl Probe {
	pub(super) fn read(c: &MobyClass) -> Option<Box<Self>> {
		// The suit's rskin tags are encoded by Wardrobe, as decoded by stage3/model.
		let material = |i: usize| c.mesh.uvs.get(i).map(|uv| ((uv[0] - 256.) / 8.).round() as u8);
		let mut iris = [Vec::new(), Vec::new()];
		let mut white = Vec::new();
		for &(_, face) in &c.mesh.faces {
			let f = face.map(|v| v as usize);
			if f.iter().all(|&i| material(i) == Some(13)) {
				white.push(f);
			} else if f.iter().all(|&i| material(i) == Some(5)) {
				for i in f {
					iris[usize::from(c.mesh.positions[i][1] > 0.)].push(i);
				}
			}
		}
		if white.is_empty() || iris.iter().any(Vec::is_empty) {
			eprintln!("face_probe: menu suit missing iris or white triangles");
			return None;
		}
		let centres = iris.map(|mut indices| {
			indices.sort_unstable();
			indices.dedup();
			// Closest drawn vertex to the rest iris centre in the front plane.
			let mean = [1, 2].map(|k| indices.iter().map(|&i| c.mesh.positions[i][k]).sum::<f32>() / indices.len() as f32);
			let d = |i: usize| {
				let [_, y, z] = c.mesh.positions[i];
				(y - mean[0]).hypot(z - mean[1])
			};
			indices.into_iter().min_by(|&a, &b| d(a).total_cmp(&d(b))).unwrap()
		});
		eprintln!("face_probe: menu iris samples={centres:?} joints={:?} white triangles={}",
			centres.map(|i| c.skin[i].joints), white.len());
		Some(Box::new(Self { centres, white, last: None }))
	}

	pub(super) fn observe(&mut self, body: &Body, mats: &[[f32; 12]], id: u16, t: f32, (act, frame, u): (Act, usize, f32)) {
		let posed = |i: usize| body.skin[i].skin_position(&body.positions[i], mats, body.unit);
		let eyes = self.centres.map(posed);
		let mut gap: [Option<f32>; 2] = [None; 2];
		for face in &self.white {
			let tri = face.map(posed);
			for (i, p) in eyes.iter().enumerate() {
				if let Some(y) = height(tri, *p) {
					// The stage looks from -Y. Positive means the white lies in front.
					let d = p[1] - y;
					gap[i] = Some(gap[i].map_or(d, |old| old.max(d)));
				}
			}
		}
		let now = (act, gap.map(|d| d.map(|g| g > 0.)));
		if self.last != Some(now) {
			self.last = Some(now);
			eprintln!("face_probe: menu={id:04x} t={t:.3} act={act:?} frame={frame} blend={u:.3} white_in_front={:?} signed_gap={gap:?}", now.1);
		}
	}
}

// Barycentric depth of a triangle projected onto XZ.
fn height([a, b, c]: [[f32; 3]; 3], p: [f32; 3]) -> Option<f32> {
	let cross = |q: [f32; 3], r: [f32; 3]| (q[0] - a[0]) * (r[2] - a[2]) - (q[2] - a[2]) * (r[0] - a[0]);
	let det = cross(b, c);
	if det == 0. { return None }
	let u = cross(p, c) / det;
	let v = cross(b, p) / det;
	(u >= 0. && v >= 0. && u + v <= 1.).then(|| a[1] + u * (b[1] - a[1]) + v * (c[1] - a[1]))
}
