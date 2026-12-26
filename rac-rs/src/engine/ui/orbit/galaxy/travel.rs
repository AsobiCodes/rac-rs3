//! The chart's camera: it flies over the galaxy's floor from destination to destination. The same projection as `galactic` in
//! field.wgsl, so the discs stay on the spiral arms. Places are the owner's (`Destination::place`), never moved here.
use super::{Chart, Flight, Frame, Hit, Rect, rgb, smooth};

/// Rest distance from the camera to the selected destination.
const NEAR: f32 = 900.;
/// Discs closer to the camera than this have left the view.
const GONE: f32 = 330.;
const FLOOR: f32 = 253. * 1030.;
/// Where the selected disc rests (design units).
const REST: (f32, f32) = (640., 329.);

#[derive(Default)]
pub struct Camera {
	/// Floor x and y, distance, height of the destination looked at; and their speeds.
	at: [f32; 4],
	speed: [f32; 4],
	on: bool,
}
impl Camera {
	/// Critically damped, so a new destination in the middle of a flight bends the way instead of stopping it.
	pub fn step(&mut self, place: [f32; 3], dt: f32) {
		if !self.on {
			// The first look takes in the whole spiral, then dives.
			*self = Self { at: [place[0] * 0.15, place[1] * 0.15, 2500., 130.], speed: [0.; 4], on: true };
		}
		let away = (place[0] - self.at[0]).hypot(place[1] - self.at[1]);
		let goal = [place[0], place[1], NEAR + (away * 0.8).min(1100.), place[2]];
		for (j, rate) in [4.6, 4.6, 6.5, 4.6].into_iter().enumerate() {
			let gap = self.at[j] - goal[j];
			let push = (self.speed[j] + rate * gap) * dt;
			let fade = (-rate * dt).exp();
			self.at[j] = goal[j] + (gap + push) * fade;
			self.speed[j] = (self.speed[j] - rate * push) * fade;
		}
	}
	/// The shader's eye for this look.
	fn eye(&self, zoom: f32) -> [f32; 4] {
		let [x, y, far, high] = self.at;
		// Distance of the core; it must not be nought (the light comes from there).
		let core = far + y;
		let core = if core.abs() < 40. { 40_f32.copysign(core) } else { core };
		let depth = 1030. - core;
		let lift = REST.1 - 177. - zoom * (FLOOR - 930. * high) / far;
		[x, depth, zoom, lift + depth * 0.17]
	}
}

/// Screen place and distance of a point over the floor.
fn seen(eye: &[f32; 4], [x, y, high]: [f32; 3]) -> [f32; 3] {
	let z = 1030. - eye[1] - y;
	let k = eye[2] / z;
	[REST.0 + (x - eye[0]) * 930. * k, 177. + eye[3] - eye[1] * 0.17 + (FLOOR - 930. * high) * k, z]
}

impl Flight {
	pub(super) fn project(&mut self, c: &Chart) -> Frame {
		let t = self.clock;
		let mut eye = self.voyage.eye(1. + 0.21 * self.zoom);
		eye[0] += 7. * (t * 0.47).sin();
		eye[3] += 4. * (0.51 * t).sin();
		let mut coords: Vec<[f32; 4]> = Vec::with_capacity(c.rows.len());
		for (j, row) in c.rows.iter().enumerate() {
			let [x, y, z] = seen(&eye, row.place);
			let weight = smooth(self.focus[j]);
			let r = (24. * 930. * eye[2] / z.max(1.)).clamp(8., 40.) + weight * (46. + 17. * self.zoom);
			let bob = 3. * (row.surface.seed as f32 * 2.39 + t * 0.34).sin();
			coords.push([x, y + bob, if z > GONE { r * smooth((z - GONE) / 120.) } else { 0. }, z]);
		}
		let mut frame = Frame { eye, time: [t, smooth(self.intro), smooth(self.close), self.zoom], bodies: Vec::new(), models: Vec::new() };
		let mut order: Vec<_> = (0..coords.len()).collect();
		order.sort_by(|&i, &j| coords[j][3].total_cmp(&coords[i][3]));
		for j in order.into_iter().filter(|&j| j != c.selected).chain([c.selected]) {
			let [x, y, r, z] = coords[j];
			let b = c.rows[j].surface;
			// A list-only placeholder has no marker or globe hit.
			if b.seed == 0 || r < 6. {
				continue;
			}
			// Under a panel the list has the word.
			if !(0. ..1280.).contains(&x) || (312. ..958.).contains(&x) {
				let radius = r + 9.;
				self.hits.push((Rect::new(x - radius, y - radius, 2. * radius, 2. * radius), Hit::Destination(j), true));
			}
			frame.models.extend(b.model);
			frame.bodies.push([
				[x, y, r, z],
				rgb(b.sea, b.kind as u8 as f32),
				rgb(b.land, b.seed as f32),
				rgb(b.air, self.focus[j]),
				[(j == c.selected) as u8 as f32, (Some(j) == c.here) as u8 as f32, b.terrain, b.model.map_or(0., |m| (m.slot + 1) as f32)],
			]);
		}
		frame
	}
}

/// For the packs' tests: the smallest gap between two discs (ring included) when the camera rests on each of `places`, in design units.
/// The view is wider than any window (32:9).
pub fn smallest_gap(places: &[[f32; 3]]) -> f32 {
	let mut least = f32::MAX;
	for (i, p) in places.iter().enumerate() {
		let camera = Camera { at: [p[0], p[1], NEAR, p[2]], speed: [0.; 4], on: true };
		let eye = camera.eye(1.);
		let discs: Vec<_> = places
			.iter()
			.enumerate()
			.map(|(j, q)| (seen(&eye, *q), if i == j { 46. } else { 0. }))
			.filter(|(s, _)| s[2] > GONE && (-700. ..1980.).contains(&s[0]) && s[1] < 780.)
			.map(|([x, y, z], more)| [x, y, (24. * 930. / z).clamp(8., 40.) + more + 7.])
			.collect();
		for (n, a) in discs.iter().enumerate() {
			for b in &discs[..n] {
				least = least.min((a[0] - b[0]).hypot(a[1] - b[1]) - a[2] - b[2]);
			}
		}
	}
	least
}
