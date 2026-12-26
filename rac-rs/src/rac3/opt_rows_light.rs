//! [PC] Build 17 S: R&C3's Graphics rows for the light (items 3, 4): Lighting, Ambient occlusion, Dynamic shadows, Global
//! illumination (R&C2's rows `modern_rows.rs` LIGHT / SHADING, same keys, values and five-language texts) and World shadows (R&C3's
//! own row for R&C2's launcher key `worldshadows`, planet_sun.rs). `value` / `apply` answer for these ids only (opt_rows.rs chains
//! them); `LIGHTING_DEFAULT` is the one default that differs from R&C2 (see there).
use crate::opt_rows::{row, CH, CLASSIC, NO, OFF, TOG};
use rac_engine::pcopts::PcOptions;
use rac_engine::ui::{Cost, Needs, UiRow, T5};

/// Speed impact levels: R&C2's (= R&C1's measured, rac1/modern_menu/costs.rs) for the same engine passes.
mod cost {
	use rac_engine::ui::Cost;
	pub const LIGHTING: Cost = Cost::High;
	pub const AO: Cost = Cost::Low;
	pub const SHADOWS: Cost = Cost::Medium;
	pub const GI: Cost = Cost::High;
}

pub const LOW: T5 = ["Low", "Faible", "Niedrig", "Baja", "Bassa"];
pub const MEDIUM: T5 = ["Medium", "Moyen", "Mittel", "Media", "Media"];
pub const HIGH: T5 = ["High", "\u{c9}lev\u{e9}", "Hoch", "Alta", "Alta"];
pub const Q4: &[T5] = &[OFF, LOW, MEDIUM, HIGH];
const LIGHT_VALUES: &[T5] = &[CLASSIC, ["Enhanced", "Am\u{e9}lior\u{e9}", "Verbessert", "Mejorado", "Migliorato"]];

/// Rows that show nothing until Lighting is Enhanced.
pub const LIGHT: Option<Needs> = Some(Needs { row: "lighting", min: 1, max: i32::MAX });
/// World shadows show nothing while Dynamic shadows are Off (which itself needs Lighting: a chain).
pub const SHADOWS_ON: Option<Needs> = Some(Needs { row: "shadows", min: 1, max: i32::MAX });

/// [b17 S] Lighting's default on a file without the key: Enhanced (R&C2 and R&C1: Classic). The batch's lesson
/// R&C3's world shadows are on by default, and every
/// shadow, AO, GI, fog, water and sun-ray row needs Lighting Enhanced, so a Classic default would leave them all off.
pub const LIGHTING_DEFAULT: u8 = 1;

/// The `worldshadows` row's ids: Off = retail's moby shadows only, On = the world casts on every sun level (planet_sun.rs).
pub const KEY_WORLD: &str = crate::planet_sun::KEY;

pub const LIGHTING: UiRow = row(
	"lighting",
	CH,
	["Lighting", "\u{c9}clairage", "Beleuchtung", "Iluminaci\u{f3}n", "Illuminazione"],
	[
		"Classic is the original PS2 lighting. Enhanced is the new PC lighting. Classic also switches the new scenery light, shadows and reflections off.",
		"Classique est l'\u{e9}clairage PS2 d'origine. Am\u{e9}lior\u{e9} est le nouvel \u{e9}clairage PC. Classique coupe aussi la nouvelle lumi\u{e8}re du d\u{e9}cor, ses ombres et ses reflets.",
		"Klassisch ist die originale PS2-Beleuchtung. Verbessert ist die neue PC-Beleuchtung. Klassisch schaltet auch das neue Licht der Umgebung, ihre Schatten und Spiegelungen ab.",
		"Cl\u{e1}sico es la iluminaci\u{f3}n original de PS2. Mejorado es la nueva iluminaci\u{f3}n de PC. Cl\u{e1}sico tambi\u{e9}n apaga la nueva luz del escenario, sus sombras y sus reflejos.",
		"Classico \u{e8} l'illuminazione PS2 originale. Migliorato \u{e8} la nuova illuminazione PC. Classico spegne anche la nuova luce dello scenario, le sue ombre e i suoi riflessi.",
	],
	LIGHT_VALUES,
	LIGHTING_DEFAULT as i32,
	cost::LIGHTING,
	None,
);

pub const AO: UiRow = row(
	"ao",
	CH,
	["Ambient occlusion", "Occlusion ambiante", "Umgebungsverdeckung", "Oclusi\u{f3}n ambiental", "Occlusione ambientale"],
	[
		"Soft shadows in corners, creases and under objects.",
		"Ombres douces dans les coins, les creux et sous les objets.",
		"Weiche Schatten in Ecken, Falten und unter Objekten.",
		"Sombras suaves en rincones, pliegues y bajo los objetos.",
		"Ombre morbide negli angoli, nelle pieghe e sotto gli oggetti.",
	],
	Q4,
	3,
	cost::AO,
	LIGHT,
);

pub const SHADOWS: UiRow = row(
	"shadows",
	CH,
	["Dynamic shadows", "Ombres dynamiques", "Dynamische Schatten", "Sombras din\u{e1}micas", "Ombre dinamiche"],
	[
		"Real-time shadows cast by the level and the characters.",
		"Ombres en temps r\u{e9}el projet\u{e9}es par le niveau et les personnages.",
		"Echtzeit-Schatten von Level und Figuren.",
		"Sombras en tiempo real del nivel y de los personajes.",
		"Ombre in tempo reale proiettate dal livello e dai personaggi.",
	],
	Q4,
	3,
	cost::SHADOWS,
	LIGHT,
);

pub const WORLD: UiRow = row(
	KEY_WORLD,
	TOG,
	["World shadows", "Ombres du d\u{e9}cor", "Umgebungsschatten", "Sombras del escenario", "Ombre dello scenario"],
	[
		"Buildings, rocks, plants and the ground cast long sun shadows on planets with a sun. Off: only characters and objects cast.",
		"B\u{e2}timents, rochers, plantes et sol projettent de longues ombres au soleil sur les plan\u{e8}tes ensoleill\u{e9}es. Non : seuls les personnages et objets en projettent.",
		"Geb\u{e4}ude, Felsen, Pflanzen und Boden werfen auf sonnigen Planeten lange Sonnenschatten. Aus: nur Figuren und Objekte werfen Schatten.",
		"Edificios, rocas, plantas y el suelo proyectan largas sombras solares en planetas con sol. No: solo personajes y objetos.",
		"Edifici, rocce, piante e terreno proiettano lunghe ombre solari sui pianeti con il sole. No: solo personaggi e oggetti.",
	],
	NO,
	1,
	Cost::Low,
	SHADOWS_ON,
);

pub const GI: UiRow = row(
	"gi",
	CH,
	["Global illumination", "Illumination globale", "Globale Beleuchtung", "Iluminaci\u{f3}n global", "Illuminazione globale"],
	[
		"Light bounces off walls and floors; fire and weapon shots light up what is nearby.",
		"La lumi\u{e8}re rebondit sur les murs et les sols ; le feu et les tirs \u{e9}clairent les alentours.",
		"Licht prallt von W\u{e4}nden und B\u{f6}den ab; Feuer und Sch\u{fc}sse erhellen die Umgebung.",
		"La luz rebota en paredes y suelos; el fuego y los disparos iluminan lo que hay cerca.",
		"La luce rimbalza su muri e pavimenti; fuoco e colpi illuminano ci\u{f2} che \u{e8} vicino.",
	],
	Q4,
	3, // a new player's file (install_start.rs `FIRST`); a file without the key keeps it Off
	cost::GI,
	LIGHT,
);

/// The Graphics tab's light rows in order (Lighting first: the rows below need it).
pub static ROWS: [UiRow; 5] = [LIGHTING, AO, SHADOWS, WORLD, GI];

/// Lighting with R&C3's default (`LIGHTING_DEFAULT`): 0 Classic, 1 Enhanced. The verdict's `r[0]`.
pub fn lighting(o: &PcOptions) -> u8 {
	o.lighting.unwrap_or(LIGHTING_DEFAULT).min(1)
}

/// The row values of these ids (None for any other id).
pub fn value(o: &PcOptions, id: &str) -> Option<i32> {
	Some(match id {
		"lighting" => lighting(o) as i32,
		"ao" => o.ao_level() as i32,
		"shadows" => o.shadows_level() as i32,
		"gi" => o.gi.unwrap_or(0).min(3) as i32,
		KEY_WORLD => (crate::planet_sun::Rule::parse(o.extra_get(KEY_WORLD)) != crate::planet_sun::Rule::Off) as i32,
		_ => return None,
	})
}

/// Sets one of these rows (false for any other id).
pub fn apply(o: &mut PcOptions, id: &str, v: i32) -> bool {
	let lvl = v.clamp(0, 3) as u8;
	match id {
		"lighting" => o.lighting = Some(lvl.min(1)),
		"ao" => o.ao = Some(lvl),
		"shadows" => o.shadows = Some(lvl),
		"gi" => o.gi = Some(lvl),
		// On = no key (the default rule, also for a launcher's `painted` / `all` set by hand: only Off is written over them).
		KEY_WORLD => {
			let keep = o.extra_get(KEY_WORLD).map(str::to_owned).filter(|_| v != 0).filter(|k| crate::planet_sun::Rule::parse(Some(k)) != crate::planet_sun::Rule::Off);
			o.extra_set(KEY_WORLD, if v == 0 { Some("off".to_string()) } else { keep });
		}
		_ => return false,
	}
	true
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn defaults_and_round_trips() {
		let o = PcOptions::parse(crate::install_start::FIRST);
		for r in &ROWS {
			assert_eq!(value(&o, r.id), Some(r.def), "{}: a new file shows the row's default", r.id);
		}
		assert_eq!(lighting(&o), 1, "Enhanced by default (the world shadows need it)");
		let mut o = PcOptions::new();
		for (id, v) in [("lighting", 0), ("ao", 1), ("shadows", 2), ("gi", 3), (KEY_WORLD, 0)] {
			assert!(apply(&mut o, id, v));
			assert_eq!(value(&o, id), Some(v), "{id}");
		}
		assert_eq!(o.extra_get(KEY_WORLD), Some("off"));
		assert!(apply(&mut o, KEY_WORLD, 1));
		assert_eq!(o.extra_get(KEY_WORLD), None, "On = the default rule, no key");
		o.extra_set(KEY_WORLD, Some("painted".into()));
		assert!(apply(&mut o, KEY_WORLD, 1));
		assert_eq!(o.extra_get(KEY_WORLD), Some("painted"), "a hand-set rule survives On");
		assert!(!apply(&mut o, "fog", 1) && value(&o, "fog").is_none(), "other rows are not ours");
		assert_eq!(apply(&mut o, "lighting", 3).then(|| lighting(&o)), Some(1));
	}

	#[test]
	fn rows_need_the_light() {
		assert!(LIGHTING.needs.is_none());
		for r in [&AO, &SHADOWS, &GI] {
			assert_eq!(r.needs.map(|n| n.row), Some("lighting"), "{}", r.id);
		}
		assert_eq!(WORLD.needs.map(|n| (n.row, n.min)), Some(("shadows", 1)));
		assert!(ROWS.iter().all(|r| r.values.is_empty() || (r.def as usize) < r.values.len()));
	}
}
