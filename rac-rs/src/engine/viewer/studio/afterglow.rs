//! Brief, world-space glints and cooling curls. Only the appearance of an
//! existing light drives these traces. All times use the game's visual clock.
//! Free camera movement changes the projection, never the trajectories.
use super::illumination::*;
const MAX_POINTS: usize = 420;
const MAX_TRACKS: usize = 196;
fn cross(a: Vec3, b: Vec3) -> Vec3 {
	[
		a[1] * b[2] - a[2] * b[1],
		a[2] * b[0] - a[0] * b[2],
		a[0] * b[1] - a[1] * b[0],
	]
}
fn rand(seed: &mut u32) -> f32 {
	*seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
	(*seed >> 8) as f32 / 16777216.
}
pub(in crate::viewer) struct Card {
	pub pos: [Vec3; 4],
	pub rgb: Vec3,
	pub opacity: f32,
	pub mark: u8,
	pub size: f32,
	pub phase: f32,
	pub additive: bool,
}
fn streak(eye: Vec3, start: Vec3, end: Vec3, width: f32) -> [Vec3; 4] {
	let side = mul(norm(cross(sub(end, start), sub(eye, start))), width);
	[sub(start, side), sub(end, side), add(end, side), add(start, side)]
}
fn puff(eye: Vec3, p: Vec3, radius: f32, theta: f32) -> [Vec3; 4] {
	let n = norm(sub(eye, p));
	let a = if n[2].abs() > 0.91 { [0., 1., 0.] } else { [0., 0., 1.] };
	let u = norm(cross(a, n));
	let v = cross(n, u);
	let (s, c) = theta.sin_cos();
	let x = mul(add(mul(u, c), mul(v, s)), radius);
	let y = mul(add(mul(u, -s), mul(v, c)), radius);
	[sub(sub(p, x), y), sub(add(p, x), y), add(add(p, x), y), add(sub(p, x), y)]
}
#[derive(Clone, Copy)]
struct Fleck {
	p: Vec3,
	v: Vec3,
	rgb: Vec3,
	age: f32,
	life: f32,
	width: f32,
	seed: f32,
	mist: bool,
}
#[derive(Clone, Copy)]
struct Track {
	color: Vec3,
	here: Vec3,
	old: Vec3,
	size: f32,
	fade: f32,
	kind: u8,
	paired: bool,
}
#[derive(Default)]
pub(in crate::viewer) struct Streaks {
	flecks: Vec<Fleck>,
	tracks: Vec<Track>,
	next: Vec<Track>,
	recent: Vec<(Vec3, f32, f32)>,
	serial: u32,
}
impl Streaks {
	pub(super) fn clear(&mut self) {
		self.flecks.clear();
		self.recent.clear();
		self.tracks.clear();
		self.next.clear();
		self.serial = 0;
	}
	pub(super) fn begin(&mut self) {
		self.next.clear();
	}
	pub(super) fn sample(&mut self, src: Cue) {
		if self.next.len() >= MAX_TRACKS || src.intensity < 0.043 || src.size > 0.42 || src.reach > 5.85 {
			return;
		}
		if self
			.next
			.iter()
			.rev()
			.take(7)
			.any(|p| length(sub(p.here, src.center)) < 0.021)
		{
			return;
		}
		self.next.push(Track {
			color: src.color,
			here: src.center,
			old: src.center,
			size: src.size,
			kind: src.kind,
			fade: (src.intensity * 3.4).min(1.),
			paired: false,
		});
	}
	fn join(&mut self, dt: f32) {
		for q in &mut self.next {
			let mut cost = (dt * 62.0 + 0.12).min(1.94);
			let mut found = None;
			for (i, p) in self.tracks.iter().enumerate() {
				if p.paired || p.kind != q.kind || (q.size - p.size).abs() > q.size * 0.68 || length(sub(q.color, p.color)) > 0.59 {
					continue;
				}
				let aim = add(p.here, mul(sub(p.here, p.old), 0.84));
				let d = length(sub(aim, q.here)) + 0.29 * length(sub(p.here, q.here));
				if d < cost {
					cost = d;
					found = Some(i)
				}
			}
			if let Some(i) = found {
				let p = &mut self.tracks[i];
				p.paired = true;
				q.old = p.here;
			}
		}
		std::mem::swap(&mut self.next, &mut self.tracks);
	}
	fn scatter(&mut self, light: Cue, near: bool) {
		let scale = (light.size * 1.22).clamp(0.135, 1.42);
		let mut seed = self.serial.wrapping_mul(357499);
		let warm = light.color[0] > light.color[2];
		// Different lobes of a hot explosion can illuminate the same smoke.
		let haze = if warm && light.size > 0.22 { 4 } else { 1 };
		let count = if near { 18 } else { 10 };
		for i in 0..(count + haze) {
			if self.flecks.len() >= MAX_POINTS {
				break;
			}
			let mist = i < haze;
			let a = rand(&mut seed) * std::f32::consts::TAU;
			let h = rand(&mut seed);
			let r = (1. - h * h).sqrt();
			let direction = [r * a.cos(), r * a.sin(), h * 1.36 - 0.18];
			let p = add(light.center, mul(direction, scale * (0.39 + rand(&mut seed) * 0.75)));
			let speed = if mist {
				1.56 + rand(&mut seed) * 1.58
			} else {
				4.6 + rand(&mut seed) * 11.94
			};
			let velocity = mul(direction, (scale + 0.34).sqrt() * speed);
			let life = if mist {
				0.397 + 0.31 * rand(&mut seed)
			} else {
				0.122 + 0.26 * rand(&mut seed)
			};
			let width = if mist {
				scale * (1.15 + 1.6 * rand(&mut seed))
			} else {
				(scale + 0.137) * (0.008 + 0.0195 * rand(&mut seed))
			};
			let rgb = if warm {
				[1., 0.21 + rand(&mut seed) * 0.44, 0.055 + rand(&mut seed) * 0.13]
			} else {
				light.color
			};
			self.flecks.push(Fleck {
				p,
				v: velocity,
				rgb,
				life,
				age: 0.,
				width,
				seed: rand(&mut seed),
				mist,
			});
		}
	}
	pub(super) fn respond(&mut self, eye: Vec3, dt: f32, frozen: bool, lamps: &[Cue]) {
		if frozen {
			return;
		}
		self.join(dt);
		self.flecks.retain_mut(|f| {
			f.age += dt;
			f.p = add(f.p, mul(f.v, dt));
			f.v = mul(f.v, (-dt * if f.mist { 2.8 } else { 3.9 }).exp());
			f.v[2] += dt * if f.mist { 1.87 } else { -10.1 };
			f.age < f.life
		});
		self.recent.retain_mut(|l| {
			l.1 -= dt;
			l.1 > 0.
		});
		self.serial = self.serial.wrapping_add(1);
		let mut new = 0;
		for &light in lamps.iter().take(10) {
			if !matches!(light.kind, 14..=18 | 26) || light.intensity < 0.415 || light.hits < 4 || light.size < 0.112 {
				continue;
			}
			let angular = light.size / length(sub(light.center, eye)).max(0.13);
			if !(0.008..0.61).contains(&angular) {
				continue;
			}
			let radius = 0.311 + 4.8 * light.size;
			if self
				.recent
				.iter()
				.any(|&(p, _, r)| length(sub(light.center, p)) < radius.max(r))
			{
				continue;
			}
			self.recent.push((light.center, 0.242, radius));
			self.scatter(light, angular > 0.027);
			new += 1;
			if new >= 3 {
				break;
			}
		}
	}
	pub(in crate::viewer) fn cards(&self, eye: Vec3, mut emit: impl FnMut(Card)) {
		for q in &self.tracks {
			let d = sub(q.here, q.old);
			let span = length(d);
			if !(0.038..1.78).contains(&span) || span < 0.741 * q.size || length(sub(eye, q.here)) < 0.41 {
				continue;
			}
			let pos = streak(
				eye,
				sub(q.here, mul(d, 1.08)),
				add(q.here, mul(d, 0.123)),
				(0.32 * q.size).clamp(0.012, 0.056),
			);
			emit(Card {
				pos,
				rgb: q.color,
				opacity: q.fade,
				mark: 40,
				size: span,
				phase: 0.,
				additive: true,
			});
		}
		for f in &self.flecks {
			let age = (f.age / f.life).clamp(0., 1.);
			let dist = length(sub(eye, f.p));
			if dist < 0.21 || f.width * 0.75 > dist {
				continue;
			}
			let fade = (1. - age) * (age * 21.).min(1.);
			if f.mist {
				let r = f.width * (0.46 + age * 1.51);
				let pos = puff(eye, f.p, r, f.seed * 6.28 + age * (1.48 * f.seed - 0.79));
				emit(Card {
					pos,
					rgb: f.rgb,
					opacity: fade * 0.368,
					mark: 42,
					size: r,
					phase: age,
					additive: false,
				});
			} else {
				let half = (dist * 0.00072).max(f.width);
				let vis = (f.width / half).min(1.);
				let start = sub(f.p, mul(f.v, 0.012 + f.seed * 0.023));
				let pos = streak(eye, start, f.p, half * 1.77);
				emit(Card {
					pos,
					rgb: f.rgb,
					opacity: fade * vis,
					mark: 41,
					size: f.width,
					phase: age,
					additive: true,
				});
			}
		}
	}
}
