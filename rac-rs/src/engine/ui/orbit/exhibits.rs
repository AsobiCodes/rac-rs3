//! Small machined props for menu subjects without a world mesh. Local +Z is up.
use super::{Asset, Mesh, Page, Rect};
use std::f32::consts::TAU;
pub const PAD: u16 = 0xf801;
pub const AUDIO: u16 = 0xf802;
pub const TROPHY: u16 = 0xf803;
pub const SHIP: u16 = 0xf804;
pub const REEL: u16 = 0xf805;
pub const CHIP: u16 = 0xf806;
pub const CONSOLE: u16 = 0xf807;
pub const BOOK: u16 = 0xf808;
pub const AMMO: u16 = 0xf809;
pub const MAP: u16 = 0xf80a;
pub const BOLT: u16 = 0xf80b;
const STEEL: u32 = 0x9caec0;
const SHELL: u32 = 0x253850;
const BLACK: u32 = 0x101727;
const GOLD: u32 = 0xfbb339;
const LAMP: u32 = 0x57f7ff;
const RUBBER: u32 = 0x0b121d;
pub struct Builder(pub Mesh);
type Point = [f32; 3];
fn unit(v: Point) -> Point {
	let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt().max(1e-8);
	v.map(|c| c / l)
}
fn axis(a: (f32, f32, u32), b: (f32, f32, u32)) -> Point {
	unit([b.0 - a.0, a.1 - b.1, 0.])
}
fn join(a: Point, b: Point) -> Point {
	if a[0] * b[0] + a[1] * b[1] < 0.46 {
		a
	} else {
		unit([a[0] + b[0], a[1] + b[1], 0.])
	}
}
impl Builder {
	fn vertex(&mut self, point: Point, normal: Point, color: u32) {
		self.0.positions.push(point);
		self.0.normals.push(unit(normal));
		self.0.colours.push([
			((color >> 16) & 255) as f32 * 0.52,
			((color >> 8) & 255) as f32 * 0.52,
			(color & 255) as f32 * 0.52,
			128.,
		]);
		self.0.uvs.push([0., 0.]);
	}
	fn quad(&mut self, a: u32, b: u32, c: u32, d: u32) {
		self.0.faces.extend([(0, [a, b, c]), (0, [b, d, c])]);
	}
	// Smooth normals along shallow profile changes. Preserve sharp boundaries on ledges.
	pub fn lathe(&mut self, c: Point, s: Point, n: usize, front: bool, profile: &[(f32, f32, u32)]) {
		let n = if n >= 12 { 96 } else { n };
		for (i, pair) in profile.windows(2).enumerate() {
			let (z0, r0, color) = pair[0];
			let (z1, r1, _) = pair[1];
			let normal = axis(pair[0], pair[1]);
			let lower = if i > 0 {
				join(normal, axis(profile[i - 1], pair[0]))
			} else {
				normal
			};
			let upper = if i + 2 < profile.len() {
				join(normal, axis(pair[1], profile[i + 2]))
			} else {
				normal
			};
			let base = self.0.positions.len() as u32;
			for j in 0..=n {
				let (v, u) = (TAU * (j as f32 + 0.5) / n as f32).sin_cos();
				let transform = |[x, y, z]: Point| if front { [x, -z, y] } else { [x, y, z] };
				for (z, r, a) in [(z0, r0, lower), (z1, r1, upper)] {
					let p = transform([r * u, r * v, z]);
					let norm = transform([u * a[0], v * a[0], a[1]]);
					self.vertex([0, 1, 2].map(|i| c[i] + p[i] * s[i]), [0, 1, 2].map(|i| norm[i] / s[i]), color);
				}
				if j > 0 {
					let a = base + (j as u32 - 1) * 2;
					self.quad(a, a + 2, a + 1, a + 3);
				}
			}
		}
	}
	pub fn cap(&mut self, p: Point, s: Point, col: u32, n: usize, front: bool) {
		let h = if front { s[1] } else { s[2] };
		let w = s[0].min(if front { s[2] } else { s[1] });
		let fillet = h.min(w) * if n >= 12 { 0.25 } else { 0.12 };
		let (dz, dr) = (fillet / h, fillet / w);
		let mut profile = vec![(-1., 0., col)];
		for side in [-1., 1.] {
			for i in 0..=6 {
				let t = if side < 0. { 6 - i } else { i };
				let (a, b) = (TAU * t as f32 / 24.).sin_cos();
				profile.push((side * (1. - dz + dz * a), 1. - dr + dr * b, col));
			}
		}
		profile.push((1., 0., col));
		self.lathe(p, s, n, front, &profile);
	}
	fn disc(&mut self, x: f32, y: f32, z: f32, r: f32, color: u32) {
		self.cap([x, y, z], [r, 0.07, r], color, 64, true);
	}
	/// Plane centres remain flat. The outer strips follow the rounded box's distance normal.
	fn block(&mut self, x: f32, y: f32, z: f32, w: f32, h: f32, d: f32, color: u32) {
		let span = [w, d, h];
		let center = [x, y, z];
		let r = (w.min(h) * 0.16).min(d * 0.78);
		let inner = span.map(|s| s - r);
		for axis in 0..3 {
			let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
			for side in [-1., 1.] {
				let base = self.0.positions.len() as u32;
				let sample = |j: usize, ax: usize| {
					let sign = if j < 6 { -1. } else { 1. };
					sign * (inner[ax] + r * (if j < 6 { 5 - j } else { j - 6 }) as f32 / 5.)
				};
				for i in 0..12 {
					for j in 0..12 {
						let mut p = [0.; 3];
						p[axis] = span[axis] * side;
						p[a] = sample(j, a);
						p[b] = sample(i, b);
						let core = [0, 1, 2].map(|k| p[k].clamp(-inner[k], inner[k]));
						let normal = unit([0, 1, 2].map(|k| p[k] - core[k]));
						self.vertex([0, 1, 2].map(|k| center[k] + core[k] + r * normal[k]), normal, color);
						if i * j > 0 {
							let q = base + ((i - 1) * 12 + j - 1) as u32;
							self.quad(q, q + 1, q + 12, q + 13);
						}
					}
				}
			}
		}
	}
	/// Continuous swept tube with an elliptical centreline and widened shoulders.
	fn handle(&mut self, dir: f32) {
		let base = self.0.positions.len() as u32;
		for i in 0..=96 {
			let t = TAU * 0.5 * i as f32 / 96.;
			let (sn, cs) = t.sin_cos();
			let center = [dir * (0.515 + 0.47 * sn + 0.06 * cs), 0., 0.34 + 0.327 * cs];
			let tangent = unit([dir * (0.47 * cs - 0.06 * sn), 0., -0.327 * sn]);
			let radius = 0.046 + 0.027 * cs.powi(6);
			for j in 0..=32 {
				let (v, u) = (TAU * j as f32 / 32.).sin_cos();
				let norm = [-tangent[2] * u, v, tangent[0] * u];
				self.vertex([0, 1, 2].map(|k| center[k] + radius * norm[k]), norm, GOLD);
				if i * j > 0 {
					let a = base + ((i - 1) * 33 + j - 1) as u32;
					self.quad(a, a + 1, a + 33, a + 34);
				}
			}
		}
	}
	fn pad(&mut self) {
		self.cap([0., 0., 0.15], [1.14, 0.32, 0.46], STEEL, 12, true);
		for sign in [-1., 1.] {
			self.cap([sign * 0.89, 0., -0.1], [0.44, 0.36, 0.76], SHELL, 12, true);
			self.disc(sign * 0.84, -0.36, 0.22, 0.36, BLACK);
			self.disc(sign * 0.36, -0.34, -0.1, 0.24, BLACK);
			self.disc(sign * 0.36, -0.46, -0.1, 0.17, RUBBER);
			self.block(-0.84, -0.46, 0.22, 0.23, 0.074, 0.05, STEEL);
			self.block(-0.84, -0.46, 0.22, 0.074, 0.23, 0.05, STEEL);
			self.disc(0.84 + sign * 0.17, -0.46, 0.22, 0.075, LAMP);
			self.disc(0.84, -0.46, 0.22 + sign * 0.17, 0.075, GOLD);
		}
		self.block(0., -0.32, 0.36, 0.29, 0.055, 0.04, LAMP);
	}
	fn cup(&mut self) {
		self.lathe(
			[0.; 3],
			[1.; 3],
			48,
			false,
			&[
				(-1., 0., SHELL),
				(-1., 0.6, SHELL),
				(-0.91, 0.65, GOLD),
				(-0.86, 0.65, SHELL),
				(-0.69, 0.49, GOLD),
				(-0.65, 0.4, GOLD),
				(-0.56, 0.15, GOLD),
				(-0.23, 0.12, GOLD),
				(-0.165, 0.275, GOLD),
				(-0.143, 0.335, GOLD),
				(-0.105, 0.401, GOLD),
				(-0.056, 0.461, GOLD),
				(0., 0.512, GOLD),
				(0.06, 0.554, GOLD),
				(0.133, 0.59, GOLD),
				(0.214, 0.617, GOLD),
				(0.308, 0.643, GOLD),
				(0.42, 0.663, GOLD),
				(0.56, 0.679, GOLD),
				(0.72, 0.69, STEEL),
				(0.756, 0.694, GOLD),
				(0.765, 0.711, GOLD),
				(0.78, 0.725, GOLD),
				(0.80, 0.731, GOLD),
				(0.828, 0.731, GOLD),
				(0.846, 0.721, GOLD),
				(0.859, 0.7, GOLD),
				(0.86, 0.652, GOLD),
				(0.851, 0.636, 0xad5716),
				(0.83, 0.63, 0xad5716),
				(0.27, 0.5, 0xad5716),
				(0.12, 0., GOLD),
			],
		);
		for dir in [-1., 1.] {
			self.handle(dir);
		}
		self.cap([0., -0.65, 0.34], [0.21, 0.042, 0.21], SHELL, 6, true);
		self.cap([0., -0.7, 0.34], [0.15, 0.042, 0.15], LAMP, 6, true);
	}
	fn shuttle(&mut self) {
		for dir in [-1., 1.] {
			self.cap([dir * 0.68, 0.17, 0.], [0.61, 0.57, 0.082], STEEL, 48, false);
			let tip = dir * 1.16;
			self.lathe(
				[tip, 0.26, 0.105],
				[0.125, 0.67, 0.235],
				48,
				true,
				&[
					(-1., 0., BLACK),
					(-1., 0.46, STEEL),
					(-0.88, 0.68, GOLD),
					(-0.42, 0.97, GOLD),
					(0.03, 1., SHELL),
					(0.14, 0.99, GOLD),
					(0.25, 0.965, GOLD),
					(0.57, 0.82, SHELL),
					(0.82, 0.55, STEEL),
					(0.98, 0.24, LAMP),
					(1., 0., LAMP),
				],
			);
			self.lathe(
				[dir * 0.68, 0.15, 0.05],
				[0.24, 0.74, 0.24],
				48,
				true,
				&[
					(-1., 0., BLACK),
					(-1., 0.7, GOLD),
					(-0.85, 0.88, SHELL),
					(-0.6, 1., SHELL),
					(0.38, 1., STEEL),
					(0.49, 1.015, SHELL),
					(0.77, 1.015, GOLD),
					(0.87, 1., SHELL),
					(1., 0.85, BLACK),
					(1., 0., BLACK),
				],
			);
			self.disc(dir * 0.68, -0.59, 0.05, 0.19, STEEL);
			self.disc(dir * 0.68, -0.65, 0.05, 0.14, LAMP);
		}
		self.lathe(
			[0.; 3],
			[1., 1., 0.78],
			16,
			true,
			&[
				(-1., 0., BLACK),
				(-1., 0.32, GOLD),
				(-0.49, 0.46, SHELL),
				(0.22, 0.46, STEEL),
				(0.54, 0.37, GOLD),
				(1.36, 0.08, BLACK),
				(1.38, 0., BLACK),
			],
		);
		// Curved canopy on a raised gasket, with two narrow protective hoops.
		self.cap([0., -0.07, 0.315], [0.29, 0.53, 0.068], SHELL, 48, false);
		self.lathe(
			[0., -0.05, 0.31],
			[0.268, 0.555, 0.245],
			48,
			true,
			&[
				(-1., 0., SHELL),
				(-0.94, 0.34, SHELL),
				(-0.74, 0.68, 0x114857),
				(-0.32, 0.95, SHELL),
				(-0.25, 0.975, 0x127294),
				(0., 1., 0x127294),
				(0.38, 0.925, SHELL),
				(0.44, 0.9, 0x127294),
				(0.74, 0.68, 0x127294),
				(0.94, 0.34, SHELL),
				(1., 0., SHELL),
			],
		);
	}
	fn speaker(&mut self) {
		self.block(0., 0., 0., 0.75, 1.02, 0.42, SHELL);
		self.block(0., -0.409, 0., 0.693, 0.96, 0.037, BLACK);
		for x in [-0.59, 0.59] {
			for z in [-0.87, 0.87] {
				self.cap([x, -0.452, z], [0.033, 0.012, 0.033], STEEL, 16, true);
			}
		}
		for (z, r) in [(-0.31, 0.58), (0.57, 0.27)] {
			self.lathe(
				[0., -0.48, z],
				[r, 0.17, r],
				48,
				true,
				&[
					(-1., 1., STEEL),
					(0.3, 1., BLACK),
					(0.51, 0.92, LAMP),
					(0.51, 0.86, RUBBER),
					(0.7, 0.75, BLACK),
					(-0.26, 0.39, GOLD),
					(0.34, 0.29, GOLD),
					(0.53, 0., GOLD),
				],
			);
		}
	}
	fn reel(&mut self) {
		self.cap([0.; 3], [0.91, 0.096, 0.91], RUBBER, 48, true);
		for y in [-0.16, 0.16] {
			self.cap([0., y, 0.], [1., 0.08, 1.], STEEL, 64, true);
			self.lathe(
				[0., y, 0.],
				[1., 0.09, 1.],
				80,
				true,
				&[(0.78, 0.92, SHELL), (1., 0.94, STEEL), (1., 0.97, STEEL), (0.8, 0.99, STEEL)],
			);
			for i in 0..6 {
				let t = i as f32 * TAU / 6.;
				let (x, z) = (t.cos() * 0.63, t.sin() * 0.63);
				self.cap([x, y - 0.079, z], [0.243, 0.012, 0.243], SHELL, 48, true);
				self.cap([x, y - 0.091, z], [0.215, 0.009, 0.215], RUBBER, 48, true);
			}
		}
		self.disc(0., -0.25, 0., 0.29, SHELL);
		self.disc(0., -0.36, 0., 0.16, GOLD);
		self.cap([0., -0.429, 0.], [0.076, 0.006, 0.076], SHELL, 6, true);
		for i in 0..6 {
			let t = (i as f32 + 0.5) * TAU / 6.;
			self.cap([t.cos() * 0.23, -0.318, t.sin() * 0.23], [0.02, 0.009, 0.02], STEEL, 16, true);
		}
	}
	fn hardware(&mut self, id: u16) {
		if id == AMMO {
			for i in -1..=1 {
				self.lathe(
					[0.59 * i as f32, 0., 0.],
					[1.; 3],
					24,
					false,
					&[
						(-0.8, 0., STEEL),
						(-0.8, 0.26, STEEL),
						(-0.72, 0.26, BLACK),
						(-0.65, 0.23, GOLD),
						(0.25, 0.23, STEEL),
						(0.34, 0.17, LAMP),
						(0.64, 0.17, LAMP),
						(0.83, 0., BLACK),
					],
				);
			}
		} else if id == BOLT {
			self.cap([0., 0., 0.48], [0.73, 0.73, 0.32], GOLD, 6, false);
			for i in 0..8 {
				self.cap([0., 0., 0.15 - i as f32 * 0.132], [0.38, 0.38, 0.09], STEEL, 24, false);
			}
		} else {
			self.block(0., 0., 0., 0.8, 0.98, 0.16, SHELL);
			self.block(0., -0.17, 0., 0.71, 0.86, 0.04, if id == BOOK { GOLD } else { STEEL });
			self.block(0., -0.23, 0.08, 0.61, 0.61, 0.04, BLACK);
			if id == CONSOLE {
				for (i, pos) in [0.27_f32, -0.23, 0.09].into_iter().enumerate() {
					let row = 0.41 - 0.34 * i as f32;
					self.block(0., -0.31, row, 0.46, 0.023, 0.025, STEEL);
					self.disc(pos, -0.32, row, 0.104, if i == 0 { GOLD } else { LAMP });
				}
			} else if id == CHIP {
				self.cap([0., -0.31, 0.08], [0.44, 0.055, 0.44], GOLD, 6, true);
				self.cap([0., -0.38, 0.08], [0.35, 0.055, 0.35], SHELL, 6, true);
				self.cap([0., -0.45, 0.08], [0.25, 0.055, 0.25], LAMP, 6, true);
			} else if id == MAP {
				for i in -3..=3 {
					self.block(i as f32 * 0.16, -0.28, 0.08, 0.009, 0.57, 0.02, 0x297493);
					self.block(0., -0.28, 0.08 + i as f32 * 0.16, 0.57, 0.009, 0.02, 0x297493);
				}
				self.disc(0.12, -0.32, 0.21, 0.14, GOLD);
				self.disc(-0.29, -0.32, -0.15, 0.08, LAMP);
			} else {
				for i in 0..5 {
					self.block(
						-0.06,
						-0.29,
						0.46 - i as f32 * 0.18,
						if i == 4 { 0.21 } else { 0.41 },
						0.04,
						0.025,
						if i == 0 { GOLD } else { LAMP },
					);
				}
			}
			if id == CHIP {
				for i in -3..=3 {
					for sign in [-1., 1.] {
						self.block(sign * 0.91, 0., i as f32 * 0.21, 0.16, 0.05, 0.06, GOLD);
					}
				}
			}
			self.block(0., -0.29, -0.69, 0.18, 0.046, 0.02, GOLD);
		}
	}
}
pub fn make(id: u16) -> Option<Asset> {
	let mut m = Builder(Mesh::new("Orbit".into()));
	match id {
		AUDIO => m.speaker(),
		PAD => m.pad(),
		TROPHY => m.cup(),
		SHIP => m.shuttle(),
		REEL => m.reel(),
		CHIP | CONSOLE | BOOK | AMMO | MAP | BOLT => m.hardware(id),
		_ => return None,
	}
	// This UV flag is confined to generated menu exhibits. Never tag a loaded mesh.
	for (uv, color) in m.0.uvs.iter_mut().zip(&m.0.colours) {
		let [r, g, b, _] = *color;
		let material = if b > 117. && g > 113. {
			3.
		} else if r > 90. && g > 65. && b < 60. {
			1.
		} else if b < 26. {
			4.
		} else {
			2.
		};
		*uv = [-4096., material];
	}
	Some((m.0, Default::default()))
}
pub fn place(p: &mut Page, id: u16, r: Rect) {
	p.model(Some(id), None);
	p.body = r;
	p.heading = if id == SHIP { -0.68 } else { 0.34 };
	p.grounded = id == TROPHY || id == AUDIO;
}
