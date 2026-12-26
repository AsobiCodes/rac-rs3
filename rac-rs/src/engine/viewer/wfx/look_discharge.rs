//! Composite live effects. The carrier supplies the characteristic motion.
//! The hot centre is separate from the animated sheath and coloured spill.
//! Sources face backwards along their wake (pos = head, to = previous point).
use super::{
	look_energy::{self, EnergyTint},
	rows::{Class, Kind, Look, Part, When},
};

pub const WHITE: EnergyTint = EnergyTint { core: [1.; 3], glow: [1.; 3], spark: [1.; 3] };

fn finish(name: &'static str, parts: Vec<Part>) -> &'static Look {
	Box::leak(Box::new(Look { name, parts: Box::leak(parts.into_boxed_slice()) }))
}

/// Take colour from the emitter. White highlights survive even a saturated source.
pub fn source(base: &'static Look) -> &'static Look {
	let mut parts = base.parts.to_vec();
	for p in &mut parts {
		p.tinted =
			!matches!(p.kind, Kind::Flash) && !(p.class == Class::Sprite && p.cell.layer == 0 && p.cell.first == super::atlas::C_DOT);
	}
	finish(base.name, parts)
}

/// Reuse the plasma flipbook at different physical sizes. A stationary or
/// newly allocated source still has a visible body and a point light.
pub fn flight(carrier: &'static Look, diameter: f32, reach: f32, gain: f32, history: u8) -> &'static Look {
	static BODY: std::sync::OnceLock<&'static Look> = std::sync::OnceLock::new();
	let orb = BODY.get_or_init(|| look_energy::orb("wfx_body", "ion sheath", WHITE));
	let mut parts: Vec<_> = carrier
		.parts
		.iter()
		.copied()
		.filter(|p| p.when == When::Live && !matches!(p.kind, Kind::Light { .. } | Kind::LineLight { .. }))
		.collect();
	for mut p in orb.parts.iter().copied().filter(|p| p.when == When::Live) {
		p.size = p.size.map(|s| s * diameter);
		match p.kind {
			Kind::LineLight { .. } => {
				p.kind = Kind::LineLight { reach, gain, flick: 0.12, back: 1, tail: 0.0 };
				p.tinted = true;
			}
			Kind::Sprite { fps } => {
				p.tinted = p.cell.layer != 0;
				if p.cell.frames > 1 {
					p.kind = Kind::Ion { fps };
				}
			}
			_ => {}
		}
		parts.push(p);
	}
	if history > 0 {
		// A faint broad afterimage behind a narrower, faster-decaying thread.
		let mut wake = parts[0];
		wake.cell = super::rows::Cell { layer: 0, first: super::atlas::C_STREAK, frames: 1, grid: 4 };
		wake.additive = true;
		wake.tinted = true;
		wake.class = Class::Trail;
		for (points, width, opacity) in [(history, 0.54, 0.39), (history.min(3), 0.19, 0.76)] {
			wake.kind = Kind::Trail { points };
			wake.colour = [[1.45, 1.45, 1.45, opacity]; 2];
			wake.size = [diameter * width; 2];
			wake.glow = 0.72;
			parts.push(wake);
		}
	}
	for p in &mut parts {
		if matches!(p.kind, Kind::Beam { .. }) {
			p.tinted = p.size[0] > 0.065;
		}
	}
	finish(carrier.name, parts)
}
