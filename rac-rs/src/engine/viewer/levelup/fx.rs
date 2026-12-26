//! Sparks and steam of the big weapon change, made from the clip's own events. Sparks: a small simulation (air, weight, bounces on the
//! weapon and the floor) made once, drawn as thin hot streaks. Steam: jets of many small puffs. No drawing in here.
use super::clip::{Clip, Kind, Row};
use super::hits::{each, Finder, Metal, Touch, Want};
use super::pose::{dot, point};
use std::f32::consts::{PI, TAU};

/// The film the numbers come from locks at this second.
const FILM_LOCK: f32 = 3.98;
const STEP: f32 = 1. / 240.;
/// Half the width of the biggest buffers.
pub const STREAKS: usize = 36_000;
pub const PUFFS: usize = 1_200;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Streak {
	p: [f32; 3],
	across: f32,
	c: [f32; 3],
	half: f32,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Puff {
	at: [f32; 4],
	look: [f32; 4],
	a: [f32; 3],
	b: [f32; 3],
	core: [f32; 3],
	core_at: [f32; 3],
}

struct Dice(u32);

impl Dice {
	fn one(&mut self) -> f32 {
		self.0 ^= self.0 << 13;
		self.0 ^= self.0 >> 17;
		self.0 ^= self.0 << 5;
		(self.0 >> 8) as f32 / 16_777_216.
	}
	fn from(&mut self, a: f32, b: f32) -> f32 {
		a + (b - a) * self.one()
	}
	fn bell(&mut self) -> f32 {
		(-2. * self.one().max(1e-6).ln()).sqrt() * (TAU * self.one()).cos()
	}
	fn bells(&mut self, s: f32) -> [f32; 3] {
		[self.bell() * s, self.bell() * s, self.bell() * s]
	}
	/// Spread to both sides on a scale of times.
	fn times(&mut self, middle: f32, s: f32) -> f32 {
		(middle + self.bell() * s).exp()
	}
}

fn add(a: [f32; 3], b: [f32; 3], k: f32) -> [f32; 3] {
	std::array::from_fn(|i| a[i] + b[i] * k)
}

fn unit(a: [f32; 3]) -> [f32; 3] {
	let l = dot(a, a).sqrt().max(1e-9);
	a.map(|x| x / l)
}

fn ray(a: f32) -> [f32; 3] {
	[0., a.cos(), a.sin()]
}

/// How thick the finished weapon is along its length.
struct Shape {
	lo: f32,
	hi: f32,
	z: f32,
	r: Vec<f32>,
}

impl Shape {
	fn new(points: impl Iterator<Item = [f32; 3]>, z: f32) -> Self {
		let p: Vec<_> = points.filter(|p| p.iter().all(|v| v.is_finite())).collect();
		let mut x: Vec<f32> = p.iter().map(|p| p[0]).collect();
		x.sort_unstable_by(f32::total_cmp);
		let at = |k: f32| x.get((x.len() as f32 * k) as usize).copied().unwrap_or(k);
		let (lo, hi) = (at(0.005), at(0.995).max(at(0.005) + 0.1));
		let mut bins = vec![Vec::new(); 20];
		for p in &p {
			let k = ((p[0] - lo) / (hi - lo) * 20.) as usize;
			// The grip hangs far below and is no part of the round body.
			if k < 20 && p[2] > z - 0.16 {
				bins[k].push(p[1].hypot(p[2] - z));
			}
		}
		let r = bins.into_iter().map(|mut b| {
			b.sort_unstable_by(f32::total_cmp);
			b.get(b.len() * 7 / 10).copied().unwrap_or(0.1).clamp(0.05, 0.3)
		}).collect();
		Self { lo, hi, z, r }
	}
	/// A place of the film's weapon (x from -0.2 to 1.12) on this one.
	fn x(&self, film: f32) -> f32 {
		self.lo + (film + 0.2) / 1.32 * (self.hi - self.lo)
	}
	fn radius(&self, x: f32) -> f32 {
		let k = ((x - self.lo) / (self.hi - self.lo) * 20. - 0.5).clamp(0., 19.);
		let (i, f) = (k as usize, k.fract());
		self.r[i] + (self.r[(i + 1).min(19)] - self.r[i]) * f
	}
	fn skin(&self, x: f32, a: f32, over: f32) -> [f32; 3] {
		add([x, 0., self.z], ray(a), self.radius(x) + over)
	}
}

struct Spark {
	t: f32,
	life: f32,
	w: f32,
	heat: f32,
	ember: bool,
	/// Its places, one per `STEP`.
	way: Vec<[f32; 3]>,
}

struct Flash {
	t: f32,
	/// In the room.
	at: [f32; 3],
	power: f32,
	fall: f32,
}

struct Wisp {
	t: f32,
	at: [f32; 3],
	v: [f32; 3],
	life: f32,
	size: [f32; 2],
	thick: f32,
	seed: f32,
}

pub struct Fx {
	sparks: Vec<Spark>,
	lights: Vec<Flash>,
	steam: Vec<Wisp>,
	lock: f32,
	/// Places on the pieces' own skins.
	metal: Vec<Metal>,
	middle: [f32; 3],
	pub cores: [[f32; 3]; 4],
	floor: f32,
}

/// When edges grind along a rail (second of the approved film). Where: hits.rs finds the pieces that really do.
const GRIND: [f32; 6] = [1.079, 1.293, 1.626, 1.736, 1.936, 2.308];

struct Burst {
	out: [f32; 3],
	n: f32,
	/// More of them than the film counts: its picture shows them thicker and denser.
	more: f32,
	speed: f32,
	cone: f32,
	life: f32,
	w: f32,
	embers: usize,
}

struct Maker<'a> {
	d: Dice,
	floor: f32,
	s: &'a Shape,
	f: Finder<'a>,
	sparks: Vec<Spark>,
	lights: Vec<Flash>,
	steam: Vec<Wisp>,
}

impl Maker<'_> {
	fn spark(&mut self, t: f32, mut p: [f32; 3], mut v: [f32; 3], life: f32, w: f32, heat: f32, ember: bool) {
		let life = life.min(2.4);
		let mut way = Vec::with_capacity((life / STEP) as usize + 2);
		let air = if ember { 0.5 } else { 2. };
		for _ in 0..(life / STEP) as usize + 2 {
			way.push(p);
			for i in 0..3 {
				v[i] += (if i == 2 { -6.5 } else { 0. } - air * v[i]) * STEP;
				p[i] += v[i] * STEP;
			}
			if p[2] < self.floor + 0.004 && (p[0] - 0.42).hypot(p[1]) < 0.92 {
				p[2] = self.floor + 0.004;
				v[2] = v[2].abs() * self.d.from(0.2, 0.5);
				let side = 0.12 * (v[2] * 3.).min(1.);
				v[0] = v[0] * 0.72 + self.d.bell() * side;
				v[1] = v[1] * 0.72 + self.d.bell() * side;
			}
		}
		self.sparks.push(Spark { t, life, w, heat, ember, way });
	}

	fn burst(&mut self, t: f32, p: [f32; 3], b: Burst) {
		let out = unit(b.out);
		for _ in 0..(b.n * b.more * 1.5) as usize {
			let d = unit(add(out, self.d.bells(1.), b.cone));
			let speed = b.speed * self.d.times(-0.25, 0.55);
			let (t, at) = (t + self.d.from(0., 0.028), add(p, self.d.bells(0.006), 1.));
			let (life, w, heat) = (b.life * self.d.times(0., 0.45), 0.62 * b.w * self.d.times(-0.1, 0.5), self.d.from(0.6, 1.2));
			self.spark(t, at, d.map(|x| x * speed), life, w, heat, false);
		}
		for _ in 0..b.embers {
			let d = unit(add(out, self.d.bells(1.), 0.8));
			let speed = b.speed * self.d.from(0.12, 0.4);
			let (at, life, w) = (add(p, self.d.bells(0.02), 1.), self.d.from(0.8, 1.7), self.d.from(0.0011, 0.0022));
			self.spark(t, at, d.map(|x| x * speed), life, w, 1., true);
		}
	}

	fn light(&mut self, t: f32, at: [f32; 3], power: f32, fall: f32) {
		self.lights.push(Flash { t, at, power, fall });
	}

	/// Steam under pressure: narrow and fast at the hole, slows down in the air, rolls up, thins out.
	#[allow(clippy::too_many_arguments)]
	fn jet(&mut self, t: f32, long: f32, at: [f32; 3], d: [f32; 3], speed: f32, n: usize, size: [f32; 2], life: f32, thick: f32, cone: f32) {
		let d = unit(d);
		for i in 0..n {
			let q = (i as f32 + self.d.one()) / n as f32;
			let push = (1. - q).max(0.).sqrt() * 0.75 + 0.25;
			let k = speed * push * self.d.from(0.75, 1.2);
			let v = add(d, self.d.bells(1.), cone).map(|x| x * k);
			let (life, thick) = (life * self.d.from(0.65, 1.25), thick * self.d.from(0.6, 1.) * (0.4 + 0.6 * push));
			let size = [size[0] * self.d.from(0.8, 1.3), size[1] * self.d.from(0.6, 1.35)];
			self.steam.push(Wisp { t: t + long * q, at, v, life, size, thick, seed: self.d.from(0., 99.) });
		}
	}
}

impl Fx {
	/// `points`: the finished weapon in its own frame; `floor`: its height; `metal`: the pieces' skins. `clip` must have its last places
	/// (rise, what is there when).
	pub fn new(clip: &Clip, floor: f32, points: impl Iterator<Item = [f32; 3]>, metal: Vec<Metal>) -> Self {
		let s = Shape::new(points, clip.axis_z);
		let mut m = Maker { d: Dice(0x5eed_1234), floor, s: &s, f: Finder::new(clip, &metal), sparks: Vec::new(), lights: Vec::new(), steam: Vec::new() };
		m.hits(clip);
		// A small scene (one body) brings its own events: no latches or rails of the big one.
		if !clip.same_weapon && !clip.one_body() {
			m.before(clip.lock / FILM_LOCK, clip.mech[0]);
		}
		m.vents(clip.lock);
		let Maker { sparks, lights, steam, .. } = m;
		let axis = |x: f32| [s.x(x), 0., s.z];
		Self { floor, sparks, lights, steam, lock: clip.lock, middle: axis(0.42), cores: [0.10, 0.30, 0.47, 0.72].map(|x| add(axis(x), [0., -0.06, 0.055], 1.)), metal }
	}
}

impl Maker<'_> {
	/// Bursts and their light only where two pieces of the weapon really come together at that time; none found = none.
	fn hits(&mut self, clip: &Clip) {
		let mut told = String::new();
		let events: Vec<_> = clip.events.iter().filter(|e| matches!(e.kind, Kind::Final | Kind::Slam) || e.kind == Kind::Lock && (e.weight >= 0.5 || self.d.one() < 0.45)).collect();
		let f = &self.f;
		let found = each(&events, |e| match e.kind {
			Kind::Final => f.blow(e.t, Want::Hard, 12, 0.055),
			Kind::Slam => f.blow(e.t, Want::Hard, 3, 0.08),
			_ => f.blow(e.t, Want::Near(point(&f.places(e.t).0, e.at)), 1, 1.),
		});
		for (e, at) in events.into_iter().zip(found) {
			let (t, w) = (e.t, e.weight);
			for (i, x) in at.iter().enumerate() {
				match e.kind {
					Kind::Final => {
						let (t, n) = (t + self.d.from(0., 0.03), self.d.from(28., 50.));
						self.burst(t, x.at, Burst { out: add(x.out, [(x.at[0] - 0.42) * 1.1, 0., 0.10], 1.), n, more: 1.15, speed: 3.4, cone: 0.55, life: 0.34, w: 0.0013, embers: 4 });
						if i < 3 {
							self.light(t, add(x.at, x.out, 0.07), if i == 0 { 3.2 } else { 2.2 }, 7.5);
						}
					}
					Kind::Slam => {
						self.burst(t, x.at, Burst { out: x.out, n: 16. + 22. * w, more: 1., speed: 2.6, cone: 0.6, life: 0.28, w: 0.0005, embers: 1 });
						if i == 0 {
							self.light(t, add(x.at, x.out, 0.06), 1.3, 13.);
						}
					}
					_ => {
						let (side, n, ember) = (self.d.bell() * 0.5, 7. + 16. * w * self.d.from(0.5, 1.5), usize::from(self.d.one() < 0.35));
						self.burst(t, x.at, Burst { out: add(x.out, [side, 0., 0.], 1.), n, more: 1., speed: 2.2, cone: 0.55, life: 0.24, w: 0.00045, embers: ember });
						self.light(t, add(x.at, x.out, 0.035), 0.4 + 0.8 * w, 18.);
					}
				}
			}
			told += &format!(" {:?} {t:.2} x{}", e.kind, at.len());
		}
		eprintln!("levelup: sparks where pieces meet:{told}");
	}

	/// The first latches, edges that grind along a rail, and the short jets while it opens.
	fn before(&mut self, k: f32, opens: f32) {
		let latch = self.s.skin(self.s.x(0.41), PI * 150. / 180., 0.012);
		for t in [0.585, 0.70, 0.80].map(|t| t * k) {
			for x in self.f.touches(t, Want::Moves, 1, 1.) {
				self.burst(t, x.at, Burst { out: x.out, n: 16., more: 1., speed: 1., cone: 0.8, life: 0.18, w: 0.00025, embers: 0 });
				self.light(t, add(x.at, x.out, 0.03), 0.1, 20.);
			}
		}
		let finder = &self.f;
		let rails = each(&GRIND, |t| {
			let t = (1.02 * k).max(opens + 0.1) + (t - 1.02) * k;
			let mut on: Option<Touch> = None;
			let mut way = Vec::new();
			for z in 0..16 {
				let now = t + z as f32 * 0.011;
				if z % 4 == 0 {
					// The same edge goes on as long as it really touches.
					on = finder.touches(now, on.map_or(Want::Moves, |w| Want::Same(w.on.piece, w.at)), 1, 1.).pop().filter(|x| x.speed > 0.15);
				}
				let Some(x) = on else { break };
				let Some(row) = finder.places(now).1.get(x.on.piece as usize).copied().filter(|r| *r != super::pose::NONE) else { break };
				way.push((now, point(&row, x.on.at), x));
			}
			way
		});
		for (z, (now, p, x)) in rails.into_iter().flat_map(|w| w.into_iter().enumerate()) {
			self.burst(now, p, Burst { out: add(unit(x.slide), x.out, 0.9), n: 4., more: 1., speed: 2.9, cone: 0.16, life: 0.24, w: 0.00045, embers: 0 });
			if z % 3 == 0 {
				self.light(now, add(p, x.out, 0.03), 0.45, 20.);
			}
		}
		let l = ray(PI * 150. / 180.);
		self.leak(0.60 * k, 0.16, latch, add([0.55, 0., 0.1], l, 0.8), 1.1, 34, [0.006, 0.055], 0.34, 0.55);
		self.leak(0.80 * k, 0.12, latch, add([-0.5, 0., 0.], l, 1.), 1.2, 26, [0.008, 0.07], 0.36, 0.5);
		for (t, x, a, dx) in [(1.06, 0.10, 2.7, -0.5), (1.30, 0.33, 3.5, 0.3), (1.60, 0.52, 2.5, 0.4), (1.80, 0.46, 3.9, -0.4)] {
			let at = self.s.skin(self.s.x(x), a, 0.012);
			self.leak(t * k, 0.16, at, add(ray(a), [dx, 0., 0.], 1.), 1.5, 34, [0.007, 0.085], 0.40, 0.42);
		}
		for (t, x, a, dx) in [(2.44, 0.62, 3.7, 0.5), (2.95, 0.18, 2.6, -0.6), (3.34, 0.92, 3.3, 0.7)] {
			let at = self.s.skin(self.s.x(x), a, 0.012);
			self.leak(t * k, 0.18, at, add(ray(a), [dx, 0., 0.], 1.), 1.7, 40, [0.008, 0.10], 0.46, 0.45);
		}
	}

	/// A jet out of the weapon itself: it starts at the place of the skin nearest to `at` (weapon frame) that is there and seen.
	#[allow(clippy::too_many_arguments)]
	fn leak(&mut self, t: f32, long: f32, at: [f32; 3], d: [f32; 3], speed: f32, n: usize, size: [f32; 2], life: f32, thick: f32) {
		let root = self.f.places(t).0;
		let Some(p) = self.f.skin(t, point(&root, at)) else { return };
		// Back into the weapon's frame, which the steam moves with.
		let q: [f32; 3] = std::array::from_fn(|i| p[i] - root[i][3]);
		let p = std::array::from_fn(|k| (0..3).map(|i| root[i][k] * q[i]).sum());
		self.jet(t, long, p, d, speed, n, size, life, thick, 0.12);
	}

	/// The great hiss at the lock, and dust blown out from under the weapon in uneven gusts.
	fn vents(&mut self, lock: f32) {
		for (x, a, dx, speed, n) in [(-0.05, 2.45, -1.0, 2.6, 80), (-0.04, 3.75, -1.1, 2.4, 70), (0.335, 2.35, -0.25, 2.2, 72), (0.335, 4.0, -0.1, 2.0, 60), (0.655, 2.75, 0.35, 2.1, 64), (0.99, 2.6, 0.8, 1.8, 46)] {
			let (t, at) = (lock + 0.015 + 0.03 * self.d.one(), self.s.skin(self.s.x(x), a, 0.012));
			self.leak(t, 0.36, at, add(ray(a), [dx, 0., 0.10], 1.), speed * 1.1, n, [0.009, 0.115], 0.62, 0.38);
		}
		for a in [3.3f32, 3.9, 4.5, 5.2, 2.6, 0.6, 1.6] {
			let d = [(a + self.d.bell() * 0.2).cos(), (a + self.d.bell() * 0.2).sin(), 0.10];
			let (t, speed, n) = (lock + 0.03 + 0.05 * self.d.one(), self.d.from(1.1, 2.3), self.d.from(14., 26.) as usize);
			self.jet(t, 0.10, add([0.42, 0., self.floor + 0.05], d, 0.30), d, speed, n, [0.03, 0.14], 0.70, 0.10, 0.20);
		}
	}
}

/// What the picture needs to know: the eye, its right and up, and how many points one metre at distance 1 covers.
pub struct Eye {
	pub at: [f32; 3],
	pub right: [f32; 3],
	pub up: [f32; 3],
	pub points: f32,
}

/// Dull red, orange, yellow, white: `l` = what is left of its life.
fn bright(l: f32) -> [f32; 3] {
	let line = |v: [f32; 4], at: [f32; 4]| {
		let i = (0..3).rfind(|&i| l >= at[i]).unwrap_or(0);
		v[i] + (v[i + 1] - v[i]) * ((l - at[i]) / (at[i + 1] - at[i])).clamp(0., 1.)
	};
	let k = line([2.5, 9., 24., 70.], [0., 0.25, 0.7, 1.]);
	[k, k * line([0.06, 0.17, 0.36, 0.66], [0., 0.3, 0.7, 1.]), k * line([0.004, 0.012, 0.06, 0.30], [0., 0.3, 0.7, 1.])]
}

fn ribbon(out: &mut Vec<Streak>, e: &Eye, p: &[[f32; 3]], w: &[f32], c: &[[f32; 3]]) {
	if out.len() + 6 * p.len() > STREAKS {
		return;
	}
	let mut last = None;
	for i in 0..p.len() {
		let (a, b) = (p[i.saturating_sub(1)], p[(i + 1).min(p.len() - 1)]);
		let to = add(p[i], e.at, -1.);
		let side = unit(super::pose::cross(add(b, a, -1.), to));
		let per = e.points / dot(to, to).sqrt().max(0.05);
		// Thinner than a point: a point wide and as much darker.
		let half = w[i] * per;
		let (wide, k) = ((half.max(0.5) + 1.5) / per, (half * 2.).min(1.));
		let at = |s: f32| Streak { p: add(p[i], side, s * wide), across: s, c: c[i].map(|x| x * k), half: half.max(0.5) + 1.5 };
		let now = [at(-1.), at(1.)];
		if let Some([x, y]) = last.replace(now) {
			out.extend([x, y, now[1], x, now[1], now[0]]);
		}
	}
}

impl Fx {
	/// An arc jumps from one metal part to another one close by, both on the side that is seen, and bends only towards the eye: it never
	/// leaves the weapon's outline. None = no such two parts found.
	fn arc(&self, d: &mut Dice, places: &[Row], e: &Eye) -> Option<[[f32; 3]; 10]> {
		let n = self.metal.len();
		let mut any = |d: &mut Dice| {
			let m = self.metal.get((d.one() * n as f32) as usize)?;
			let row = places.get(m.piece as usize).filter(|r| **r != super::pose::NONE)?;
			let (p, tip) = (point(row, m.at), point(row, add(m.at, m.out, 1.)));
			(dot(add(tip, p, -1.), unit(add(e.at, p, -1.))) > 0.25).then_some((m.piece, p))
		};
		let (one, a) = (0..40).find_map(|_| any(d))?;
		let b = (0..400).find_map(|_| any(d).filter(|&(two, b)| {
			let way = add(b, a, -1.);
			two != one && (0.025..0.085).contains(&dot(way, way).sqrt())
		}))?.1;
		let to = unit(add(e.at, a, -1.));
		let side = unit(super::pose::cross(to, add(b, a, -1.)));
		Some(std::array::from_fn(|i| {
			let w = i as f32 / 9.;
			let loose = (PI * w).sin();
			let on = add(a, add(b, a, -1.), w);
			add(add(on, to, 0.003 + 0.012 * loose), side, d.bell() * 0.004 * loose)
		}))
	}

	/// `places`: where the pieces stand now.
	pub fn streaks(&self, t: f32, breath: f32, places: &[Row], e: &Eye) -> Vec<Streak> {
		let mut out = Vec::new();
		for (i, s) in self.sparks.iter().enumerate() {
			// The film shows a burst a little before the clip's own time of the hit.
			let k = t - s.t + 0.010;
			if !(0. ..s.life).contains(&k) {
				continue;
			}
			let l = 1. - k / s.life;
			let open = 0.0184 * if s.ember { 0.5 } else { 1. };
			let mut p = [k - open, k - open * 0.5, k].map(|k| {
				let k = k.max(0.) / STEP;
				let (a, f) = (k as usize, k.fract());
				let at = |i: usize| s.way[i.min(s.way.len() - 1)];
				add(at(a), add(at(a + 1), at(a), -1.), f)
			});
			let d = add(p[2], e.at, -1.);
			let d = dot(d, d).sqrt().max(0.05);
			let w = if s.ember { s.w * (0.6 + 0.4 * l) * (d / 0.5).min(1.) } else { s.w * (0.55 + 0.45 * l) * (d / 0.8).min(1.) };
			let long = add(p[2], p[0], -1.);
			if dot(long, long).sqrt() < w * 2.2 {
				p[0][0] -= w * 1.1;
				p[2][0] += w * 1.1;
			}
			let k = s.heat * (0.8 + 0.35 * (t * 90. + i as f32 * 7.).sin() * (1. - l)) * if s.ember { 0.55 } else { 1. };
			let c = bright(l * if s.ember { 0.8 } else { 1. }).map(|x| x * k);
			let by = |m: [f32; 3]| std::array::from_fn(|i| c[i] * m[i]);
			ribbon(&mut out, e, &p, &[0.1 * w, 0.62 * w, w], &[by([0.30, 0.16, 0.08]), by([0.75, 0.6, 0.5]), c]);
		}
		if breath > 0.01 {
			let mut d = Dice(0x9e37_79b9 ^ ((t * 28.) as u32 + 1).wrapping_mul(0x85eb_ca6b));
			for _ in 0..if breath > 0.1 { 3 } else { 1 } {
				let Some(p) = self.arc(&mut d, places, e) else { continue };
				ribbon(&mut out, e, &p, &[0.0008; 10], &[[10.5, 21., 30.]; 10]);
			}
		}
		out
	}

	/// The far ones first.
	pub fn puffs(&self, t: f32, heat: f32, core: f32, root: &Row, e: &Eye) -> Vec<Puff> {
		let after = (t - self.lock).max(0.);
		let hot = if t >= self.lock { (-after * 5.).exp() } else { 0. };
		let (cool, warm) = (1.6 * core + 1.2 * hot, 0.07 * heat + 0.45 * hot);
		let light = [0.12 * cool + warm, 0.55 * cool + 0.34 * warm, cool + 0.07 * warm];
		let middle = point(root, self.middle);
		let mut out: Vec<(f32, Puff)> = Vec::new();
		for s in &self.steam {
			let k = (t - s.t) / s.life;
			if !(0. ..1.).contains(&k) {
				continue;
			}
			let (age, sd) = (k * s.life, s.seed);
			let mut x = add(s.at, s.v, (1. - (-5.5 * age).exp()) / 5.5);
			let q = (age * 3.2).min(1.) * 0.055;
			x = add(x, [(x[1] * 17. + sd + t * 4.).sin(), (x[2] * 15. + sd * 1.7 + t * 3.4).sin(), (x[0] * 16. + sd * 0.6 + t * 3.8).sin()], q);
			x[2] += 0.16 * age.powf(1.3);
			let mut x = point(root, x);
			x[2] = x[2].max(self.floor + 0.03);
			let size = s.size[0] + (s.size[1] - s.size[0]) * k.powf(0.62);
			let d = add(x, e.at, -1.);
			let far = dot(d, d).sqrt();
			let thick = s.thick * (k * 14.).min(1.) * (1. - k).powf(1.25) * ((far - 0.1).max(0.) * 5.).min(1.);
			let turn = sd + k * if sd % 2. > 1. { 1.1 } else { -1.1 };
			let (sn, cs) = turn.sin_cos();
			let c = add(middle, x, -1.);
			let near = (0.016 / (dot(c, c) + 0.01)).min(1.6);
			let a = std::array::from_fn(|i| e.right[i] * cs + e.up[i] * sn);
			let b = std::array::from_fn(|i| e.up[i] * cs - e.right[i] * sn);
			out.push((far, Puff { at: [x[0], x[1], x[2], size], look: [sd, k, thick, 0.], a, b, core: light.map(|v| v * near), core_at: middle }));
		}
		out.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
		out.into_iter().map(|p| p.1).take(PUFFS).collect()
	}

	/// The six strongest lights of the hits: place in the room, power.
	pub fn lights(&self, t: f32) -> [([f32; 3], f32); 6] {
		let mut l: Vec<_> = self.lights.iter().filter(|l| (0. ..0.5).contains(&(t - l.t))).map(|l| (l.at, l.power * (-(t - l.t) * l.fall).exp())).collect();
		l.sort_unstable_by(|a, b| b.1.total_cmp(&a.1));
		std::array::from_fn(|i| l.get(i).copied().unwrap_or_default())
	}
}
