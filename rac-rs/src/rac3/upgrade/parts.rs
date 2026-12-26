//! [b71 A] Choreography and the four callouts of each R&C3 weapon family (`arsenal::ALL` order). Points are fractions of the
//! model's box in the reveal basis (x along the barrel, y up, z across); the engine pins each to the nearest mesh vertex.
use rac_engine::viewer::reveal::{
	finish::{labels, Detail},
	Assembly, Pattern,
};

pub(super) fn assembly(family: usize, level: u8) -> Assembly {
	Assembly { pattern: pattern(family), parts: labels(layout(family), level), mesh: &[], mount: None }
}

pub(super) fn pattern(family: usize) -> Pattern {
	match crate::arsenal::ALL.get(family).map(|f| f.base) {
		Some(0x3f | 0x97) => Pattern::Matrix,                             // Annihilator, RY3NO: tube clusters
		Some(0x57 | 0x5f | 0x67 | 0x77 | 0x13 | 0x15 | 0x16) => Pattern::Shell, // gloves and launchers with a housing
		Some(0x47 | 0x4f | 0x7f | 0x8f | 0x10) => Pattern::Fan,                 // spread heads, whip, coil
		_ => Pattern::Axial,
	}
}

const REAR_TOP: [u8; 3] = [27, 85, 28];
const FRONT_TOP: [u8; 3] = [89, 76, 41];
const REAR_LOW: [u8; 3] = [30, 22, 25];
const FRONT_LOW: [u8; 3] = [81, 29, 25];

#[rustfmt::skip]
fn layout(family: usize) -> [Detail; 4] {
	let base = crate::arsenal::ALL.get(family).map_or(0, |f| f.base);
	match base {
		0x27 => [("CAPACITOR", "Charged upper cell", "Twin storage coils", REAR_TOP), ("EMITTER", "Forked muzzle prongs", "Arc focusing tips", FRONT_TOP),
			("GRIP", "Moulded hand guard", "Ribbed trigger frame", REAR_LOW), ("RAIL", "Lower guide rail", "Stepped heat vents", FRONT_LOW)],
		0x2f => [("DRUM", "Rotary feed drum", "Stacked ammo ring", REAR_TOP), ("BARRELS", "Spinning barrel cluster", "Fluted cooling sleeves", FRONT_TOP),
			("STOCK", "Braced rear stock", "Recoil damper", REAR_LOW), ("SHROUD", "Lower barrel shroud", "Vented guard plate", FRONT_LOW)],
		0x37 => [("TANK", "Infection canister", "Bubbling culture vial", REAR_TOP), ("NOZZLE", "Spray nozzle", "Twin dispersal jets", FRONT_TOP),
			("PUMP", "Hand pump grip", "Pressure regulator", REAR_LOW), ("FEED", "Lower feed line", "Coiled supply tube", FRONT_LOW)],
		0x3f => [("MAGAZINE", "Rocket magazine", "Twin rack loader", REAR_TOP), ("TUBES", "Clustered launch tubes", "Staggered barrels", FRONT_TOP),
			("BRACE", "Shoulder brace", "Counterweight block", REAR_LOW), ("GUIDANCE", "Lower guidance pod", "Seeker lens", FRONT_LOW)],
		0x47 => [("RESERVOIR", "Upper fluid tank", "Pressurised dome", REAR_TOP), ("HEADS", "Spread of jaws", "Branching emitters", FRONT_TOP),
			("GRIP", "Curved hand grip", "Ridged trigger", REAR_LOW), ("CHAMBER", "Lower mixing chamber", "Ribbed manifold", FRONT_LOW)],
		0x4f => [("HOPPER", "Disc hopper", "Stacked blade feed", REAR_TOP), ("LAUNCHER", "Spinning launch rail", "Guide fins", FRONT_TOP),
			("GRIP", "Angled hand grip", "Trigger guard", REAR_LOW), ("MOTOR", "Lower spin motor", "Gear housing", FRONT_LOW)],
		0x57 => [("HATCH", "Upper drop hatch", "Twin hinge plates", REAR_TOP), ("BAY", "Agent deploy bay", "Release clamps", FRONT_TOP),
			("CUFF", "Wrist cuff", "Padded strap", REAR_LOW), ("BEACON", "Lower beacon", "Signal lights", FRONT_LOW)],
		0x5f => [("CORE", "Singularity core", "Containment ring", REAR_TOP), ("APERTURE", "Rift aperture", "Iris shutters", FRONT_TOP),
			("HANDLE", "Insulated handle", "Grip bands", REAR_LOW), ("COILS", "Lower field coils", "Stacked windings", FRONT_LOW)],
		0x67 => [("PROJECTOR", "Shield projector", "Hex emitter grid", REAR_TOP), ("PALM", "Palm launcher", "Folding vanes", FRONT_TOP),
			("CUFF", "Wrist cuff", "Charge gauge", REAR_LOW), ("CELL", "Lower power cell", "Twin batteries", FRONT_LOW)],
		0x6f => [("SCOPE", "Long-range scope", "Ranging optics", REAR_TOP), ("BARREL", "Accelerator barrel", "Flux rings", FRONT_TOP),
			("STOCK", "Shoulder stock", "Cheek rest", REAR_LOW), ("BIPOD", "Lower support", "Folding legs", FRONT_LOW)],
		0x77 => [("CANISTER", "Nitro canister", "Twin fuel cells", REAR_TOP), ("MORTAR", "Wide launch mouth", "Flared muzzle", FRONT_TOP),
			("GRIP", "Hand grip", "Safety lever", REAR_LOW), ("BREECH", "Lower breech", "Loading gate", FRONT_LOW)],
		0x7f => [("GENERATOR", "Plasma generator", "Glowing ring", REAR_TOP), ("LASH", "Energy lash", "Segmented tail", FRONT_TOP),
			("HILT", "Wrapped hilt", "Pommel cap", REAR_LOW), ("GUARD", "Lower guard", "Swept quillons", FRONT_LOW)],
		0x87 => [("HOPPER", "Intake hopper", "Storage dome", REAR_TOP), ("INTAKE", "Wide intake mouth", "Suction vanes", FRONT_TOP),
			("GRIP", "Hand grip", "Trigger pump", REAR_LOW), ("FAN", "Lower fan housing", "Turbine blades", FRONT_LOW)],
		0x8f => [("TANK", "Ray reservoir", "Bubbling dome", REAR_TOP), ("DISH", "Emitter dish", "Rippled reflector", FRONT_TOP),
			("GRIP", "Hand grip", "Dial trigger", REAR_LOW), ("ANTENNA", "Lower antenna", "Twin prongs", FRONT_LOW)],
		0x97 => [("MATRIX", "Missile matrix", "Stacked silos", REAR_TOP), ("TUBES", "Launch tubes", "Rotating cluster", FRONT_TOP),
			("BRACE", "Shoulder brace", "Armoured mount", REAR_LOW), ("TARGETER", "Lower targeter", "Lock-on array", FRONT_LOW)],
		0x10 => [("COIL", "Plasma coil", "Stacked windings", REAR_TOP), ("PRONGS", "Discharge prongs", "Arc fork", FRONT_TOP),
			("GRIP", "Insulated grip", "Ribbed handle", REAR_LOW), ("CAPACITOR", "Lower capacitor", "Charge bank", FRONT_LOW)],
		0x11 => [("TANK", "Magma tank", "Heat-sealed dome", REAR_TOP), ("NOZZLE", "Lava nozzle", "Flared spout", FRONT_TOP),
			("GRIP", "Heat-shield grip", "Valve trigger", REAR_LOW), ("PUMP", "Lower pump", "Piston housing", FRONT_LOW)],
		0x13 => [("HOPPER", "Bomb hopper", "Cluster feed", REAR_TOP), ("MOUTH", "Wide muzzle", "Bounce chute", FRONT_TOP),
			("GRIP", "Hand grip", "Thumb release", REAR_LOW), ("SPRINGS", "Lower springs", "Launch piston", FRONT_LOW)],
		0x15 => [("TURRET", "Folded turret", "Twin gun pods", REAR_TOP), ("LAUNCHER", "Palm launcher", "Deploy clamps", FRONT_TOP),
			("CUFF", "Wrist cuff", "Charge gauge", REAR_LOW), ("TRIPOD", "Lower legs", "Folding stand", FRONT_LOW)],
		0x16 => [("DOME", "Shield dome", "Layered plates", REAR_TOP), ("EMITTER", "Field emitter", "Pulse ring", FRONT_TOP),
			("CUFF", "Wrist cuff", "Charge strap", REAR_LOW), ("CELL", "Lower power cell", "Capacitor bank", FRONT_LOW)],
		_ => [("FRAME", "Upper frame", "Reinforced spine", REAR_TOP), ("MUZZLE", "Front muzzle", "Tuned emitter", FRONT_TOP),
			("GRIP", "Hand grip", "Trigger guard", REAR_LOW), ("HOUSING", "Lower housing", "Vented plate", FRONT_LOW)],
	}
}

#[test]
fn every_family_has_a_layout() {
	for i in 0..crate::arsenal::ALL.len() {
		assert_ne!(layout(i)[0].0, "FRAME", "{}", crate::arsenal::ALL[i].name);
	}
}
