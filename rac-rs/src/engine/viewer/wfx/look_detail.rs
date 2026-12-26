//! PAL accents on the sampled path. The source supplies all endpoints and births.
//! Carrier parts keep their palette, width, scroll, smoke and light controls.
use super::look_trace::{distance, lerp, line, pin};
use super::{
	atlas, lamp,
	look_power::tune,
	parts::{self, At, Card, Light, hash},
	rows::{Cell, Class, Kind, Look, Part, When},
};
use std::f32::consts::TAU;
type V = [f32; 3];

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Detail {
	Rift,
	Hydra,
	Venom,
	Disc,
	Agent,
	Turret,
	Round,
	Bomblet,
	Molten,
	Intake,
	Eject,
	Morph,
	Salvo,
}

pub fn compose(base: &'static Look, style: Detail) -> &'static Look {
	use Detail::*;
	let mut v = Vec::new();
	for mut p in base.parts.iter().copied() {
		match p.kind {
			// A sweep is a thin carrier under the detail. Keep the retail model visible.
			Kind::Beam { .. } if matches!(style, Venom | Disc | Hydra | Intake | Morph | Rift | Molten) => {
				p.size = p.size.map(|x| x * if style == Molten { 0.52 } else { 0.64 });
				for c in &mut p.colour {
					c[3] *= match style {
						Intake => 0.13,
						Hydra => 0.31,
						_ => 0.54,
					};
				}
				if style != Molten {
					p.tinted = true;
				}
			}
			_ if matches!(style, Salvo | Bomblet) && p.when != When::Live => continue,
			Kind::LineLight { reach, gain, .. } if style == Hydra => {
				p.tinted = true;
				// Fade the last observed span, never spawn a hit at the hand
				// when 1195's target disappears.
				let life = tune("wfx_hydra_decay_s", 0.40);
				if life > 0. {
					v.push(Part {
						kind: Kind::LineLight { reach, gain, flick: 0., back: 0, tail: 0. },
						when: When::Death, life, ..p
					});
				}
			}
			Kind::LineLight { .. } if style == Morph => p.tinted = true,
			Kind::Light { .. } | Kind::LineLight { .. } => {}
			// Eight missiles leave the same point. Use a single live motor
			// per actual head and short tracks instead of eight stacked plumes.
			Kind::Trail { .. } if style == Salvo => {
				p.kind = Kind::Trail { points: 2 };
				p.size = p.size.map(|x| x * tune("wfx_ryno_trail", 0.13));
				for c in &mut p.colour { c[3] *= if p.additive { 0.15 } else { 0.25 }; }
			}
			Kind::Sprite { .. } if style == Salvo => continue,
			_ if style == Bomblet && !matches!(p.kind, Kind::Trail { .. }) => continue,
			Kind::Trail { .. } if style == Bomblet => p.size = p.size.map(|x| x * 0.32),
			_ => {}
		}
		v.push(p);
	}
	let detail = Part {
		kind: Kind::Detail(style),
		class: Class::Sprite,
		when: When::Live,
		cell: Cell {
			layer: 0,
			first: atlas::C_DOT,
			frames: 1,
			grid: 4,
		},
		size: [0.12; 2],
		colour: [[1.; 4]; 2],
		life: 0.,
		additive: true,
		glow: 1.,
		tinted: false,
	};
	if !v.iter().any(|p| matches!(p.kind, Kind::LineLight { .. } | Kind::Light { .. })) {
		let (reach, gain) = match style {
			Rift => (4.8, 1.25),
			Venom => (3.3, 0.88),
			Disc => (3.25, 0.87),
			Intake => (3., 0.82),
			Round => (1.5, 0.65),
			_ => (3., 1.),
		};
		v.push(Part {
			kind: Kind::LineLight {
				reach,
				gain,
				flick: 0.10,
				back: 0,
				tail: 0.,
			},
			class: Class::Flash,
			tinted: true,
			size: [0.; 2],
			..detail
		});
	}
	v.push(detail);
	Box::leak(Box::new(Look {
		name: base.name,
		parts: Box::leak(v.into_boxed_slice()),
	}))
}

pub fn eject() -> &'static Look {
	compose(
		&Look {
			name: "Expelled payload",
			parts: &[],
		},
		Detail::Eject,
	)
}

pub fn round() -> &'static Look {
	compose(
		&Look {
			name: "Deployed weapon shot",
			parts: &[],
		},
		Detail::Round,
	)
}

pub(super) fn pellet(p: &Part, at: &At<'_>, time: f32, seed: u32, lights: &mut Vec<Light>) {
	// Never stretch a lamp from the muzzle to the tested end or divide it into arc pieces.
	let left = at.normal.map_or(1., |v| v[0].clamp(0., 1.));
	let fade = left * (0.50 + 0.50*left);
	let reach = (tune("wfx_pellet_radius", 0.87) * tune("wfx_flight_radius", 1.62)).clamp(0.1, 3.);
	let gain = tune("wfx_pellet_power", 0.69) * tune("wfx_flight_power", 5.4) * fade;
	let light = Part {
		kind: Kind::Light { reach, gain },
		tinted: true,
		..*p
	};
	// Pull the light alone just onto the incident side of the impact plane.
	// An emitter inside a solid would lose its whole shadow ray on contact.
	let mut pos = at.pos;
	if let Some(tail) = at.to {
		let d: V = std::array::from_fn(|j| tail[j]-pos[j]);
		let scale = 0.064 / (d.iter().map(|x| x*x).sum::<f32>().sqrt().max(0.064));
		pos = std::array::from_fn(|j| pos[j] + d[j]*scale);
	}
	if let Some(mut head) = lamp::make(&light, &At { pos, to: None, ..*at }, time, seed) {
		head.shape.pellet = true;
		lights.push(head);
	}
}

fn offset(a: V, u: V, v: V, x: f32, y: f32) -> V {
	std::array::from_fn(|j| a[j] + u[j] * x + v[j] * y)
}
fn basis(a: V, b: V) -> (V, V) {
	let d = parts::norm(std::array::from_fn(|j| b[j] - a[j])).unwrap_or([1., 0., 0.]);
	let side = parts::norm([d[1], -d[0], 0.]).unwrap_or([1., 0., 0.]);
	(
		side,
		[
			d[1] * side[2] - d[2] * side[1],
			d[2] * side[0] - d[0] * side[2],
			d[0] * side[1] - d[1] * side[0],
		],
	)
}

fn halo(mut p: Part, pos: V, size: f32, c: [f32; 4], t: f32, out: &mut Vec<Card>) {
	p.cell.first = atlas::C_PUFF;
	pin(p, pos, size, c, t, out);
}
const GOLD: [f32; 4] = [3.4, 1.87, 0.42, 1.];
const FIRE: [f32; 4] = [2.62, 0.46, 0.027, 0.88];

pub(super) fn emit(mut p: Part, style: Detail, at: &At<'_>, t: f32, q: u8, seed: u32, out: &mut Vec<Card>) {
	use Detail::*;
	let a = at.pos;
	let b = at
		.to
		.or_else(|| (style == Round).then(|| at.hist.first().copied()).flatten())
		.unwrap_or(a);
	let d = distance(a, b);
	let (u, v) = basis(a, b);
	let phase = TAU * hash(seed, 5);
	match style {
		Rift | Disc | Venom => {
			// The dark centre and the luminous lip share one depth-tested card.
			let (kind, diameter) = match style {
				Rift => (
					10,
					2. * at.normal.map_or(1., |n| n[0]).clamp(0.05, 1.) * tune("wfx_rift_aperture", 0.94).min(1.),
				),
				Disc => (11, tune("wfx_disc_edge", 0.68).min(2.)),
				_ => (12, tune("wfx_infector_drop", 0.39).min(2.)),
			};
			p.size = [diameter; 2];
			let mut c = parts::base(&p, kind, a, t, [1.; 4], 0.);
			c.g[0] = phase;
			out.push(c);
			if style == Rift {
				return;
			}
			let green = style == Venom;
			let colour = if green {
				[0.96, 2.1, 0.023, 0.75]
			} else {
				[2.7, 0.21, 0.015, 0.81]
			};
			let mut head = a;
			for (i, &tail) in at.hist.iter().take(6).enumerate() {
				if distance(head, tail) > 4. {
					break;
				}
				let f = 1. - i as f32 / 6.;
				line(
					p,
					head,
					tail,
					if green { 0.115 * f } else { 0.062 * f },
					[colour[0], colour[1], colour[2], colour[3] * f],
					t,
					out,
				);
				if green {
					let mut bead = lerp(head, tail, hash(seed, i as u32));
					bead[2] -= (1. - f).powi(2) * 0.22;
					pin(p, bead, 0.12 * f, colour, t, out);
				}
				head = tail;
			}
		}
		Hydra if d > 0.01 => {
			let width = tune("wfx_hydra_sway", 1.).min(1.6);
			for strand in 0..=q.min(2) {
				let mut last = b;
				let n = (d * 2.7).ceil().clamp(5., 29.) as u32;
				for j in 1..=n {
					let f = j as f32 / n as f32;
					let amp = (d * 0.045).min(0.19) * 4. * f * (1. - f) * width;
					let k = 101 * strand as u32 + 2 * j;
					let next = offset(
						lerp(b, a, f),
						u,
						v,
						amp * (2. * hash(seed, k) - 1.),
						amp * (2. * hash(seed, k + 1) - 1.),
					);
					if strand == 0 {
						line(p, last, next, 0.29, [0.09, 0.49, 2.9, 0.79], t, out);
					}
					line(
						p,
						last,
						next,
						if strand == 0 { 0.097 } else { 0.04 },
						if strand == 0 {
							[1.95, 2.63, 3.8, 1.]
						} else {
							[0.28, 0.78, 2.7, 0.86]
						},
						t,
						out,
					);
					last = next;
				}
			}
			p.cell.first = atlas::C_STAR;
			pin(p, a, 0.62, [1.34, 2.18, 3.8, 1.], t, out);
		}
		Eject => {
			let jade = [0.13, 1.96, 1.62, 0.84];
			halo(p, a, 0.44, [0.08, 1.16, 0.94, 0.46], t, out);
			p.cell.first = atlas::C_RING;
			pin(p, a, 0.37, jade, t, out);
			if d > 0.005 {
				line(p, a, b, 0.145, jade, t, out);
				line(p, a, lerp(a, b, 0.54), 0.048, [1.34, 2.4, 1.9, 0.96], t, out);
			}
		}
		Agent | Turret => {
			let feet = [a[0], a[1], a[2] - if style == Agent { 0.16 } else { 0.34 }];
			halo(p, feet, 0.55, [1.72, 0.31, 0.024, 0.53], t, out);
			if style == Agent && d > 0.005 {
				for side in [-1., 1.] {
					let foot = offset(feet, u, v, side * 0.105, 0.);
					let end = std::array::from_fn(|j| foot[j] + b[j] - a[j]);
					line(p, foot, end, 0.092, FIRE, t, out);
					pin(p, foot, 0.095, GOLD, t, out);
				}
			}
		}
		Salvo => {
			let gap = at.normal.map_or(1., |v| v[0]);
			// Bound the whole footprint, including the tail. A fixed minimum
			// diameter reconnects close pairs when seen along the firing axis.
			let size = (0.18 * tune("wfx_ryno_head", 0.57)).min(gap * 0.46);
			let fade = (gap / 0.065).clamp(0., 1.);
			if size < 0.001 { return; }
			// A copper rim against the bright PAL mesh, then a compact
			// white-gold igniter. Shorten the flame before it joins a neighbour.
			let mut rim = p;
			rim.additive = false;
			rim.glow = 0.;
			rim.cell.first = atlas::C_RING;
			pin(rim, a, 1.68 * size, [0.10, 0.019, 0.006, 0.97 * fade], t, out);
			pin(p, a, size, [3.7, 2.5, 0.89, fade], t, out);
			halo(p, a, 1.22 * size, [2.4, 0.31, 0.025, 0.29 * fade], t, out);
			if d > 0.001 {
				let tail = lerp(a, b, (0.78 * size / d).min(1.));
				line(p, a, tail, 0.32 * size, [2.7, 0.48, 0.04, 0.72 * fade], t, out);
			}
		}
		Round | Bomblet => {
			let s = if style == Bomblet && at.normal.is_none() { 1.25 } else { 0.76 };
			pin(p, a, 0.18 * s, GOLD, t, out);
			halo(p, a, 0.39 * s, FIRE, t, out);
			if d > 0.001 {
				line(p, a, b, 0.16 * s, FIRE, t, out);
				line(p, a, lerp(a, b, 0.68), 0.078 * s, GOLD, t, out);
			}
			if style == Bomblet {
				p.cell.first = atlas::C_RING;
				pin(p, a, 0.25 * s, [2.8, 1.3, 0.08, 0.91], t, out);
			}
		}
		Molten if d > 0.001 => {
			let c = lerp(a, b, 0.5 + 0.28 * (t * 31. + phase).sin());
			halo(p, c, 0.22, [2.1, 0.23, 0.015, 0.56], t, out);
			pin(p, c, 0.085, GOLD, t, out);
			line(p, a, b, 0.092, [3.2, 0.94, 0.031, 0.93], t, out);
		}
		Intake | Morph if d > 0.01 => {
			let air = style == Intake;
			let count = if air { 4 + q.min(2) } else { 2 };
			let n = 12 + q.min(2) * 6;
			let radius = if air {
				at.normal.map_or(0.4, |r| r[0])
			} else {
				0.105_f32.min(d * 0.055)
			};
			for lane in 0..count {
				let mut last = b;
				for j in 1..=n {
					let f = j as f32 / n as f32;
					let angle = TAU * lane as f32 / count as f32 + f * if air { 3.8 } else { 11. } + t * if air { 4.7 } else { -7.8 };
					let r = if air {
						radius * f * (0.62 + 0.38 * hash(seed, lane as u32))
					} else {
						radius * 4. * f * (1. - f)
					};
					let next = offset(lerp(b, a, f), u, v, angle.cos() * r, angle.sin() * r);
					let k = (f * 2.3 + t * 2.6 + lane as f32 * 0.37).fract();
					if air {
						let alpha = (0.045 + 0.52 * k.powi(6)) * (1. - f * f);
						line(p, last, next, 0.075, [0.29, 1.83, 1.47, alpha], t, out);
						if k > 0.94 {
							pin(p, next, 0.045, [0.58, 2.1, 1.69, 0.76], t, out);
						}
					} else {
						line(p, last, next, 0.23, [0.13, 0.072, 2.75, 0.67], t, out);
						line(
							p,
							last,
							next,
							0.059,
							if lane == 0 { [0.49, 1.34, 3.7, 1.] } else { [1.87, 0.42, 3.2, 1.] },
							t,
							out,
						);
					}
					last = next;
				}
			}
			if !air {
				halo(p, a, 0.55, [0.27, 0.16, 2.65, 0.86], t, out);
				// Little curling white vanes only where PAL samples collect.
				// Leave the actual transformation and its timing to the game.
				if at.normal.is_some() {
					for j in 0..4 {
						let f = (t * 2.7 + hash(seed, 31 + j)).fract();
						let angle = phase + 1.57 * j as f32 + f * 1.6;
						let r = f * 0.34;
						let mut root = offset(a, u, v, angle.cos() * r, angle.sin() * r);
						root[2] += f * (0.5 - 0.18 * f);
						let tip = offset(root, u, v, 0.12 * angle.sin(), 0.085 * angle.cos());
						let mid = offset(lerp(root, tip, 0.5), u, v, 0.02 * angle.cos(), -0.02 * angle.sin());
						let c = [1.54, 1.66, 2.85, 1. - f];
						line(p, root, mid, 0.068, c, t, out);
						line(p, mid, tip, 0.126, c, t, out);
					}
				}
			}
		}
		_ => {}
	}
}

// Once per observed field. These fragments have no source tracking of their own.
pub(super) fn wake(mut p: Part, style: Detail, at: &At<'_>, time: f32, seed: u32, q: u8, out: &mut Vec<Card>) {
	use Detail::*;
	let Some(end) = at.to else { return };
	let d = distance(at.pos, end);
	if !(0.008..4.).contains(&d) {
		return;
	}
	let bounce = at
		.hist
		.get(1)
		.is_some_and(|prev| (0..3).map(|k| (end[k] - prev[k]) * (at.pos[k] - end[k])).sum::<f32>() < 0.);
	let (colour, width, life, count) = match style {
		Disc => (FIRE, 0.058, 0.22, if bounce { 12 } else { 0 }),
		Venom => ([0.76, 1.74, 0.014, 0.8], 0.084, 0.16, 2),
		Agent => (FIRE, 0.072, 0.165, 1),
		Bomblet => (GOLD, 0.057, 0.28, if bounce { 7 } else { 1 }),
		Salvo => ([2.62, 0.46, 0.027, 0.20], 0.032, 0.068, 1),
		_ => return,
	};
	p.class = Class::Trail;
	p.when = When::Birth;
	p.life = life * tune("wfx_wake_s", 0.15) / 0.15;
	if p.life <= 0. {
		return;
	}
	line(p, at.pos, end, width, colour, time, out);
	if count > 0 {
		p.class = Class::Spark;
		p.kind = Kind::Burst {
			count,
			speed: [0.42, if bounce { 4.5 } else { 1.8 }],
			cone: 1.55,
			gravity: 8.,
			drag: 1.5,
			stretch: if style == Venom { 0. } else { 0.031 },
			floor: -1.,
		};
		p.size = [if style == Venom { 0.092 } else { 0.053 }, 0.009];
		p.colour = [colour, [colour[0], colour[1] * 0.55, colour[2], 0.]];
		parts::burst(
			&p,
			&At { pos: end, ..*at },
			std::array::from_fn(|k| end[k] - at.pos[k]),
			seed,
			q,
			time,
			out,
		);
	}
	if style == Salvo && hash(seed, 33) < 0.68 {
		p.class = Class::Smoke;
		p.additive = false;
		p.glow = 0.04;
		p.cell = Cell {
			layer: 0,
			first: atlas::C_NOISE,
			frames: 4,
			grid: 4,
		};
		p.size = [0.08, 0.24];
		p.life = tune("wfx_ryno_smoke_s", 0.24);
		p.colour = [[0.58, 0.33, 0.16, 0.24], [0.155, 0.137, 0.13, 0.]];
		let mut c = parts::base(&p, parts::K_SPRITE, end, time, [1.; 4], 7.);
		c.m[0] = -1.75;
		out.push(c);
	}
}

// V5 contact uses the measured one metre query, with the old pulse controls.
pub fn flash(base: &'static Look) -> &'static Look {
	let mut v = base.parts.to_vec();
	for p in &mut v {
		match &mut p.kind {
			Kind::Burst { speed, .. } => *speed = [0.35, 1.15],
			Kind::Flash => p.size = p.size.map(|s| s * 0.42),
			Kind::Sprite { .. } if p.size[0] >= 2. => p.size = [0.65, 1.86],
			_ => {}
		}
	}
	Box::leak(Box::new(Look {
		name: base.name,
		parts: Box::leak(v.into_boxed_slice()),
	}))
}
