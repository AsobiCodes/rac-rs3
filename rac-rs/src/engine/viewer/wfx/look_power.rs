//! Photometry profiles for emissive ordnance. Choose once at row creation.
//! The world pass uses inverse square attenuation with a soft core and a
//! squared radius cutoff. A short reach by itself leaves dark floors unlit.
use super::{
	atlas,
	rows::{Cell, Class, Kind, Look, Part, When},
};
use crate::devtune::f32 as knob;

pub enum Role {
	Flash,
	Flight,
	Hit,
	Field,
	Unit,
	Pulse,
}

pub fn tune(key: &str, fallback: f32) -> f32 {
	let v = knob(key, fallback);
	if v.is_finite() { v.clamp(0., 100.) } else { fallback }
}

pub fn profile(base: &'static Look, role: Role, plasma: bool, large: bool) -> &'static Look {
	let size = if large { tune("wfx_storm_scale", 1.33).clamp(0.6, 2.4) } else { 1. };
	let (gain, reach, life) = match role {
		Role::Flash if plasma => (tune("wfx_coil_launch", 10.), tune("wfx_coil_launch_m", 7.3), tune("wfx_coil_launch_s", 0.26)),
		Role::Flight if plasma => (tune("wfx_coil_power", 15.), tune("wfx_coil_radius", 10.5), 0.),
		Role::Hit if plasma => (tune("wfx_coil_impact", 22.), tune("wfx_coil_impact_m", 11.), tune("wfx_coil_impact_s", 0.55)),
		Role::Flash => (tune("wfx_flash_power", 5.2), tune("wfx_flash_radius", 5.6), tune("wfx_flash_s", 0.16)),
		Role::Field => (tune("wfx_cell_power", 5.8), tune("wfx_cell_radius", 6.4), tune("wfx_cell_flash_s", 0.42)),
		Role::Hit => (tune("wfx_contact_power", 7.8), tune("wfx_contact_radius", 5.8), tune("wfx_contact_s", 0.34)),
		Role::Flight => (tune("wfx_flight_power", 5.4), tune("wfx_flight_radius", 1.62), 0.),
		Role::Unit => (tune("wfx_unit_power", 2.4), tune("wfx_unit_radius", 3.9), 0.32),
		Role::Pulse => (tune("wfx_pulse_power", 12.), tune("wfx_pulse_radius", 10.), 0.65),
	};
	let mut parts = Vec::new();
	for mut p in base.parts.iter().copied() {
		// A coloured puff used as a projected decal leaves black circles
		// under moving glows. Only a confirmed plasma retirement gets heat.
		if p.glow < 0. {
			if !plasma || !matches!(role, Role::Hit) {
				continue;
			}
			p.cell = Cell { layer: atlas::layer("blast_still"), first: 3, frames: 1, grid: 2 };
			p.life = tune("wfx_coil_char_s", 0.72);
			if p.life <= 0. {
				continue;
			}
			p.size = [0.46 * size, 0.71 * size];
			p.colour = [[0.06, 0.42, 1., 0.38]; 2];
			parts.push(p);
			continue;
		}
		let lamp = match p.kind {
			Kind::Light { reach, gain } => Some((reach, gain, 0., 0, 0.)),
			Kind::LineLight { reach, gain, flick, back, tail } => Some((reach, gain, flick, back, tail)),
			_ => None,
		};
		if let Some((r, g, flick, back, tail)) = lamp {
			let scaled = matches!(role, Role::Flight) && !plasma;
			let light = if scaled {
				g * gain
			} else if matches!(role, Role::Field) && p.when != When::Live {
				gain * 2.1
			} else {
				gain
			};
			let radius = if scaled { r * reach } else { reach };
			if p.when != When::Live && !matches!(role, Role::Flight) {
				p.life = life.max(0.001);
			}
			if matches!(role, Role::Hit) {
				if p.when == When::Live {
					parts.push(Part { kind: Kind::Light { reach: radius * size, gain: light * size * 0.35 }, ..p });
				}
				// Leave a falling flash on the world after the contact row ends.
				p.when = When::Birth;
				p.life = life.max(0.001);
			}
			p.kind = Kind::LineLight {
				reach: (radius * size).clamp(0.2, 24.),
				gain: light * size,
				flick: flick.clamp(-0.15, 0.16),
				back,
				tail: if matches!(role, Role::Hit) { 0.33 } else { tail },
			};
		} else {
			if matches!(role, Role::Flight) {
				let boost = if plasma { tune("wfx_coil_size", 1.36) * size } else { 1.18 };
				p.size = p.size.map(|x| x * boost);
				if matches!(p.kind, Kind::Ion { .. } | Kind::Trail { .. }) {
					for c in &mut p.colour {
						for x in &mut c[..3] {
							*x *= if plasma { 1.65 } else { 1.24 };
						}
					}
				}
			}
			if matches!(role, Role::Hit | Role::Flash) {
				if plasma && !matches!(p.kind, Kind::Burst { .. }) {
					continue;
				}
				p.size = p.size.map(|s| s * size * if plasma { 1.34 } else { 1.13 });
				if let Kind::Burst { ref mut count, ref mut stretch, .. } = p.kind {
					*count = (*count as f32 * if plasma { 1.8 } else { 1.3 }).round().min(64.) as u16;
					*stretch = (*stretch).max(0.04);
					if plasma && matches!(role, Role::Hit) {
						if let Kind::Burst { ref mut speed, ref mut gravity, .. } = p.kind {
							*speed = [1.0, 2.4 * size];
							*gravity = 3.;
							p.life = p.life.min(0.22);
						}
					}
				}
			}
		}
		parts.push(p);
	}
	if plasma && matches!(role, Role::Hit | Role::Flash) {
		parts.push(super::current::burst(matches!(role, Role::Hit), if matches!(role, Role::Hit) { size } else { 0.37 * size }));
	}
	if matches!(role, Role::Hit) {
		if let Some(&p) = parts.first() {
			parts.push(Part { kind: Kind::Contact, when: When::Live, ..p });
		}
	}
	Box::leak(Box::new(Look { name: base.name, parts: Box::leak(parts.into_boxed_slice()) }))
}

type V = [f32; 3];
use super::parts::{self, At, Card, Light};

/// Only once per source field, independent of display rate.
pub(super) fn linger(look: &Look, at: &At<'_>, time: f32, seed: u32, q: u8, out: &mut Vec<Card>, lights: &mut Vec<Light>) {
	let Some(end) = at.to else { return };
	if let Some(p) = look.parts.iter().find(|p| matches!(p.kind, Kind::Detail(_))) {
		if let Kind::Detail(style) = p.kind {
			super::look_detail::wake(*p, style, at, time, seed, q, out);
		}
		return;
	}
	if let Some(p) = look.parts.iter().find(|p| matches!(p.kind, Kind::Filaments { .. })) {
		super::current::wake(*p, at, time, seed, q, out, lights);
		return;
	}
	if let Some(p)=look.parts.iter().find(|p|matches!(p.kind, Kind::Trace(_))){
        super::look_trace::wake(*p,at,time,seed,q,out);
        return;
    }
	let Some(ion) = look.parts.iter().find(|p| matches!(p.kind, Kind::Ion { .. })) else { return };
	if !look.parts.iter().any(|p| matches!(p.kind, Kind::Trail { .. })) {
		return;
	}
	let delta: V = std::array::from_fn(|k| at.pos[k] - end[k]);
	let dist = delta.iter().map(|x| x * x).sum::<f32>();
	if !(0.0025..36.).contains(&dist) {
		return;
	}
	let mut p = *ion;
	p.when = When::Birth;
	p.life = tune("wfx_wake_s", 0.15);
	if p.life <= 0. {
		return;
	}
	p.class = Class::Trail;
	p.size = [ion.size[0] * 0.36, ion.size[0] * 0.048];
	p.cell = Cell { layer: 0, first: atlas::C_STREAK, frames: 1, grid: 4 };
	p.colour = [[1.63, 1.63, 1.63, 0.68], [0.56, 0.56, 0.56, 0.]];
	out.push(parts::segment(&p, at.pos, end, time, at.rgb, 0., 1.));
}
