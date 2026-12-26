//! [PC] R&C3's volumetric cloud look per planet (build 17 item 7; R&C2: rac2/planet_clouds.rs, whose recipes these are).
//! Every retail sky shell stays (`sky_mask` 0): the clouds only add. Only levels whose
//! PS2 picture shows an open sky the camera can see get a look; space, halls, the skydives (the game's own cloud / dust layers
//! are what the camera falls through) and the vid-comics keep the PS2 sky.

use rac_engine::looks::CloudLook;

/// R&C1's fair-weather look (R&C2's `FAIR`).
pub(super) const FAIR: CloudLook = CloudLook {
	cu: 0.6,
	sc: 0.08,
	ac: 0.1,
	ci: 0.15,
	cc: 0.0,
	tower: 0.45,
	base: 1400.0,
	top: 5200.0,
	mid: 6400.0,
	high: 9500.0,
	density: 1.0,
	haze: 26000.0,
	wind: 40.0,
	heading: 0.6,
	sun: 2.0,
	hue: 0.35,
	dusk: 0.0,
	dusk_amb: 4.0,
	amb: 0.9,
	size: 1.5,
	farcov: 0.18,
	pale: 0.0,
	expo: 1.0,
	soft: 0.0,
	tint: None,
	form: 0.0,
	rim: 1.0,
	lining: 1.0,
	under: 1.0,
	feather: 0.0,
};

/// A low murky deck (R&C2's `MURK`): broken, feathered, dim, no lit rims.
const MURK: CloudLook = CloudLook { cu: 0.15, sc: 0.5, ac: 0.0, ci: 0.0, tower: 0.0, base: 1100.0, top: 3000.0, density: 0.9, haze: 11000.0, wind: 30.0, heading: 2.0, sun: 0.2, hue: 0.3, dusk: 0.5, dusk_amb: 2.0, amb: 0.3, size: 1.2, farcov: 0.08, expo: 0.45, rim: 0.0, lining: 0.2, under: 0.4, feather: 0.8, ..FAIR };

/// A heavy storm deck (R&C2's `STORM`).
const STORM: CloudLook = CloudLook { cu: 0.3, sc: 0.8, ac: 0.0, ci: 0.0, tower: 0.25, base: 1000.0, top: 3800.0, density: 2.2, haze: 13000.0, wind: 55.0, heading: 1.1, sun: 0.3, hue: 0.0, dusk: 0.35, dusk_amb: 4.0, amb: 0.3, size: 1.2, farcov: 0.12, expo: 0.35, form: 0.8, rim: 0.0, lining: 0.0, under: 0.3, feather: 0.6, ..FAIR };

/// Dark banks under a low coloured sun (R&C2's `SUNSET`): bodies dark, only the fringes lit.
const SUNSET: CloudLook = CloudLook { cu: 0.05, sc: 0.45, ac: 0.15, ci: 0.0, tower: 0.0, base: 1800.0, top: 3600.0, density: 1.0, haze: 20000.0, wind: 30.0, sun: 0.7, hue: 1.0, dusk: 1.0, dusk_amb: 0.15, amb: 0.3, size: 0.9, farcov: 0.0, expo: 0.7, rim: 0.2, under: 0.5, feather: 0.9, ..FAIR };

/// The daylight planets of `cloudlook=fair` (one fair-weather look).
pub(super) const DAY: [usize; 3] = [5, 16, 26];

/// The cloud look of `level`, None where the painted sky stays alone.
pub(super) fn look(level: usize) -> Option<CloudLook> {
	Some(match level {
		// Daxx: a blue day sky over the harbour town (g2 05: blue at the top left).
		5 => FAIR,
		// Level 16: a clear blue sky between the skyscrapers, a bright sun (t8g 16, g2 16).
		16 => CloudLook { ci: 0.25, cu: 0.5, ..FAIR },
		// Metropolis: a pale blue-grey sky over the city (g2 / t8g 26): flatter heaps, more veil, pale.
		26 => CloudLook { cu: 0.45, sc: 0.25, ci: 0.3, tower: 0.2, pale: 0.25, haze: 22000.0, tint: Some([0.85, 0.9, 0.95]), ..FAIR },
		// Level 11: a dusk sky with orange banks behind the blue towers (g2 / t8g 11).
		11 => CloudLook { tint: Some([0.95, 0.65, 0.45]), ..SUNSET },
		// Level 17: a purple dusk round the airship (g2 / t8g 17).
		17 => CloudLook { tint: Some([0.7, 0.55, 0.8]), ..SUNSET },
		// Level 14: a grey-teal storm sky over the plaza of domes (notes_planets "stormy dark cloud sky" [C]).
		14 => CloudLook { cu: 0.1, sc: 0.3, tower: 0.05, expo: 1.0, tint: Some([0.55, 0.7, 0.72]), ..STORM },
		// Florana: green jungle murk above the canopy (g2 / t8g 02: green haze).
		2 => CloudLook { tint: Some([0.6, 0.72, 0.5]), ..MURK },
		_ => return None,
	})
}
