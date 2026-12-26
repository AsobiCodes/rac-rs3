//! A painted knot and a single swept sheet in flight. One birth mark on contact.
//! The pack supplies the physical bounds, launch colour and incoming horizontal axis.
use super::{
	current::Mode,
	look_power::tune,
	parts::{self, At, Card, Light, hash},
	rows::{Cell, Class, Kind, Look, Part, When},
};
use std::sync::OnceLock;

// A palette sample is not a draw ID. Keep the retail meter away from the
// unclassified discharge too. Enable only with a verified pack ownership test.
static TAGS: OnceLock<[u8; 3]> = OnceLock::new();
pub fn register(muzzle: u8, flight: u8, hit: u8) {
	let _ = TAGS.set([muzzle, flight, hit]);
}

pub(super) fn preserve(hand: bool, points: &[super::feed::WfxPoint]) -> Option<&'static [u8; 3]> {
	let tags = TAGS.get()?;
	((hand || points.iter().any(|p| tags.contains(&p.tag))) && tune("wfx_coil_suppress", 0.) < 0.5).then_some(tags)
}

pub fn look(name: &'static str, radius: f32, search: Option<f32>) -> &'static Look {
	let (mode, when, life, reach, gain) = match search {
		None => (Mode::Knot, When::Live, 0., tune("wfx_coil_radius", 10.5), tune("wfx_coil_power", 15.)),
		Some(_) => (
			Mode::Surface, When::Birth, tune("wfx_coil_impact_s", 0.55).clamp(0.05, 1.5),
			tune("wfx_coil_impact_m", 11.), tune("wfx_coil_impact", 22.),
		),
	};
	let part = Part {
		kind: Kind::Filaments { mode, reach, gain },
		when, life, class: Class::Sprite, colour: [[1.; 4]; 2], tinted: true,
		size: [radius, search.unwrap_or(0.)], additive: true, glow: 1.,
		cell: Cell { layer: 0, first: 0, frames: 1, grid: 1 },
	};
	let mut parts = vec![part];
	if search.is_some() {
		parts.push(Part { kind: Kind::Contact, when: When::Live, ..part });
	}
	Box::leak(Box::new(Look { name, parts: Box::leak(parts.into_boxed_slice()) }))
}

pub(super) fn emit(mut p: Part, at: &At<'_>, time: f32, seed: u32, out: &mut Vec<Card>, lights: &mut Vec<Light>) {
	let Kind::Filaments { mode, reach, gain } = p.kind else { return };
	let [radius, search] = p.size;
	let [r, x, y] = at.normal.unwrap_or([radius, 0., 0.]);
	let r = r.min(radius);
	if r <= 0. { return; }
	let dye = [at.rgb[0], at.rgb[1], at.rgb[2]];
	// One point at the displayed centre. A swept lamp would drag the peak
	// behind the moving knot. The common exposure pass applies the pack cap.
	lights.push(Light {
		pos: at.pos, seg: [0.; 3], rgb: dye.map(|v| v * gain), reach: reach.min(8. * r),
		born: time, life: p.life, shape: Default::default(),
	});
	if mode == Mode::Surface {
		let mut mark = parts::base(&p, parts::K_SPRITE, at.pos, time, at.rgb, 0.);
		mark.g[2] = -5.;
		mark.b[..2].copy_from_slice(&[x, y]);
		mark.m[2..].fill(2. * search);
		mark.c0[3] = tune("wfx_current_surface", 1.);
		out.push(mark);
		return;
	}
	let r = r * (tune("wfx_coil_size", 1.36) / 1.36 * tune("wfx_current_reach", 1.)).clamp(0.1, 1.);
	let phase = hash(seed, 91) * 6.2831855;
	let power = tune("wfx_current_threads", 1.);
	p.colour[0][3] = power;
	p.colour[1][3] = power;
	// Kind 13 has a wide scatter margin. Only the inner disc emits threads.
	p.size = [4.85 * r; 2];
	let mut head = parts::base(&p, 13, at.pos, time, at.rgb, 0.);
	head.g[0] = phase;
	head.f[3] = tune("wfx_current_speed", 1.).clamp(0.1, 3.);
	out.push(head);
	if let Some(from) = at.to {
		let span = (0..3).map(|k| (at.pos[k] - from[k]).powi(2)).sum::<f32>();
		// Two accepted steps can each be four metres.
		if !(0.0004..=64.).contains(&span) { return; }
		p.size = [0.53 * r; 2];
		let fade = (tune("wfx_coil_trail_s", 0.32) / 0.32).min(1.);
		let mut sheet = parts::segment(&p, at.pos, from, time, at.rgb, 0., fade);
		// Negative g.x is reserved for the painted segment, outside current_bundle.
		sheet.g[0] = -9.;
		out.push(sheet);
	}
}
