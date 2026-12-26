//! Two independent critically limited secondary motions, solved in local head space.
//! A held frame never advances, and a camera cut or a teleport resets the springs.
use std::sync::Arc;
type V = [f32; 3];
type M = [f32; 12];
fn rot(m: &M, x: V) -> V {
	std::array::from_fn(|r| (0..3).map(|k| m[4 * r + k] * x[k]).sum())
}
fn at(m: &M, x: V) -> V {
	let r = rot(m, x);
	std::array::from_fn(|k| r[k] + m[k * 4 + 3])
}
fn unit(v: V) -> V {
	let d = dot(v, v).sqrt().max(1e-6);
	v.map(|x| x / d)
}
fn dot(a: V, b: V) -> f32 {
	a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn apply(o: [V; 3], x: V) -> V {
	std::array::from_fn(|k| o[0][k] * x[0] + o[1][k] * x[1] + o[2][k] * x[2])
}
#[derive(Default)]
struct Channel {
	offset: f32,
	velocity: f32,
}
impl Channel {
	fn step(&mut self, dt: f32, hz: f32, force: f32) -> f32 {
		let omega = std::f32::consts::TAU * hz;
		let sub = (dt * 240.).ceil().max(1.) as usize;
		let h = dt / sub as f32;
		for _ in 0..sub {
			self.velocity += h * (force - omega * omega * self.offset - 0.60 * omega * self.velocity);
			self.offset += self.velocity * h;
		}
		(self.offset / 0.098).tanh() * 0.95
	}
}
#[derive(Default)]
struct Tip {
	last: V,
	speed: V,
	vertical: Channel,
	sweep: Channel,
	x: f32,
	y: f32,
}
impl Tip {
	fn move_to(&mut self, anchor: V, forward: V, up: V, sign: f32, dt: f32, reset: bool) -> V {
		let diff = std::array::from_fn(|k| anchor[k] - self.last[k]);
		if reset || dot(diff, diff) > 2.25 {
			*self = Self {
				last: anchor,
				..Self::default()
			};
		} else if dt > 0.0001 {
			let blend = 1. - (-dt * 59.).exp();
			let acc = std::array::from_fn(|k| (diff[k] / dt - self.speed[k]) * blend / dt);
			self.speed = std::array::from_fn(|k| self.speed[k] + acc[k] * dt);
			let a = dot(acc, up);
			let b = dot(acc, forward);
			self.x = self
				.vertical
				.step(dt, 3.35 + sign * 0.19, (-1.48 * a - 0.14 * b).clamp(-112., 112.));
			self.y = self.sweep.step(dt, 2.95 - sign * 0.17, (-0.88 * b).clamp(-92., 92.));
			self.last = anchor;
		}
		[
			0.018 * self.x + 0.085 * self.y,
			sign * (-0.040 * self.x + 0.044 * self.y),
			0.092 * self.x + 0.008 * self.y,
		]
	}
}
pub(super) struct Flex {
	pub bone: usize,
	pub side: f32,
	pub weight: f32,
}
pub(super) struct Rig {
	pub joints: usize,
	head: usize,
	inv: M,
	flex: Vec<Flex>,
	tips: [Tip; 2],
	last: Option<f64>,
}
impl Rig {
	pub fn new(joints: usize, head: usize, inv: M, flex: Vec<Flex>) -> Self {
		Self {
			joints,
			head,
			inv,
			flex,
			tips: Default::default(),
			last: None,
		}
	}
	pub fn extend(&mut self, time: f64, xyz: V, axes: [V; 3], mats: &[M]) -> Arc<Vec<M>> {
		let delta = self.last.map_or(-1., |t| time - t) as f32;
		let reset = !(0.0..=0.105).contains(&delta);
		let dt = delta.clamp(0., 0.105);
		let head = &mats[self.head];
		let axes = axes.map(unit);
		let forward = unit(apply(axes, rot(head, rot(&self.inv, [1., 0., 0.]))));
		let up = unit(apply(axes, rot(head, rot(&self.inv, [0., 0., 1.]))));
		let offsets = [-1., 1.].map(|s| {
			let probe = apply(axes, at(head, at(&self.inv, [-0.28, s * 0.37, 1.37])));
			let anchor = std::array::from_fn(|k| xyz[k] + probe[k]);
			let d = self.tips[usize::from(s > 0.)].move_to(anchor, forward, up, s, dt, reset);
			rot(head, rot(&self.inv, d))
		});
		if reset || dt > 0.0001 {
			self.last = Some(time)
		}
		let mut out = Vec::with_capacity(mats.len() + self.flex.len());
		out.extend_from_slice(mats);
		for f in &self.flex {
			let d = offsets[usize::from(f.side > 0.)];
			let mut m = mats[f.bone];
			for k in 0..3 {
				m[4 * k + 3] += d[k] * f.weight
			}
			out.push(m);
		}
		Arc::new(out)
	}
}
