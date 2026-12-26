//! [PC] Build 17 S (items 2, 3): R&C3's sun per level and the world shadows.
//! Lesson of R&C2: on EVERY
//! outdoor level with a sun the whole world (terrain, ties, shrubs, mobys) casts, by default; every other level is listed here
//! with its reason (indoor, space, vid-comic side view, no level), never silently left out.
//!
//! The light per sun level:
//! - `PAINTED`: levels whose painted (baked) terrain colours follow one sun:
//!   the cascades, the Enhanced sun and the sun rays come from that sun (`sky_sun` + `sky_key`), so the cast shadows fall the way
//!   the PS2 painting's shading does.
//! - every other sun level: the level's key light (light 0, the engine's `key_light`), raised to at least `RISE_DEG`
//!   (`sun_min_rise`) with the face test (`sun_face_test`): its painting follows no single sun the fit can name, so the shadows
//!   stay nearer their casters than a low key light would throw them (R&C2 build 86's slabs: Oozla, Notak), but every building
//!   still casts.
//! Rules (pc_options `worldshadows`, Options row "World shadows", opt_rows_light.rs): `on` (default; R&C2's `objects` and `all`
//! read the same) = the above; `painted` = only the PAINTED levels cast the world, the other sun levels every tie and moby (R&C2's
//! objects rule); `off` = retail's moby casters alone from the engine's own light. Not-sun levels draw no cascades (`sunless`):
//! their retail moby shadows stay, the PS2 look.

use rac_engine::looks::SmallCasters;

/// What a level is, for the sun (planet table our notes; kinds [C] from the sweep pictures / logs there).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
	/// Outdoor with a painted sky and daylight: the world casts.
	Sun,
	/// Outdoor at dusk / night: a low warm light [I]; the world casts from the key light like a `Sun` level without a fit.
	Dusk,
	/// An indoor hall, base, sewer or lab: no sun.
	Indoor,
	/// Space, a ship or a flight: no sun.
	Space,
	/// A Qwark vid-comic (side view, black fog): no world sun.
	Comic,
	/// No level on the disc at this number (or a test record).
	NoLevel,
}

/// Every level number 0..=40 with its kind and reason (our notes table).
pub const LEVELS: [(usize, Kind, &str); 41] = [
	(0, Kind::NoLevel, "boot / title: no world"),
	(1, Kind::Sun, "Veldin: outdoor, painted sunlit blue-grey dome, dirt and rock"),
	(2, Kind::Sun, "Florana: outdoor jungle, painted canopy sky"),
	(3, Kind::Space, "Starship Phoenix: ship decks under a star backdrop"),
	(4, Kind::Sun, "Marcadia: outdoor city of sandstone pillars, painted sky"),
	(5, Kind::Sun, "Daxx: island harbour town, painted blue dusk sky"),
	(6, Kind::Indoor, "Annihilation Nation red arena hall: closed hall, wall lamps"),
	(7, Kind::Indoor, "orange industrial lava halls (Clank on foot, vendor): interior views"),
	(8, Kind::Indoor, "blue alien interior with cyan lamps"),
	(9, Kind::Sun, "orange desert planet (tie-built town), painted orange sky"),
	(10, Kind::Indoor, "industrial hall, orange fog near 25 far 125"),
	(11, Kind::Dusk, "blue tower city under an open dusk sky (PS2 t17_11 f2931), deep blue fog far 125; key light el 90 (b17 sun_fit: no painted direction) [b18 E2: was Indoor]"),
	(12, Kind::Space, "space battle / skydive flight"),
	(13, Kind::Sun, "orange desert base (metal walkways, orange rock), the planet of 9 / 29"),
	(14, Kind::Sun, "stormy city of domes, hex-tiled plaza under a grey cloud sky"),
	(15, Kind::NoLevel, "empty level record (the loader dies on it)"),
	(16, Kind::Sun, "hub with blue light pillars, flower beds and a pool under a sky"),
	(17, Kind::Dusk, "airship / zeppelin town, painted dusk"),
	(18, Kind::Sun, "desert battle area, sand dunes and rock walls, pale painted sky"),
	(19, Kind::Sun, "green swamp / alien ruin, painted sky"),
	(20, Kind::Indoor, "Dr. Nefarious area: dark scene, black fog"),
	(21, Kind::Indoor, "neon club hall, magenta plasma floor"),
	(22, Kind::Dusk, "dark industrial city at night with a moon, orange lamps"),
	(23, Kind::Space, "cockpit / space-flight rail + lab interior, no sky"),
	(24, Kind::Indoor, "white interior hall (bunker)"),
	(25, Kind::NoLevel, "empty level record (the loader dies on it)"),
	(26, Kind::Sun, "Metropolis: city, painted city sky (+ a flight section)"),
	(27, Kind::Indoor, "spaceship lab interior, no sky"),
	(28, Kind::Indoor, "toxic sludge sewer, no sky"),
	(29, Kind::Sun, "Kavu island desert (sand, dust haze, sea), painted sky"),
	(30, Kind::Comic, "Qwark vid-comic 1 (cave), side view"),
	(31, Kind::Comic, "Qwark vid-comic (web factory), side view"),
	(32, Kind::Comic, "Qwark vid-comic (garden / hedge city), side view"),
	(33, Kind::Comic, "Qwark vid-comic (sea floor), side view"),
	(34, Kind::Comic, "Qwark vid-comic (foundry), side view"),
	(35, Kind::Comic, "Qwark vid-comic (ice cave), side view"),
	(36, Kind::Comic, "Qwark vid-comic (web factory), side view"),
	(37, Kind::NoLevel, "no level record seen in the sweeps"),
	(38, Kind::NoLevel, "no level record seen in the sweeps"),
	(39, Kind::NoLevel, "test / credits-like record, stops at field 1722"),
	(40, Kind::NoLevel, "no level record seen in the sweeps"),
];

/// The kind of `level` (NoLevel past the table).
pub fn kind(level: usize) -> Kind {
	LEVELS.get(level).map_or(Kind::NoLevel, |l| l.1)
}

/// A level the world casts on (a sun or dusk level).
pub fn sun_level(level: usize) -> bool {
	matches!(kind(level), Kind::Sun | Kind::Dusk)
}

/// (level, elevation deg, azimuth deg from +x towards +y) of the painted sun
/// On the others R&C3's baked terrain
/// holds almost no cast shade (ground roofed from straight up vs open: Veldin luma 0.471 / 0.486, level 9 0.447 / 0.497, level 18
/// 0.378 / 0.413; R&C2's Aranos 2 had 0.300 / 0.613), so no azimuth wins (Veldin's best t +4.4, share <= 0.5): their key light
/// is the sun there, with nothing painted for it to disagree with.
/// - 5 Daxx: passes at el 35..75; el 55: t az 336 (amp 10.6, share 0.98, peak +10.5), Lambert az 336 (amp 0.084, share 0.98),
///   blocked ground luma 0.386 vs open 0.493. The key light (el 55 az 30) is 54 deg off the painting.
/// - 17 airship town (dusk): passes at el 35 only, by a small margin: t az 141 (amp 5.7, share 0.75, peak +7.7), Lambert az 141
///   (amp 0.071, share 0.70), blocked 0.226 vs open 0.252 (10.3 % darker); the key light (el 22 az 0) is opposite.
pub const PAINTED: [(usize, f32, f32); 2] = [(5, 55.0, 336.0), (17, 35.0, 141.0)];

/// pc_options key of the world-shadow rule (R&C2's key).
pub const KEY: &str = "worldshadows";

/// The rule `worldshadows` picks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
	Off,
	Painted,
	On,
}

impl Rule {
	pub fn parse(v: Option<&str>) -> Rule {
		// [b19 F, review 17 B n6] no allocation: the engine asks this every frame
		let Some(v) = v.map(str::trim) else { return Rule::On };
		if v.eq_ignore_ascii_case("painted") {
			Rule::Painted
		} else if ["off", "0", "none", "false", "no"].iter().any(|w| v.eq_ignore_ascii_case(w)) {
			Rule::Off
		} else {
			Rule::On
		}
	}
}

fn rule() -> Rule {
	// [b24 V4] find-out switch, default off: RC3_SHADOW_RULE=off|painted|on.
	static ENV: std::sync::OnceLock<Option<Rule>> = std::sync::OnceLock::new();
	if let Some(r) = ENV.get_or_init(|| std::env::var("RC3_SHADOW_RULE").ok().map(|v| Rule::parse(Some(&v)))) {
		return *r;
	}
	Rule::parse(crate::options::get().extra_get(KEY))
}

/// The lowest elevation (deg) of the key light the world casts from on a sun level without a painted sun. Low on purpose (long
/// building shadows, the batch's lesson): the key lights stand at 15..60 deg [C sun_fit.txt: 1 el 45, 2 el 30, 4 el 35, 9 el 45,
/// 13 el 45, 14 el 60, 16 el 50, 18 el 50, 19 el 15, 22 el 22, 26 el 50, 29 el 45], so only 2, 4 and 22 are raised to 40
/// (a 10 m building throws 12 m). The launcher knob `worldshadowrise` raises it if a tour picture shows a slab.
pub const RISE_DEG: f32 = 40.0;
/// pc_options key (launcher knob): `RISE_DEG` in degrees (35..85; 35 = the engine's own floor).
pub const RISE_KEY: &str = "worldshadowrise";

fn rise_of(v: Option<&str>) -> f32 {
	let deg = v.and_then(|v| v.trim().parse::<f32>().ok()).filter(|d| d.is_finite()).map_or(RISE_DEG, |d| d.clamp(35.0, 85.0));
	deg.to_radians().sin()
}

/// A tie whose box bottom lies more than this many m above the eased camera height casts nothing under `Rule::Painted`'s object
/// casters (R&C2's `ROOF_M`, engine sunshadow/small.rs).
pub const ROOF_M: f32 = 2.5;
const SMALL: SmallCasters = SmallCasters { tie: f32::INFINITY, moby: f32::INFINITY, roof: ROOF_M };

/// The direction towards `level`'s painted sun (unit, Z up), None where the key light is used.
pub fn sky_sun(level: usize) -> Option<[f32; 3]> {
	PAINTED.iter().find(|p| p.0 == level).map(|&(_, el, az)| {
		let (e, a) = (el.to_radians(), az.to_radians());
		[e.cos() * a.cos(), e.cos() * a.sin(), e.sin()]
	})
}

/// No cascades at all (`Looks::sunless`): every level that is not a sun level (retail's moby shadows stay).
pub fn sunless(level: usize) -> bool {
	!sun_level(level)
}

/// [b18 E2] Sun levels whose play area lies under a huge overhead structure: the whole world casting lays it dark
/// There only the objects cast, with the roof rule (`SMALL`), under every rule that casts
/// (b19 F, review 18 B m2: `painted` cast the whole world from 17's painted sun, the dark town again).
pub const ROOFED: [usize; 1] = [17];

/// [b24 V4] Sun levels whose PS2 picture already carries its own shade in the baked terrain / tie colours (14: the grey-teal plaza
/// walls; 22: a night city whose key light is a lamp, not a sun): the world casts nothing there, as `Rule::Off`; mobys keep their
/// shadows. The sweep G2: the cascade shadow stacked on the baked shade was the native-only hard
/// shadow edge (l14_4100 error 40.2 -> 27.3, l22 9.7 -> 6.4 against the PS2 picture with the world casting off).
// PAL 19 uses its own shade in the cyan caverns. The exterior light
// lifted to 40 degrees and the roof shadow together darken the entire
// floor and the vertical ice faces. Keep the original key and the
// game's object shadows, as in the q204 shadow comparison.
// [b74 QC, G8] PAL 13 (the desert base): its play areas are roofed halls and corridors whose baked colours carry their own lamp
// light; the sun cascades from the key light laid every save of the sweep dark (b74 QS levels.txt: 0085..0102).
// [b75 SH2] 14 left this list: with the roof rule its halls stay
// bright, the plaza gains crisp shadows, and the street's new shade is real [C: RAC_SUN_LOG_AT on 0230, run b75SH2L14b]: opaque
// overhead decks (ties 1186 / 1232, z 197.0..198.5, 5.4 m over the street, texels never cut) under the 60 deg key light.
pub const BAKED: [usize; 3] = [13, 19, 22];

/// Whether the whole world casts on `level` under `rule` (pure).
pub fn casts(level: usize, rule: Rule) -> bool {
	!ROOFED.contains(&level)
		&& !BAKED.contains(&level)
		&& match rule {
			Rule::On => sun_level(level),
			Rule::Painted => sky_sun(level).is_some(),
			Rule::Off => false,
		}
}

/// `Looks::sun_mobys_only`.
pub fn mobys_only(level: usize) -> bool {
	!(casts(level, rule()) || cast_all_probe(level))
}

/// [b75 SH] Find-out switch RC3_CAST_ALL=1: the whole world casts on every sun level, `ROOFED` / `BAKED` too (with the roof rule
/// `sun_roof_free`, which may make those lists unneeded). Off by default.
fn cast_all_probe(level: usize) -> bool {
	static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*ON.get_or_init(|| std::env::var("RC3_CAST_ALL").is_ok_and(|v| v.trim() == "1")) && sun_level(level) && rule() == Rule::On
}

/// The object casters on a level where the world does not cast (pure): `painted` keeps R&C2's objects rule on the other sun levels.
pub fn small_casters(level: usize, rule: Rule) -> Option<SmallCasters> {
	((rule == Rule::Painted || (rule == Rule::On && ROOFED.contains(&level))) && sun_level(level) && !casts(level, rule)).then_some(SMALL)
}

/// `Looks::sun_small_casters`.
pub fn sun_small_casters(level: usize) -> Option<SmallCasters> {
	small_casters(level, rule()).filter(|_| !cast_all_probe(level))
}

/// The lowest light elevation (sine) on `level` (pure): 0 (the engine's floor) on a painted-sun level, under `off` and on levels
/// without a sun; else `rise`.
pub fn min_rise(level: usize, rule: Rule, rise: f32) -> f32 {
	if rule == Rule::Off || level == 19 || !sun_level(level) || sky_sun(level).is_some() {
		0.0
	} else {
		rise
	}
}

/// `Looks::sun_min_rise`.
pub fn sun_min_rise(level: usize) -> f32 {
	let o = crate::options::get();
	min_rise(level, rule(), rise_of(o.extra_get(RISE_KEY)))
}

pub const KEY_EL: [(usize, f32); 13] = [(1, 45.0), (2, 30.0), (4, 35.0), (9, 45.0), (11, 90.0), (13, 45.0), (14, 60.0), (16, 50.0), (18, 50.0), (19, 15.0), (22, 22.0), (26, 50.0), (29, 45.0)];

/// Whether `min_rise` really lifts `level`'s key light (pure): a rise above the level's own key elevation (`KEY_EL`; a level
/// missing there counts as raised). `rise_deg` = the floor in degrees.
pub fn raised(level: usize, rule: Rule, rise_deg: f32) -> bool {
	min_rise(level, rule, 1.0) > 0.0 && KEY_EL.iter().find(|k| k.0 == level).is_none_or(|k| k.1 < rise_deg)
}

/// `Looks::sun_face_test`: exactly where the light is raised (a wall facing away from a light that is not the painting's keeps its
/// own painted shade, R&C2 b103 W4). [b19 F, review 17 B m3] Only where the key light was below the floor (2, 4, 22 at the
/// default 40 deg), not on every unpainted sun level.
pub fn sun_face_test(level: usize) -> bool {
	let o = crate::options::get();
	let deg = rise_of(o.extra_get(RISE_KEY)).asin().to_degrees();
	raised(level, rule(), deg)
}

/// [b75 SH, G8] `Looks::sun_roof_free`: on every level, a world surface with a roof straight above it takes no cast sun shadow on
/// its baked colour (engine sunrecv.wgsl `sun_roof`): R&C3 bakes the rooms' own lamp light (Daxx interiors 0057 / 0059 / 0063, the
/// Phoenix hub, the airship town were far darker than the PS2 with the cascades on); open sky keeps every cast shadow
/// Find-out switch RC3_ROOF=0 = off (the build 74 picture).
pub fn sun_roof_free(_level: usize) -> bool {
	static OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	!*OFF.get_or_init(|| std::env::var("RC3_ROOF").is_ok_and(|v| v.trim() == "0"))
}

/// [b75 SH2] How far the sun shadows reach (view metres) on a level where the whole world casts: past the 110 m of the three view
/// cascades (High; 80 m Medium) a 4th, coarser cascade (engine sunshadow.rs `with_far`) out to here, so the canyons, towers and
/// cliffs beyond the near ground keep their shadows.
pub const FAR_M: f32 = 300.0;

/// [b75 SH2] `Looks::sun_far`: `FAR_M` where the whole world casts (`casts`), else 0 (objects-only levels gain nothing far away).
/// Find-out switch RC3_FAR=<metres> (0 = off: the build 74 reach).
pub fn sun_far(level: usize) -> f32 {
	static FAR: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
	let m = *FAR.get_or_init(|| std::env::var("RC3_FAR").ok().and_then(|v| v.trim().parse::<f32>().ok()).filter(|m| m.is_finite() && *m >= 0.0).unwrap_or(FAR_M));
	if casts(level, rule()) || cast_all_probe(level) { m } else { 0.0 }
}

/// `Looks::sky_key`: the Enhanced sun follows the painted sun.
pub fn sky_key(level: usize) -> bool {
	sky_sun(level).is_some()
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn every_level_has_a_reason() {
		for (i, l) in LEVELS.iter().enumerate() {
			assert_eq!(l.0, i, "the table is in level order");
			assert!(!l.2.is_empty());
		}
		let sun: Vec<usize> = LEVELS.iter().filter(|l| l.1 == Kind::Sun).map(|l| l.0).collect();
		assert_eq!(sun, [1, 2, 4, 5, 9, 13, 14, 16, 18, 19, 26, 29], "the planet table's sun candidates");
		assert!((30..=36).all(|l| kind(l) == Kind::Comic) && kind(15) == Kind::NoLevel && kind(25) == Kind::NoLevel && kind(99) == Kind::NoLevel);
	}

	#[test]
	fn painted_suns_are_on_sun_levels() {
		for &(lv, el, az) in &PAINTED {
			assert!(sun_level(lv), "level {lv}");
			assert!(el >= crate::sun_fit::MIN_EL, "level {lv}: the engine casts from >= 35 deg");
			let d = sky_sun(lv).unwrap();
			assert!(((d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() - 1.0).abs() < 1e-5);
			assert!((d[2].asin().to_degrees() - el).abs() < 0.01 && (d[1].atan2(d[0]).to_degrees().rem_euclid(360.0) - az).abs() < 0.01);
		}
	}

	#[test]
	fn the_world_casts_on_every_sun_level_by_default() {
		assert_eq!(Rule::parse(None), Rule::On);
		assert_eq!(Rule::parse(Some("objects")), Rule::On, "R&C2's default name");
		assert_eq!(Rule::parse(Some(" ALL ")), Rule::On);
		assert_eq!(Rule::parse(Some("painted")), Rule::Painted);
		for v in ["off", "0", " NONE ", "false", "no"] {
			assert_eq!(Rule::parse(Some(v)), Rule::Off, "{v}");
		}
		for l in 0..48 {
			assert_eq!(casts(l, Rule::On), sun_level(l) && !ROOFED.contains(&l) && !BAKED.contains(&l), "level {l}");
			assert_eq!(sunless(l), !sun_level(l), "level {l}");
			assert!(!casts(l, Rule::Off) && small_casters(l, Rule::Off).is_none() && small_casters(l, Rule::On).is_some() == ROOFED.contains(&l));
			assert_eq!(min_rise(l, Rule::Off, 0.9), 0.0);
			if !sun_level(l) {
				assert!(!casts(l, Rule::Painted) && min_rise(l, Rule::On, 0.9) == 0.0);
			}
		}
		for l in BAKED {
			assert!(!casts(l, Rule::On) && small_casters(l, Rule::On).is_none(), "level {l}: baked shade, mobys only");
		}
		for r in [Rule::On, Rule::Painted] {
			assert!(!casts(17, r) && small_casters(17, r) == Some(SMALL), "level 17: objects only under {r:?} (ROOFED, review 18 B m2)");
		}
		assert_eq!(min_rise(19, Rule::On, 0.9), 0.0);
		for l in [1, 2, 4, 5, 9, 11, 16, 18, 26, 29] {
			assert!(casts(l, Rule::On), "level {l}: the world casts");
			let painted = sky_sun(l).is_some();
			assert_eq!(min_rise(l, Rule::On, 0.9), if painted { 0.0 } else { 0.9 }, "level {l}");
			assert_eq!(small_casters(l, Rule::Painted).is_some(), !painted, "level {l}");
		}
		for l in [3, 6, 7, 8, 10, 12, 20, 21, 23, 24, 27, 28, 30, 33, 36] {
			assert!(sunless(l), "level {l}: no sun, the PS2 look");
		}
	}

	/// [b19 F, review 17 B m3] The face test only where the floor lifts the key light.
	#[test]
	fn the_face_test_only_where_raised() {
		let at40: Vec<usize> = (0..48).filter(|&l| raised(l, Rule::On, RISE_DEG)).collect();
		assert_eq!(at40, vec![2, 4, 22]);
		assert!(raised(1, Rule::On, 50.0) && !raised(11, Rule::On, 85.0) && !raised(2, Rule::Off, 85.0) && !raised(5, Rule::On, 85.0));
		for (l, _) in KEY_EL {
			assert!(sun_level(l) && sky_sun(l).is_none(), "level {l}");
		}
		let unpainted: Vec<usize> = LEVELS.iter().filter(|l| sun_level(l.0) && sky_sun(l.0).is_none()).map(|l| l.0).collect();
		assert_eq!(unpainted, KEY_EL.map(|k| k.0).to_vec(), "every unpainted sun level has its key elevation");
	}

	#[test]
	fn the_rise_knob() {
		assert!((rise_of(None) - RISE_DEG.to_radians().sin()).abs() < 1e-6);
		assert!((rise_of(Some("10")) - 35f32.to_radians().sin()).abs() < 1e-6);
		assert!((rise_of(Some("90")) - 85f32.to_radians().sin()).abs() < 1e-6);
		assert_eq!(rise_of(Some("x")), rise_of(None));
	}

	/// [b18 S2] Build 17 drew no world shadow: host.rs never told the engine the level (`Gpu::level` stayed usize::MAX =
	/// `sunless`) nor that the world is the engine's (`Gpu::modern_ok` false = no Enhanced pass). Both lines must stay.
	#[test]
	fn the_host_feeds_the_level_and_the_enhanced_gate() {
		let host = include_str!("host.rs");
		assert!(host.contains("g.level = w.level;"), "take_world must set Gpu::level");
		assert!(host.contains("g.modern_ok = cam.is_some();"), "redraw must set Gpu::modern_ok");
		assert!(sunless(usize::MAX), "an unset level is sunless: the reason the shadows were missing");
		assert!(!sunless(1));
	}
}
