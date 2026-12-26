//! Shared paint for two grades of a twin-bore tracer. No clock, simulated
//! projectiles or image history. Each observation is one live PAL field.
use super::{
	feed::WfxPoint,
	lamp,
	look_power::tune,
	parts::{self, At, Card, Light},
	rows::{Cell, Class, Kind, Look, Part, When},
};
use std::{borrow::Cow, sync::OnceLock};

static TAGS: OnceLock<[u8; 4]> = OnceLock::new();

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
	Muzzle,
	Flight,
	Contact,
	Wake,
}

pub fn register(tags: [u8; 4]) {
	let _ = TAGS.set(tags);
}

// Never use distance as evidence for suppression.
pub(super) fn protected() -> Option<&'static [u8; 4]> {
	TAGS.get().filter(|_| tune("wfx_storm_suppress", 0.) < 0.5)
}

pub(super) fn wake_tags() -> Option<(u8, u8)> {
	TAGS.get().map(|tags| (tags[3], tags[1]))
}

pub fn look(name: &'static str, phase: Phase) -> &'static Look {
	let part = Part {
		kind: Kind::Storm(phase),
		when: When::Live,
		life: 0.,
		class: Class::Sprite,
		colour: [[1.; 4]; 2],
		tinted: true,
		size: [0.; 2],
		additive: true,
		glow: 1.,
		cell: Cell {
			layer: 0,
			first: 0,
			frames: 1,
			grid: 1,
		},
	};
	Box::leak(Box::new(Look {
		name,
		parts: Box::leak(Box::new([part])),
	}))
}

// A private negative layer selects the painted branch before either atlas
// lookup. No new vertex kind, varying, render pass or shader entry point.
pub(super) fn shader(src: Cow<'static, str>) -> Cow<'static, str> {
	const SITE: &str = "var tex = vec4<f32>(0.0);";
	const PAINT: &str = "if i.cell.w <= -42. && i.cell.w >= -50. { return storm_paint(i,gx,gy); }\n\t";
	if !src.contains(SITE) {
		return src;
	}
	let mut code = src.replacen(SITE, &format!("{PAINT}{SITE}"), 1);
	code.push('\n');
	code.push_str(include_str!("storm.wgsl"));
	code.into()
}

pub(super) fn emit(mut p: Part, at: &At<'_>, time: f32, out: &mut Vec<Card>, lights: &mut Vec<Light>) {
	let Kind::Storm(phase) = p.kind else { return };
	let Some([span, grade, end]) = at.normal else { return };
	if !span.is_finite() || span <= 0. {
		return;
	}
	let high = grade > 0.;
	let scale = tune("wfx_dash_size", 1.).clamp(0.5, 1.);
	let width = span * scale;
	let dye = [at.rgb[0], at.rgb[1], at.rgb[2]];
	let (reach, gain) = match phase {
		Phase::Wake => {
			// A measured polyline supplies its own width and normalized U
			// interval. One texture across all spans, one lamp on the head.
			let Some(start) = at.to else { return };
			p.size = [width * (47. / 16.); 2];
			let mut line = parts::segment(&p, start, at.pos, time, at.rgb, 0., 1.);
			line.f[0] = -49. - grade;
			line.g[2] = end;
			out.push(line);
			return;
		}
		Phase::Muzzle => (tune("wfx_flash_radius", 5.6), tune("wfx_flash_power", 5.2)),
		Phase::Flight => (
			2.8 * tune("wfx_flight_radius", 1.62),
			0.96 * tune("wfx_flight_power", 5.4),
		),
		Phase::Contact => (tune("wfx_contact_radius", 5.8), tune("wfx_contact_power", 7.8)),
	};
	let from = at.to.filter(|b| (0..3).any(|j| b[j] != at.pos[j]));
	let (pos, seg) = if phase == Phase::Flight {
		lamp::span(at.pos, from.unwrap_or(at.pos))
	} else {
		(at.pos, [0.; 3])
	};
	lights.push(Light {
		pos,
		seg,
		born: time,
		life: 0.,
		reach,
		rgb: dye.map(|v| v * gain),
		shape: Default::default(),
	});

	// Span is supplied by the pack. Outer margins register the painted
	// scatter about the hot centre, in the proportions of the two studies.
	let layer = if high { -46. } else { -42. };
	let (piece, envelope) = match phase {
		Phase::Muzzle => (0., 1.45),
		Phase::Flight => (1., if high { 64. / 16. } else { 62. / 17. }),
		Phase::Contact => (2., 1.),
		Phase::Wake => return,
	};
	p.size = [width * envelope; 2];
	let mut c = parts::base(&p, parts::K_SPRITE, at.pos, time, at.rgb, 0.);
	c.f[0] = layer - piece;
	out.push(c);

	// Contact may carry the last observed segment. Its width still
	// belongs to the round, independent of the contact painting.
	if (phase == Phase::Flight && end == 0.) || (phase == Phase::Contact && end > 0.) {
		if let Some(start) = from {
			// Increasing U runs from the observed rear endpoint to the hot tip.
			let ratio = if high { 47. / 16. } else { 28. / 17. };
			let line_width = if phase == Phase::Contact { end * scale } else { width };
			p.size = [line_width * ratio; 2];
			let mut line = parts::segment(&p, start, at.pos, time, at.rgb, 0., 1.);
			line.f[0] = layer - 3.;
			out.push(line);
		}
	}
}
