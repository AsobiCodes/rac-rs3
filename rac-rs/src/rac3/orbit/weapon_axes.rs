//! PAL Weapons inventory only. Item record +0x10 selects the body, even
//! when a mod displays a different level. See our notes.

/// Absolute roll in degrees on the raw class, before show::stand's lean.
/// With this sign the muzzle stays on -Y, the main grip hangs down and
/// the auxiliary grip on -Z projects out the side: [x,y,z] -> [-z,y,x].
pub(super) fn roll(class: u16) -> Option<f32> {
	const GRIP_X: f32 = -90.;
	const DECK_Z: f32 = 0.;
	Some(match class {
		// Main grip extends along X. The extra handle is a side grip,
		// even on bodies where it extends much farther than the main grip.
		0x1863 | 0x1882 => GRIP_X, // Shock Blaster / Shock Cannon
		0x18be | 0x184f => GRIP_X, // N60 Storm / N90 Hurricane (stacked barrels)
		0x1861 | 0x1886 => GRIP_X, // Infector / Infecto-Bomb
		0x1864 | 0x1887 => GRIP_X, // Annihilator / Decimator
		0x184e | 0x1b4f => GRIP_X, // Spitting Hydra / Tempest
		0x1866 | 0x1c44 => GRIP_X, // Disc Blade Gun / Multi-Disc Gun
		0x1c67 | 0x186a => GRIP_X, // Rift Inducer / Rift Ripper
		0x0c04 => GRIP_X,          // Flux / Splitter Rifle, scope on +X
		0x1865 | 0x1885 => GRIP_X, // Nitro Launcher / Nitro Eruptor
		0x185b | 0x1892 => GRIP_X, // Suck Cannon / Vortex Cannon
		0x1870 | 0x1c63 => GRIP_X, // Qwack-O-Ray / Qwack-O-Blitzer
		0x1871 | 0x1de1 => GRIP_X, // RY3NO / RYNOCIRATOR (ends at V5)
		0x0c4a | 0x05ca => GRIP_X, // Plasma Coil / Plasma Storm
		0x05c9 | 0x0c59 => GRIP_X, // Lava Gun / Liquid Nitrogen Gun
		0x0e14 | 0x0e9e => GRIP_X, // Bouncer / Heavy Bouncer

		// The whip extends from the wide emitter at +X. Pommel at -X.
		0x1843 => -90., // Plasma Whip / Quantum Whip

		// Glove finger rows and paired housings already run across X.
		0x1852 => DECK_Z,          // Agents of Doom / Dread
		0x1868 | 0x1c65 => DECK_Z, // Holo Shield Glove / Ultra Shield Launcher
		0x0c5a | 0x0a65 => DECK_Z, // Miniturret / Megaturret Glove
		// No grip on this spherical device. Keep left/right caps horizontal.
		0x0a5c => 0., // Shield Charger / Tesla Barrier
		_ => return None,
	})
}
