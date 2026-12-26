//! Point and line accents anchored to the displayed shot. Smoke and fine
//! sparks persist behind each motor. They never grow the damage model.
use super::{
	atlas,
	look_power::tune,
	look_wave,
	parts::{self, At, Card, hash},
	rows::{Cell, Class, Kind, Look, Part, When},
};
type V = [f32; 3];
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
	Dash,
	Lob,
	Motor,
	Needle,
	Scatter,
}

pub fn flight(shape: Shape) -> &'static Look {
	let (reach, gain) = match shape {
		Shape::Dash => (2.8, 0.96),
		Shape::Lob | Shape::Motor => (3.9, 0.98),
		Shape::Needle => (5., 1.45),
		Shape::Scatter => (1.75, 0.32),
	};
	let p = Part {
		kind: Kind::Trace(shape),
		class: Class::Sprite,
		when: When::Live,
		cell: Cell { layer: 0, first: atlas::C_DOT, frames: 1, grid: 4 },
		size: [0.12; 2],
		colour: [[1.; 4]; 2],
		life: 0.,
		additive: true,
		glow: 1.,
		tinted: false,
	};
	if shape == Shape::Scatter {
		return Box::leak(Box::new(Look { name: "PAL pellet", parts: Box::leak(Box::new([p])) }));
	}
	let light = Part {
		kind: Kind::LineLight { reach, gain, flick: 0.09, back: 0, tail: 0. },
		class: Class::Flash,
		tinted: true,
		size: [0.; 2],
		..p
	};
	Box::leak(Box::new(Look { name: "Traced shot", parts: Box::leak(vec![p, light].into_boxed_slice()) }))
}

pub(super) fn lerp(a: V, b: V, t: f32) -> V {
	std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t)
}
pub(super) fn distance(a: V, b: V) -> f32 {
	(0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>().sqrt()
}
pub(super) fn line(mut p: Part, a: V, b: V, width: f32, colour: [f32; 4], t: f32, out: &mut Vec<Card>) {
	p.cell.first = atlas::C_STREAK;
	p.size = [width, width * 0.42];
	p.colour = [colour, if p.when == When::Live { colour } else { [colour[0], colour[1], colour[2], 0.] }];
	out.push(parts::segment(&p, a, b, t, [1.; 4], 0., 1.));
}
pub(super) fn pin(mut p: Part, point: V, size: f32, colour: [f32; 4], t: f32, out: &mut Vec<Card>) {
	p.size = [size; 2];
	p.colour = [colour; 2];
	out.push(parts::base(&p, parts::K_SPRITE, point, t, [1.; 4], 0.));
}

pub(super) fn emit(mut p: Part, shape: Shape, at: &At<'_>, time: f32, q: u8, out: &mut Vec<Card>) {
	let a = at.pos;
	let b = at.to.unwrap_or(a);
	let len = distance(a, b);
	let hot = [2.6, 1.77, 0.65, 1.];
	match shape {
		Shape::Dash => {
			let size = tune("wfx_dash_size", 1.).clamp(0.5, 1.35);
			pin(p, a, 0.125 * size, hot, time, out);
			if len > 0.001 {
				let end = lerp(a, b, (0.57 / len).min(1.));
				line(p, a, end, 0.125 * size, [2.8, 0.82, 0.08, 1.], time, out);
				line(p, a, lerp(a, end, 0.62), 0.065 * size, hot, time, out);
			}
			p.cell.first = atlas::C_PUFF;
			pin(p, a, 0.31 * size, [1.6, 0.48, 0.035, 0.53], time, out);
		}
		Shape::Lob | Shape::Motor => {
			let motor = shape == Shape::Motor;
			let nozzle = lerp(a, b, ((if motor { 0.16 } else { 0.06 }) / len.max(0.001)).min(1.));
			if !motor {
				p.cell.first = atlas::C_RING;
				pin(p, a, 0.36, [2.55, 0.62, 0.055, 0.89], time, out);
			}
			p.cell.first = atlas::C_DOT;
			pin(p, nozzle, if motor { 0.21 } else { 0.12 }, hot, time, out);
			if len > 0.01 {
				line(p, nozzle, b, if motor { 0.44 } else { 0.22 }, [2.8, 0.57, 0.027, 0.97], time, out);
				line(p, nozzle, lerp(nozzle, b, 0.63), 0.15, hot, time, out);
			}
		}
		Shape::Needle => {
			if len < 0.015 {
				return;
			}
			let w = tune("wfx_needle_width", 1.).clamp(0.3, 1.45);
			line(p, a, b, 0.21 * w, [0.06, 2.4, 0.14, 0.93], time, out);
			line(p, a, b, 0.046 * w, [1.8, 2.7, 1.86, 1.], time, out);
			if at.normal == Some([0., 0., -1.]) { return; }
			let dir = std::array::from_fn(|k| a[k] - b[k]);
			for x in [0.31, 0.72] {
				let centre = lerp(b, a, x);
				let ring = look_wave::ring_loop(centre, dir, (len * 0.035).min(0.23), 12 + q as u32 * 6, 0., 0.);
				for (u, v) in look_wave::spans(&ring) {
					line(p, u, v, 0.045 * w, [0.6, 1.7, 0.68, 0.81], time, out);
				}
			}
			p.cell.first = atlas::C_STAR;
			pin(p, a, 0.47, [1.2, 2.6, 1.35, 1.], time, out);
		}
		Shape::Scatter => {
			let w = tune("wfx_pellet_size", 1.).clamp(0.4, 1.4);
			let fade = at.normal.map_or(1., |v| v[0].clamp(0., 1.)).sqrt();
			pin(p, a, 0.158 * w, [2.26, 3.04, 4.6, fade], time, out);
			if len > 0.002 {
				line(p, a, b, 0.052 * w, [0.19, 0.55, 2.15, 0.51 * fade], time, out);
			}
			p.cell.first = atlas::C_PUFF;
			pin(p, a, 0.315 * w, [0.12, 0.53, 2.86, 0.88 * fade], time, out);
		}
	}
}

pub(super) fn wake(mut p: Part, at: &At<'_>, time: f32, seed: u32, q: u8, out: &mut Vec<Card>) {
	if matches!(p.kind, Kind::Trace(Shape::Needle)) && at.normal == Some([0., 0., -1.]) {
		if let Some(end) = at.to {
			p.when = When::Birth;
			p.life = 0.064;
			let width = tune("wfx_needle_width", 1.).clamp(0.3, 1.45);
			line(p, at.pos, end, 0.10 * width, [0.24, 2.2, 0.54, 0.66], time, out);
		}
		return;
	}
	let Kind::Trace(shape @ (Shape::Motor | Shape::Lob)) = p.kind else { return };
	let Some(end) = at.to else { return };
	let d = distance(at.pos, end);
	if !(0.02..4.0).contains(&d) {
		return;
	}
	let motor = shape == Shape::Motor;
	p.when = When::Birth;
	p.class = Class::Trail;
	p.life = tune("wfx_exhaust_s", if motor { 0.19 } else { 0.26 }).clamp(0.01, 0.6);
	line(p, at.pos, end, if motor { 0.27 } else { 0.14 }, [2.5, 0.48, 0.035, 0.81], time, out);
	p.kind = Kind::Burst {
		count: if motor { 5 } else { 3 },
		speed: [0.47, 2.54],
		cone: 1.75,
		gravity: 5.,
		drag: 2.,
		stretch: 0.025,
		floor: -1.,
	};
	p.size = [0.046, 0.009];
	p.colour = [[2.7, 1.3, 0.08, 1.], [1., 0.17, 0.01, 0.]];
	parts::burst(&p, at, std::array::from_fn(|k| end[k] - at.pos[k]), seed, q, time, out);
	if motor || hash(seed, 100) < 0.32 {
		p.cell = Cell { layer: 0, first: atlas::C_NOISE, frames: 4, grid: 4 };
		p.class = Class::Smoke;
		p.additive = false;
		p.glow = 0.07;
		p.life = if motor { 0.49 } else { 0.32 };
		p.size = if motor { [0.32, 0.78] } else { [0.14, 0.41] };
		p.colour = [[0.37, 0.18, 0.09, if motor { 0.53 } else { 0.23 }], [0.12, 0.105, 0.11, 0.]];
		let mut c = parts::base(&p, parts::K_SPRITE, end, time, [1.; 4], 7.);
		for k in 0..3 {
			c.v0[k] = (hash(seed, k as u32 + 199) - 0.5) * 0.82;
		}
		c.m[0] = -2.1;
		out.push(c);
	}
}

pub fn spark_hit() -> &'static Look {
	let p = Part {
		kind: Kind::Burst { count: 7, speed: [0.6, 3.8], cone: 1.55, gravity: 8., drag: 2., stretch: 0.039, floor: -1. },
		class: Class::Spark,
		when: When::Birth,
		cell: Cell { layer: 0, first: atlas::C_DOT, frames: 1, grid: 4 },
		size: [0.037, 0.006],
		colour: [[2.9, 1.28, 0.15, 1.], [1., 0.19, 0.01, 0.]],
		life: 0.18,
		additive: true,
		glow: 0.87,
		tinted: false,
	};
	let pin = Part {
		kind: Kind::Flash,
		class: Class::Flash,
		cell: Cell { first: atlas::C_STAR, ..p.cell },
		size: [0.32, 0.045],
		life: 0.115,
		..p
	};
	let lamp = Part { kind: Kind::Light { reach: 1.85, gain: 1.6 }, colour: [[1., 0.44, 0.095, 1.]; 2], life: 0.16, ..p };
	Box::leak(Box::new(Look { name: "Pellet contact", parts: Box::leak(vec![p, pin, lamp].into_boxed_slice()) }))
}
