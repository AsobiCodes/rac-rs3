//! [PC] R&C3's water Graphics rows (build 17 item 9; R&C2's `modern_rows.rs` "water" row and the launcher key `waves`): Water
//! (Classic / Low / Medium / High, key `water`, default High, shows only with Lighting Enhanced) and Waves (On / Off, key `waves`,
//! default On, only with Water on). Lava and vapour can also run independently.
//! Surface selection lives in water_looks.rs and water_surface.rs.
use crate::opt_rows::{row, with_note, NO, OFF, ON, TOG};
use crate::opt_rows_atmo::{LIGHT, QC};
use rac_engine::gfx::Graphics;
use rac_engine::pcopts::PcOptions;
use rac_engine::ui::{Cost, Needs, UiRow, T5};
use std::sync::atomic::{AtomicUsize, Ordering};

/// The Waves row shows nothing at Water Classic (and Water needs Lighting: a chain).
const WATER_ON: Option<Needs> = Some(Needs { row: "water", min: 1, max: i32::MAX });

const ONLY_SOME: T5 = [
	"Only on levels where the water is proven; the others keep the original look.",
	"Seulement dans les niveaux o\u{f9} l'eau est confirm\u{e9}e ; les autres gardent l'aspect d'origine.",
	"Nur in Levels mit best\u{e4}tigtem Wasser; die anderen behalten den Originallook.",
	"Solo en niveles con agua confirmada; los dem\u{e1}s mantienen el aspecto original.",
	"Solo nei livelli con acqua confermata; gli altri mantengono l'aspetto originale.",
];

pub const WATER: UiRow = with_note(
	row(
		"water",
		crate::opt_rows::CH,
		["Water", "Eau", "Wasser", "Agua", "Acqua"],
		[
			"Classic is the original water. Low to High use the improved water with reflections.",
			"Classique est l'eau d'origine. Faible \u{e0} \u{c9}lev\u{e9} utilisent l'eau am\u{e9}lior\u{e9}e avec reflets.",
			"Klassisch ist das Originalwasser. Niedrig bis Hoch nutzen das verbesserte Wasser mit Spiegelungen.",
			"Cl\u{e1}sico es el agua original. De Baja a Alta usan el agua mejorada con reflejos.",
			"Classico \u{e8} l'acqua originale. Da Bassa ad Alta usano l'acqua migliorata con riflessi.",
		],
		QC,
		3,
		Cost::High,
		LIGHT,
	),
	ONLY_SOME,
);

pub const WAVES: UiRow = row(
	"waves",
	TOG,
	["Waves", "Vagues", "Wellen", "Olas", "Onde"],
	[
		"Water Medium and High roll in waves.",
		"L'eau Moyen et \u{c9}lev\u{e9} roule en vagues.",
		"Wasser Mittel und Hoch rollt in Wellen.",
		"El agua Media y Alta se mueve en olas.",
		"L'acqua Media e Alta ondeggia.",
	],
	NO,
	1,
	Cost::Low,
	WATER_ON,
);

use rac_engine::lava_option as lava;
pub const LAVA: UiRow = row(lava::KEY, TOG,
	["Enhanced lava","Lave améliorée","Verbesserte Lava","Lava mejorada","Lava migliorata"],
	["Flowing crust, reflected heat, rocks, embers and volumetric steam.",
	"Croûte mobile, lumière, roches, braises et vapeur volumétrique.",
	"Fließende Kruste, Licht, Felsen, Glut und volumetrischer Dampf.",
	"Corteza en movimiento, luz, rocas, brasas y vapor volumétrico.",
	"Crosta in movimento, luce, rocce, braci e vapore volumetrico."],
	NO, 1, Cost::High, LIGHT);
pub static ROWS: [UiRow; 3] = [WATER, WAVES, LAVA];

pub fn all() -> impl Iterator<Item = &'static UiRow> {
	ROWS.iter()
}

/// Preset values (R&C2's LOW / MEDIUM / HIGH): Waves stays out of the presets (a key with no menu row in R&C2).
pub const PRESET_LOW: [(&str, i32); 1] = [("water", 1)];
pub const PRESET_MEDIUM: [(&str, i32); 1] = [("water", 2)];
pub const PRESET_HIGH: [(&str, i32); 1] = [("water", 3)];

pub fn value(o: &PcOptions, id: &str) -> Option<i32> {
	Some(match id {
		"water" => o.water.map_or(3, |v| v.min(3)) as i32,
		"waves" => o.waves.unwrap_or(true) as i32,
		lava::KEY => lava::from_opts(o) as i32,
		_ => return None,
	})
}

pub fn apply(o: &mut PcOptions, id: &str, v: i32) -> bool {
	match id {
		"water" => o.water = Some(v.clamp(0, 3) as u8),
		"waves" => o.waves = Some(v != 0),
		lava::KEY => { lava::set_from_ui(o, v); }
		_ => return false,
	}
	true
}

/// The water part of the Graphics verdict (options.rs `verdict`, after the lighting row): water_looks.rs `fill`.
pub fn fill(g: Graphics, o: &PcOptions) -> Graphics {
	crate::water_looks::fill(g, o)
}

/// [b18 R2, review 17 B m2] The rows that do nothing on `level` (pure): Water and Waves where the level's water is not the
/// Enhanced kind (`water_looks::enhanced`), World shadows on a level without a sun (`planet_sun::sunless`). Each pair = (row id,
/// greyed); the rows keep their value.
pub fn dead_on(level: usize) -> [(&'static str, bool); 4] {
	let no_water = !crate::water_looks::enhanced(level);
	let has_hot = matches!(level, 2 | 7 | 8 | 9 | 10 | 18 | 27 | 28);
	[(WATER.id, no_water), (WAVES.id, no_water), (crate::opt_rows_light::KEY_WORLD, crate::planet_sun::sunless(level) || level == 19), (LAVA.id, !has_hot)]
}

/// The level the dims were last written for (`NONE_LEVEL` = none greyed; `UNSET` = never written).
static DIMMED_FOR: AtomicUsize = AtomicUsize::new(UNSET);
const UNSET: usize = usize::MAX;
const NONE_LEVEL: usize = usize::MAX - 1;

/// host.rs `redraw`, every frame: greys the rows `dead_on(level)` names while a level's world is in the window; with no level
/// world (the title, a level load, the PS2 picture) no row is greyed [b19 F, review 18 B M1: the dims stayed as the last level left
/// them]. Writes only when the answer changes. The presets write greyed rows too (engine ui/model_edit.rs `apply_preset`).
/// [b20 F1, review 19 B m4] Also the rows of opt_rows_dead.rs (Vegetation, Snow & sand, Craters, Metal, Metal reflections), whose
/// texture facts come with each loaded world (the key holds their generation, so a reload writes them again).
pub fn invalidate() { DIMMED_FOR.store(UNSET, Ordering::Relaxed); }

pub fn follow(level: Option<usize>) {
	let key = level.map_or(NONE_LEVEL, |l| l.wrapping_add(crate::opt_rows_dead::generation() << 20));
	if DIMMED_FOR.swap(key, Ordering::Relaxed) == key {
		return;
	}
	let more = level.map_or_else(crate::opt_rows_dead::none, crate::opt_rows_dead::dead_on);
	rac_engine::ui::live::set_dim("supporters", level.is_some_and(|l| l != 18));
	rac_engine::ui::live::set_dim("clouds", level.is_some_and(|l| crate::planet_sky::clouds(l).is_none()));
	rac_engine::ui::live::set_dim("sunrays", level.is_some_and(|l|
		crate::planet_sun::sky_sun(l).is_none() && !crate::planet_sky::rays_from_key(l)));
	for (id, dead) in dims_for(level).into_iter().chain(more) {
		if id == crate::opt_rows_ground::ID_CRATERS {
			crate::opt_rows_ground::level_dim(dead);
			continue;
		}
		rac_engine::ui::live::set_dim(id, dead);
	}
}

/// What `follow` writes (pure): `dead_on(level)`, or nothing greyed without a level.
pub fn dims_for(level: Option<usize>) -> [(&'static str, bool); 4] {
	match level {
		Some(l) => dead_on(l),
		None => [(WATER.id, false), (WAVES.id, false), (crate::opt_rows_light::KEY_WORLD, false), (LAVA.id, false)],
	}
}

/// Unused names keep the value texts in one place for the launcher's tests.
pub const ON_OFF: [T5; 2] = [OFF, ON];

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn rows_round_trip_and_default() {
		let o = PcOptions::default();
		for r in all() {
			assert_eq!(value(&o, r.id), Some(r.def), "{}", r.label[0]);
			let mut w = PcOptions::default();
			let v = if r.def == 0 { 1 } else { 0 };
			assert!(apply(&mut w, r.id, v));
			assert_eq!(value(&w, r.id), Some(v));
			assert_eq!(value(&PcOptions::parse(&w.to_text()), r.id), Some(v), "{} survives the file", r.label[0]);
		}
		assert!(!apply(&mut PcOptions::default(), "fog", 1) && value(&o, "fog").is_none());
		assert!(PRESET_HIGH.iter().all(|(id, v)| all().find(|r| r.id == *id).is_some_and(|r| *v as usize == r.values.len() - 1)));
	}

	/// Review 17 B m2: Water / Waves greyed exactly where the Enhanced water does not run, World shadows exactly on sunless levels.
	#[test]
	fn dead_rows_follow_the_level() {
		let live: Vec<usize> = (0..=41).filter(|&l| !dead_on(l)[0].1 && !dead_on(l)[1].1).collect();
		assert_eq!(live, vec![2, 5, 7, 8, 9, 10, 12, 14, 18, 19, 20, 21, 22, 27, 28, 34, 35]);
		assert!(!dead_on(7)[3].1 && dead_on(1)[3].1);
		assert!(!dead_on(1)[2].1 && dead_on(6)[2].1, "Veldin has a sun, the arena hall none");
	}

	/// [b19 F, review 18 B M1] Every Graphics preset reaches every row while the level greys some of them (Water / Waves on Veldin,
	/// also World shadows on the sunless arena 6), so the Preset row names the preset right after the pick; and no level = nothing
	/// greyed (the title).
	#[test]
	fn presets_reach_greyed_rows() {
		for lv in [1, 6] {
			follow(Some(lv));
			assert!(rac_engine::ui::live::dim(WATER.id), "level {lv} greys Water");
			let mut m = rac_engine::ui::model::Model::new(crate::modern_menu::menu(), 0);
			for p in [0, 1, 2, 0] {
				m.apply_preset(p);
				assert_eq!(m.preset_index(), Some(p), "level {lv}: preset {p} covers the greyed rows");
			}
		}
		follow(None);
		assert!(dims_for(None).iter().all(|d| !d.1) && !rac_engine::ui::live::dim(WATER.id), "no level: nothing greyed");
	}
}
