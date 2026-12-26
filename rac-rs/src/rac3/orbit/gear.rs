//! Equipment previews use the assembled mount pose rather than the deployed effect pose.
use rac_formats::mesh::Mesh;
pub fn mount(id: u16, m: &mut Mesh) {
	if id != 0x25f {
		return;
	}
	// [P86 UI] From the disc's class space (rotors up) into the one this assembly was made in.
	for p in m.positions.iter_mut().chain(&mut m.normals) {
		*p = [p[0], -p[2], p[1]];
	}
	let lo = m.positions.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min);
	let hi = m.positions.iter().map(|p| p[1]).fold(f32::NEG_INFINITY, f32::max);
	// The Phoenix assembly has separate main rotor, spacer and stabiliser groups.
	// Retail meshes without that spacing already carry their own mount.
	if !(1.29..1.4).contains(&(hi - lo)) || !(-1.16..-1.08).contains(&lo) {
		return;
	}
	// The two animated mounts meet on the player's pack. Join them on the standalone display.
	let mut hub = super::ui::orbit::exhibits::Builder(Mesh::new("Rotor mount".into()));
	hub.lathe(
		[0.; 3],
		[1.; 3],
		28,
		false,
		&[
			(-0.02, 0., 0x253851),
			(-0.02, 0.07, 0x29384a),
			(0.06, 0.084, 0xd39829),
			(0.075, 0.084, 0x32445a),
			(0.115, 0.055, 0x82919f),
			(0.15, 0.035, 0x364554),
			(0.268, 0.035, 0xffac20),
			(0.28, 0., 0x263850),
		],
	);
	let base = m.positions.len() as u32;
	m.colours.resize(base as usize, [128.; 4]);
	m.uvs.resize(base as usize, [0.; 2]);
	m.normals.resize(base as usize, [0., 0., 1.]);
	m.positions.extend(hub.0.positions.into_iter().map(|[x, y, z]| [x, -z, y + 0.1]));
	m.normals.extend(hub.0.normals.into_iter().map(|[x, y, z]| [x, -z, y]));
	m.uvs.extend(hub.0.uvs);
	m.colours.extend(hub.0.colours);
	m.faces.extend(hub.0.faces.into_iter().map(|(_, f)| (0x6fff0, f.map(|i| i + base))));
	let orient = |[x, y, z]: [f32; 3]| [x, 0.94 * z + 0.341 * y, -0.94 * y + 0.341 * z];
	for [x, y, z] in &mut m.positions {
		if *y < -0.8 {
			*y += 0.723;
			*x *= 0.88;
			*z = (*z - 0.1) * 0.88 + 0.1;
		} else if *y < -0.4 {
			*y += 0.283;
		}
		[*x, *y, *z] = orient([*x, *y, *z - 0.1]);
	}
	for n in &mut m.normals {
		*n = orient(*n);
	}
}

pub const TITLE: u16 = 0xf820;
pub const MARK: u32 = 0x5ef50;
pub fn brand() -> Option<(u32, u32, Vec<u8>)> {
	let bytes = include_bytes!("../../../../launcher/assets/rac-rs-256.png");
	let pixels = rac_engine::achievements::icons::decode(bytes, 256).ok()?;
	Some((256, 256, pixels.into_iter().flatten().collect()))
}

/// Initial three-quarter angle. The direction is relative to each local barrel or rig.
pub fn angle(model: Option<u16>) -> f32 {
	super::show::heading(model) // [P86 UI] one table for every page
}
