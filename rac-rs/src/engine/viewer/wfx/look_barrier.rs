//! Analytic honeycomb skin and local contact waves on tracked energy fields.
use super::look_power::tune;
use super::{
	atlas,
	look_energy::EnergyTint,
	look_unit,
	parts::{self, At, Card},
	rows::{Cell, Class, Kind, Look, Part, When},
};
type V = [f32; 3];
fn dot(a: V, b: V) -> f32 {
	a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn unit(v: V) -> V {
	let len = dot(v, v).sqrt().max(1e-6);
	v.map(|a| a / len)
}
// A deployed field supplies the horizontal outward axis scaled by the
// horizontal radius, and the vertical radius in z. The globe uses its fit.
fn surface(at: V, axes: Option<V>, flat: bool, diameter: f32, visual:bool) -> (V, f32, f32, V) {
	if flat {
		if let Some([x, y, z]) = axes.filter(|a| a[2] > 0. && a[0].hypot(a[1]) > 0.01) {
			let scale = diameter / 2.45;
			return (at, x.hypot(y) * scale, z * scale, unit([x, y, 0.]));
		}
	} else if let Some((c, r)) = if visual { crate::viewer::shield_track::displayed_bubble() }
        else { crate::viewer::shield_track::bubble() } {
		return (c, r.max(0.1), r.max(0.1), [0., 1., 0.]);
	}
	(at, diameter * 0.5, diameter * 0.5, [0., 1., 0.])
}

pub fn barrier(prefix: &str, name: &'static str, t: EnergyTint, flat: bool) -> &'static Look {
	let base = if flat { look_unit::hologram(prefix, name, t) } else { look_unit::bubble(prefix, name, t, 0.95) };
	// Keep deployment and collapse. One skin and one lamp replace the old centre flare.
	let mut v: Vec<_> = base.parts.iter().copied().filter(|p| p.when != When::Live).collect();
	let mut grid = Part {
		kind: Kind::Cells { flat },
		class: Class::Sprite,
		when: When::Live,
		cell: Cell { layer: 0, first: atlas::C_STREAK, frames: 1, grid: 4 },
		size: [if flat { tune("wfx_holo_diameter", 2.45).max(0.25) } else { 1.9 }; 2],
		colour: [[t.glow[0] * 1.7, t.glow[1] * 1.7, t.glow[2] * 1.7, 0.63]; 2],
		life: 0.,
		additive: true,
		glow: 0.87,
		tinted: false,
	};
	v.push(grid);
	v.push(Part { when: When::Death, class: Class::Spark, life: 0.62, ..grid });
	// Expanding hot fragments fall through the old rim as the field collapses.
	let mut shards = grid;
	shards.kind = Kind::Burst { count: 38, speed: [2.5, 7.8], cone: 3.14, gravity: 8., drag: 1.55, stretch: 0.065, floor: -1. };
	shards.when = When::Death;
	shards.class = Class::Spark;
	shards.life = 0.73;
	shards.size = [0.107, 0.008];
	shards.cell.first = atlas::C_DOT;
	shards.colour = [[0.72, 1.51, 2.52, 1.], [0.2, 0.48, 1., 0.]];
	v.push(shards);
	grid.kind = Kind::LineLight { reach: 3.7, gain: 1.15, flick: 0.08, back: 0, tail: 0.28 };
	grid.class = Class::Flash;
	grid.life = 0.28;
	grid.colour = [[t.glow[0], t.glow[1], t.glow[2], 1.]; 2];
	for when in [When::Birth, When::Death] {
		v.push(Part { when, ..grid });
	}
	Box::leak(Box::new(Look { name, parts: Box::leak(v.into_boxed_slice()) }))
}

pub(super) fn emit(part: &Part, at: &At<'_>, time: f32, flat: bool, out: &mut Vec<Card>, lights: &mut Vec<parts::Light>) {
	if flat {
		return super::look_holo::emit(part, at, time, out, lights);
	}
	let (centre, r, h, n) = surface(at.pos, at.normal, flat, part.size[0],true);
	let axis = unit([n[1], -n[0], 0.]);
	let mut skin = parts::base(part, if flat { 7 } else { 8 }, centre, time, at.rgb, tune("wfx_cell_ripple_s", 0.68));
	skin.b[..3].copy_from_slice(&n);
	skin.m[2] = 2. * r;
	skin.m[3] = 2. * h;
	skin.g[0] = r / super::field_light::pitch(flat);
	skin.g[2] = tune("wfx_cell_edge", 1.85);
	skin.c0 = if flat { [0.49, 0.09, 1., 1.] } else { [0.04, 0.64, 1., 1.] };
	skin.c1 = [0., 0., 0., -100.];
	out.push(skin);
	super::field_light::foot(skin, flat, axis, time, out, lights);
	if !flat {
		super::field_light::fringe(*part, centre, r, time, out);
	}
	let mut spark = *part;
	for j in 0..28 {
		let k = j as f32;
		let age = (time * (0.62 + 0.07 * (j % 5) as f32) + k * 0.618034).fract();
		let angle = k * 2.39996 + time * 0.49 + age * 0.27;
		let (sn, cs) = angle.sin_cos();
		let z = 2. * (k + 0.5) / 28. - 1.;
		let ring = (1. - z * z).sqrt();
		let dir = if flat { [axis[0] * cs, axis[1] * cs, sn] } else { [cs * ring, sn * ring, z] };
		let mut p: V = std::array::from_fn(|i| centre[i] + dir[i] * (if i == 2 { h } else { r }) * (0.94 + age * age * 0.23));
		p[2] += age * age * 0.26;
		let pulse = (std::f32::consts::PI * age).sin();
		spark.cell.first = if j % 4 == 0 { atlas::C_STAR } else { atlas::C_DOT };
		spark.size = [if j % 4 == 0 { 0.19 } else { 0.073 } * pulse; 2];
		spark.colour = [if flat { [1.37, 0.44, 2.4, pulse * 0.8] } else { [0.44, 1.66, 2.43, pulse * 0.88] }; 2];
		out.push(parts::base(&spark, parts::K_SPRITE, p, time, at.rgb, 0.));
	}
}

// Release panels across the old surface. Their closed-form motion continues
// after the emitter vanishes and does not depend on camera or display rate.
pub(super) fn fracture(part: &Part, at: &At<'_>, time: f32, flat: bool, q: u8, seed: u32, out: &mut Vec<Card>) {
	let (c, r, h, n) = surface(at.pos, at.normal, flat, part.size[0],false);
	let pitch = super::field_light::pitch(flat);
	let count = parts::count_at(32, q) as u32;
	for i in 0..count {
		let f = (i as f32 + 0.5) / count as f32;
		let (sn, cs) = (i as f32 * 2.39996).sin_cos();
		let z = 2. * f - 1.;
		let ring = (1. - z * z).sqrt();
		let d = if flat { [n[1] * cs * f.sqrt(), -n[0] * cs * f.sqrt(), sn * f.sqrt()] } else { [ring * cs, ring * sn, z] };
		let p: V = std::array::from_fn(|j| c[j] + d[j] * (if j == 2 { h } else { r }));
		let mut flake = parts::base(part, 9, p, time, at.rgb, 0.);
		let spin = parts::hash(seed, 3 * i);
		let speed = 1.6 + parts::hash(seed, 3 * i + 1) * 2.8;
		let kick = parts::hash(seed, 3 * i + 2) - 0.5;
		for j in 0..3 {
			flake.v0[j] = d[j] * speed + if flat { n[j] * kick * 3.2 } else { 0. };
		}
		flake.v0[2] += 1.25;
		flake.v0[3] *= 0.77 + 0.47 * spin;
		flake.m = [8.5, 2.4, pitch * (1.15 + kick * 0.52), pitch * 0.16];
		flake.g[0] = spin;
		flake.c0 = if flat { [0.85, 0.5, 2., 0.93] } else { [0.28, 1.39, 2., 0.93] };
		flake.c1 = [0.1, 0.42, 1., 0.];
		out.push(flake);
	}
}

fn contact(centre: V, n: V, flat: bool, r: f32, h: f32, a: V, b: V) -> Option<V> {
	let v: V = std::array::from_fn(|i| b[i] - a[i]);
	let offset: V = std::array::from_fn(|i| a[i] - centre[i]);
	let d = dot(v, v);
	if d < 0.0004 {
		return None;
	}
	let t = if flat {
		let div = dot(n, v);
		if div.abs() < 0.0001 {
			return None;
		}
		-dot(n, offset) / div
	} else {
		let proj = dot(offset, v);
		let det = proj * proj - d * (dot(offset, offset) - r * r);
		if det < 0. {
			return None;
		}
		// Entry, never a shot leaving the shield.
		(-proj - det.sqrt()) / d
	};
	if !(0.0..=1.0).contains(&t) {
		return None;
	}
	let p: V = std::array::from_fn(|i| a[i] + t * v[i]);
	if flat {
		let dz = (p[2] - centre[2]).abs();
		let dx = ((p[0] - centre[0]).powi(2) + (p[1] - centre[1]).powi(2)).sqrt();
		if (dz / h).powi(2) + (dx / r).powi(2) > 1. {
			return None;
		}
	}
	Some(p)
}

#[derive(Default)]
pub(super) struct Impulses {
	last: Option<u32>,
	recent: Vec<(u64, u64, f32, V)>,
}
impl Impulses {
	pub fn impacts(&self, key: u64, start: usize, out: &mut Vec<Card>) {
		let Some(mut skin) = out.get(start).copied() else { return };
		for (i, &(_, _, time, [x, y, z])) in self.recent.iter().rev().filter(|x| x.0 == key).take(4).enumerate() {
			skin.c1 = [x, y, z, time];
			if i == 0 {
				out[start] = skin;
			} else {
				// Add only the older wave, without repeating the fill.
				skin.g[0] = -skin.g[0].abs();
				out.push(skin);
			}
		}
	}
	pub fn reset(&mut self) {
		self.last = None;
		self.recent.clear();
	}
	pub fn sample(
		&mut self,
		rows: &[super::rows::WfxRow],
		obs: &[super::track::Obs],
		field: u32,
		time: f32,
		q: u8,
		out: &mut Vec<Card>,
		lights: &mut Vec<parts::Light>,
	) {
		if self.last == Some(field) {
			return;
		}
		if self.last.is_none_or(|old| field.wrapping_sub(old) > 8) {
			self.recent.clear();
		}
		self.last = Some(field);
		let duration = tune("wfx_cell_ripple_s", 0.68).max(0.18);
		self.recent.retain(|x| time >= x.2 && time - x.2 < duration.max(0.25));
		for source in obs {
			let Some(grid) = rows[source.row as usize].look.parts.iter().find(|p| matches!(p.kind, Kind::Cells { .. })) else { continue };
			let flat = matches!(grid.kind, Kind::Cells { flat: true });
			if flat {
				// Raw 186d only. Never infer a shield hit from a crossing, a
				// retired projectile, the firing hand or the field centre.
				if let Some(local) = super::look_holo::contact(source.pos, source.normal, source.to) {
					if self.recent.len() >= 32 {
						self.recent.remove(0);
					}
					self.recent.push((source.key, source.key, time, local));
				}
				continue;
			}
			let (c, r, h, n) = surface(source.pos, source.normal, flat, grid.size[0],false);
			let mut emitted = 0;
			for path in obs {
				// Wake spans and moving feet are decoration, never new incoming projectiles.
				if rows[path.row as usize].look.parts.iter().any(|p| matches!(p.kind,
					Kind::Storm(super::look_storm::Phase::Wake)
					| Kind::Filaments { mode: super::current::Mode::NitroWake
						| super::current::Mode::Painted(super::look_ry3no::Paint::Agent), .. })) { continue; }
				// The lash runs from the hand through the wearer's bubble. Its
				// ordered links are not incoming hits (each used to spawn a ripple).
				// Include the 183c fallback and its retirement flash, even
				// on fields where the full nine-link chain is unavailable.
				if !flat && super::exposure::source_kind(path.key) == super::exposure::Emitter::Lash {
					continue;
				}
				if emitted >= 8 {
					break;
				}

				let tail = path.to.unwrap_or(path.pos);
				let p = if let Some(p) = contact(c, n, flat, r, h, tail, path.pos) {
					p
				} else {
					// A projectile can retire just short of the surface.
					if !rows[path.row as usize].look.parts.iter().any(|a| matches!(a.kind, Kind::Contact)) {
						continue;
					}
					let d: V = std::array::from_fn(|i| path.pos[i] - c[i]);
					if flat {
						if dot(d, n).abs() > 0.32 || (dot(d, [n[1], -n[0], 0.]) / r).powi(2) + (d[2] / h).powi(2) > 1.08 {
							continue;
						}
					} else if (dot(d, d).sqrt() - r).abs() > 0.32 {
						continue;
					}
					path.pos
				};
				// A latched Coil reports the same impact for twelve PAL fields.
				let latch = rows[path.row as usize].look.parts.iter().any(|p| {
					matches!(p.kind, Kind::Filaments { mode: super::current::Mode::Surface, .. })
				});
				if self.recent.iter().any(|&(s, k, t, _)| s == source.key && k == path.key && (latch || time - t < 0.18)) {
					continue;
				}
				let delta: V = std::array::from_fn(|i| (p[i] - c[i]) / r);
				let local = if flat { [dot(delta, unit([n[1], -n[0], 0.])), -delta[2], 0.] } else { delta };
				if self.recent.len() >= 32 {
					self.recent.remove(0);
				}
				self.recent.push((source.key, path.key, time, local));
				emitted += 1;
				let outward =
					if flat { if dot(n, std::array::from_fn(|i| tail[i] - p[i])) < 0. { n.map(|x| -x) } else { n } } else { unit(delta) };
				super::field_light::chips(*grid, p, outward, flat, time, q, field ^ (path.key as u32), out);
				let at = At {
					pos: p,
					vel: std::array::from_fn(|i| tail[i] - path.pos[i]),
					to: None,
					normal: Some(n),
					rgb: if flat { [1., 0.22, 0.94, 1.] } else { [0.18, 0.86, 1., 1.] },
					hist: &[],
				};
				static HIT: std::sync::OnceLock<&'static Look> = std::sync::OnceLock::new();
				let hit = HIT.get_or_init(|| {
					super::look_power::profile(
						super::look_discharge::source(super::look_energy::shock_sized(
							"wfx_absorb",
							"Absorption",
							super::look_discharge::WHITE,
							1.3,
							9.,
						)),
						super::look_power::Role::Hit,
						false,
						false,
					)
				});
				let (first, lamp) = (out.len(), lights.len());
				for part in hit.parts {
					parts::emit(part, &at, time, q, field ^ (path.key as u32), out, lights);
				}
				// Contact tolerance is 0.32 m, independent of the shield's full span.
				super::exposure::apply(path.key, 0.32, &mut out[first..], &mut lights[lamp..]);
			}
		}
	}
}
