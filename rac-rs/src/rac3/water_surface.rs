//! Class 0xb37 has its own mesh. A program-10 patch can coexist with it.
use rac_engine::{looks::Liquid, prims::{plain_tex, gain_kind, WorldQuad}};

// The water program also draws screens, shields and gain layers. These
// bases have a constant texture sample and interpolate their tint per vertex.
fn wash(q: &WorldQuad, check: impl Fn([u8; 4]) -> bool) -> bool {
	q.uv.iter().all(|uv| *uv == [0., 0.])
		&& q.colour.iter().all(|c| check(c.map(|v| (v * 128.).round() as u8)))
}

/// Glowing liquids need the red base of the game's lava (red 40 and more, green at most half of it). A dim or cool tint listed as
/// one by mistake stays water: no crust, embers, haze or light of its own.
fn hot(q: &WorldQuad) -> bool {
	let [r, g, b, _] = q.colour[0].map(|v| (v * 128.0).round() as u8);
	r >= 40 && g <= r / 2 && b <= r / 2
}

pub fn surface(level: usize, q: &WorldQuad) -> Option<Liquid> {
	match material(level, q) {
		Some(Liquid::Lava) if !hot(q) => Some(Liquid::OpaqueWater),
		k => k,
	}
}

fn material(level: usize, q: &WorldQuad) -> Option<Liquid> {
	let key = plain_tex(q.tex);
	// Only the first layer of the two-pass seas contributes geometry. Keeping
	// both colour layers in the base pass preserves FIX blending and the fog.
	if key == crate::lake::TWO_PASS_BASE {
		return match level {
			14 | 19 => Some(Liquid::Water),
			20 | 22 => Some(Liquid::Molten),
			_ => None, // dust under the dive
		};
	}
	if key < 0x1_0000 {
		return (crate::lake::water_key(level) == Some(key))
			.then_some(if level == 18 { Liquid::Sludge } else { Liquid::Water });
	}
	// Do not shade the same patch again for each light, gain or mask layer.
	if q.additive || gain_kind(q.tex) != 0 { return None; }
	let tint = q.colour[0].map(|v| (v * 128.0).round() as u8);
	match (level, tint) {
		(19, [25, 60, 70, 100]) => Some(Liquid::Water),
		// The same green, alpha-96 base as the six-pass sludge in 28, also
		// present *below* the model-drawn ring in 27 (q24, q28..30).
		(8 | 27 | 28, [37, 75, 25, 96]) => Some(Liquid::Sludge),
		// The swimming sheet has a near-to-far alpha ramp. The higher
		// side channels keep the constant 96 coverage above.
		(28, [36..=37, 74..=75, 24..=25, 64..=128]) if wash(q, |[r, g, b, a]| {
			(36..=37).contains(&r) && (74..=75).contains(&g) && (24..=25).contains(&b) && (64..=128).contains(&a)
		}) => Some(Liquid::Sludge),
		// Separate yellow channels. Use the same light response as the
		// green and violet pools, with the local material palette.
		(13, [75, 75, 25, 96] | [50, 50, 10, 96]) | (10, [75, 100, 0, 48])
			if wash(q, |c| c == tint) => Some(Liquid::Sludge),
		// The cave pools (q47..49) use a different mesh and palette from
		// the dust at z 92.8 (q35). The dive's haze stays in the base pass.
		(9, [22, 40, 7, 128]) => Some(Liquid::Sludge),
		// Below the Florana lake. Cover::hides has already removed obscured
		// geometry when looking down from the opaque swamp.
		(2, [40, 12, 0, 128]) if q.pos.iter().all(|p| p[2] < 44.0) => Some(Liquid::Lava),
		(7, [40, 12 | 16, 0, 128]) => Some(Liquid::Lava),
		// A strip runs from deep orange to pale orange in five bands.
		// Its first band can be behind the eye for the entire frame.
		(7, [40..=96, 12..=48, 0, 127..=128]) if wash(q, |[r, g, b, a]| {
			b == 0 && (127..=128).contains(&a) && (40..=96).contains(&r) && (12..=48).contains(&g)
		}) => Some(Liquid::Lava),
		// The lava pool behind the rotating platform.
		(10, [40, 0, 0, 128]) => Some(Liquid::Lava),
		(10, [40..=96, 0..=40, 0, 127..=128]) if wash(q, |[r, g, b, a]| {
			b == 0 && (127..=128).contains(&a) && (40..=96).contains(&r) && g <= 40
		}) => Some(Liquid::Lava),
		// The molten base in q128 has zero vertex alpha. Its scrolling
		// masked layers supply the colour. The white panels are separate.
		(34, [40, 0, 0, 0]) => Some(Liquid::Molten),
		(21, [64, 0, 64, 128]) => Some(Liquid::Plasma),
		(35, [29, 127, 121, 24]) => Some(Liquid::ColdWater),
		// The moat of the arena (and the tank at 280, 221) is dark water under a red sky, no lava: the same light picture as the blue
		// basins of this map (TEX0 0x80066da5dd30b371) with a dim tint (55, 12, 0). Lava has its own picture and (96, 32, 16) over a
		// base of red 40 on every map that has it (2, 7, 10) [C: RAM of saves 0043, 0290, 0016, 0121, 0002]. The ground under it (id 11,
		// the hero sinks) says nothing: the sludge of 9, 13, 17 and 27 has it, too.
		(4, [16, 8, 2, 128]) if wash(q, |c| c == tint) => Some(Liquid::OpaqueWater),
		// Lower cisterns and shallow basins can share a scene with
		// opaque toxic surfaces. Select the transparent water independently.
		(4, [15, 20, 22, 96]) | (8, [25, 46, 58, 64])
		| (9, [100, 50, 100, 25])
			if wash(q, |c| c == tint) => Some(Liquid::ShallowWater),
		(14, [5, 10, 15, 128]) if wash(q, |c| c == tint) => Some(Liquid::OpaqueWater),
		(6 | 17, [85, 100, 0, 48]) if wash(q, |c| c == tint) => Some(Liquid::Sludge),
		_ => None,
	}
}
