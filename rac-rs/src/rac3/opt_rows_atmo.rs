//! [PC] R&C3's Graphics rows of build 17 package A (items 5-8; R&C2's rows and five-language texts, rac2/modern_rows.rs): Sun
//! rays, Volumetric fog, Volumetric clouds, Vegetation, Particles, Smooth texture detail (they need Lighting Enhanced, package S's
//! row `lighting`), Draw distance and Culling (either lighting). The same pc_options keys and defaults as R&C2 (the launcher's).
//! `fill` = these rows' part of the Graphics verdict (options.rs `verdict`), `init` = the engine statics (options.rs `apply`).
use crate::opt_rows::{row, CH, CLASSIC, NO, OFF, TOG};
use rac_engine::gfx::Graphics;
use rac_engine::pcopts::{self, PcOptions};
use rac_engine::ui::{Cost, Needs, UiRow, T5};

pub const LOW: T5 = ["Low", "Faible", "Niedrig", "Baja", "Bassa"];
pub const MEDIUM: T5 = ["Medium", "Moyen", "Mittel", "Media", "Media"];
pub const HIGH: T5 = ["High", "\u{c9}lev\u{e9}", "Hoch", "Alta", "Alta"];
pub const Q4: &[T5] = &[OFF, LOW, MEDIUM, HIGH];
pub const QC: &[T5] = &[CLASSIC, LOW, MEDIUM, HIGH];
pub const LMH: &[T5] = &[LOW, MEDIUM, HIGH];
const VEG_VALUES: &[T5] = &[OFF, ["Moderate", "Mod\u{e9}r\u{e9}e", "M\u{e4}\u{df}ig", "Moderada", "Moderata"], ["Lush", "Luxuriante", "\u{dc}ppig", "Exuberante", "Rigogliosa"]];

/// Rows that show nothing until Lighting is Enhanced (package S's `lighting` row).
pub const LIGHT: Option<Needs> = Some(Needs { row: "lighting", min: 1, max: i32::MAX });

/// R&C2's / R&C1's measured speed levels for the same engine passes (rac2/modern_rows.rs `cost`).
mod cost {
	use rac_engine::ui::Cost;
	pub const FOG: Cost = Cost::Low;
	pub const PARTICLES: Cost = Cost::Low;
	pub const DRAW: Cost = Cost::Medium;
	pub const VEGETATION: Cost = Cost::High;
	pub const SUNRAYS: Cost = Cost::Low;
	pub const CLOUDS: Cost = Cost::Medium;
}

pub const SUNRAYS: UiRow = row(
	"sunrays",
	CH,
	["Sun rays", "Rayons de soleil", "Sonnenstrahlen", "Rayos de sol", "Raggi di sole"],
	[
		"Shafts of light around the sun and bright skies.",
		"Faisceaux de lumi\u{e8}re autour du soleil et des ciels clairs.",
		"Lichtstrahlen um die Sonne und an hellem Himmel.",
		"Haces de luz alrededor del sol y de los cielos brillantes.",
		"Fasci di luce attorno al sole e ai cieli luminosi.",
	],
	Q4,
	3,
	cost::SUNRAYS,
	LIGHT,
);

pub const FOG: UiRow = row(
	"fog",
	CH,
	["Volumetric fog", "Brouillard volum\u{e9}trique", "Volumetrischer Nebel", "Niebla volum\u{e9}trica", "Nebbia volumetrica"],
	[
		"Classic is the original fog. Low to High give the fog depth, so light shines through it.",
		"Classique est le brouillard d'origine. Faible \u{e0} \u{c9}lev\u{e9} lui donnent de la profondeur, la lumi\u{e8}re le traverse.",
		"Klassisch ist der Originalnebel. Niedrig bis Hoch geben ihm Tiefe, sodass Licht hindurchscheint.",
		"Cl\u{e1}sico es la niebla original. De Baja a Alta le dan profundidad y la luz la atraviesa.",
		"Classico \u{e8} la nebbia originale. Da Bassa ad Alta le danno profondit\u{e0} e la luce la attraversa.",
	],
	QC,
	3,
	cost::FOG,
	LIGHT,
);

pub const CLOUDS: UiRow = crate::opt_rows::with_note(row(
	"clouds",
	CH,
	["Volumetric clouds", "Nuages volum\u{e9}triques", "Volumetrische Wolken", "Nubes volum\u{e9}tricas", "Nuvole volumetriche"],
	[
		"Classic is the original sky. Low to High add 3D clouds.",
		"Classique est le ciel d'origine. Faible \u{e0} \u{c9}lev\u{e9} ajoutent des nuages en 3D.",
		"Klassisch ist der Originalhimmel. Niedrig bis Hoch f\u{fc}gen 3D-Wolken hinzu.",
		"Cl\u{e1}sico es el cielo original. De Baja a Alta a\u{f1}aden nubes en 3D.",
		"Classico \u{e8} il cielo originale. Da Bassa ad Alta aggiungono nuvole 3D.",
	],
	QC,
	3, // these defaults = a new player's file (install_start.rs `FIRST`); without the key: Classic, vegetation Moderate, draw Medium
	cost::CLOUDS,
	LIGHT,
), [
	"To High or away from High: after a restart",
	"Vers \u{c9}lev\u{e9} ou depuis \u{c9}lev\u{e9} : apr\u{e8}s un red\u{e9}marrage",
	"Auf Hoch oder von Hoch weg: nach einem Neustart",
	"Hacia Alta o desde Alta: tras reiniciar",
	"Verso Alta o da Alta: dopo un riavvio",
]);

pub const VEGETATION: UiRow = row(
	"vegetation",
	CH,
	["Vegetation", "V\u{e9}g\u{e9}tation", "Vegetation", "Vegetaci\u{f3}n", "Vegetazione"],
	[
		"Extra grass and plants on the planets. Off is the original.",
		"Herbe et plantes en plus sur les plan\u{e8}tes. Avec Non, c'est l'original.",
		"Zus\u{e4}tzliches Gras und Pflanzen auf den Planeten. Aus ist das Original.",
		"Hierba y plantas extra en los planetas. Con No se mantiene el original.",
		"Erba e piante in pi\u{f9} sui pianeti. Con No resta l'originale.",
	],
	VEG_VALUES,
	2, // [b19 F] plants grow only on the census-and-picture levels (veg.rs `LAWNS`)
	cost::VEGETATION,
	LIGHT,
);

pub const PARTICLES: UiRow = row(
	"particles",
	CH,
	["Particles", "Particules", "Partikel", "Part\u{ed}culas", "Particelle"],
	[
		"Classic keeps the original sparks and explosions. Low to High use the improved effects.",
		"Classique garde les \u{e9}tincelles et explosions d'origine. Faible \u{e0} \u{c9}lev\u{e9} utilisent les effets am\u{e9}lior\u{e9}s.",
		"Klassisch beh\u{e4}lt die originalen Funken und Explosionen. Niedrig bis Hoch nutzen die verbesserten Effekte.",
		"Cl\u{e1}sico mantiene las chispas y explosiones originales. De Baja a Alta usan los efectos mejorados.",
		"Classico mantiene le scintille e le esplosioni originali. Da Bassa ad Alta usano gli effetti migliorati.",
	],
	QC,
	3,
	cost::PARTICLES,
	LIGHT,
);

pub const TEXFILTER: UiRow = row(
	"texfilter",
	TOG,
	["Smooth texture detail", "D\u{e9}tail de texture liss\u{e9}", "Glatte Texturdetails", "Detalle de textura suave", "Dettaglio texture morbido"],
	[
		"Smooths the blocky look of close-up textures. Off keeps the original sharp texture pixels.",
		"Adoucit l'aspect pix\u{e9}lis\u{e9} des textures de pr\u{e8}s. Non garde les pixels d'origine.",
		"Gl\u{e4}ttet den pixeligen Look naher Texturen. Aus beh\u{e4}lt die originalen Texturpixel.",
		"Suaviza el aspecto pixelado de las texturas de cerca. No mantiene los p\u{ed}xeles originales.",
		"Ammorbidisce l'aspetto squadrato delle texture da vicino. No mantiene i pixel originali.",
	],
	NO,
	1,
	Cost::Low,
	LIGHT,
);

pub const DRAW: UiRow = row(
	"draw",
	CH,
	["Draw distance", "Distance d'affichage", "Sichtweite", "Distancia visual", "Distanza visiva"],
	[
		"How far into the distance the level is drawn, and from where on it uses simpler shapes. Plants keep their leaves at every level.",
		"Jusqu'o\u{f9} le niveau est dessin\u{e9}, et \u{e0} partir d'o\u{f9} ses formes sont simplifi\u{e9}es. Les plantes gardent toujours leurs feuilles.",
		"Wie weit der Level gezeichnet wird und ab wo er einfachere Formen nimmt. Pflanzen behalten auf jeder Stufe ihre Bl\u{e4}tter.",
		"Hasta d\u{f3}nde se dibuja el nivel y desde d\u{f3}nde usa formas m\u{e1}s simples. Las plantas conservan siempre sus hojas.",
		"Fin dove si disegna il livello e da dove usa forme pi\u{f9} semplici. Le piante conservano sempre le foglie.",
	],
	LMH,
	2,
	cost::DRAW,
	None,
);

pub const CULLING: UiRow = row(
	"culling",
	TOG,
	["Culling", "Masquage", "Culling", "Descarte", "Culling"],
	[
		"Skips drawing what the camera cannot see. On is faster and looks the same.",
		"Ne dessine pas ce que la cam\u{e9}ra ne voit pas. Avec Oui, c'est plus rapide et identique \u{e0} l'\u{e9}cran.",
		"\u{dc}berspringt, was die Kamera nicht sieht. Ein ist schneller und sieht gleich aus.",
		"Omite lo que la c\u{e1}mara no ve. Con S\u{ed} es m\u{e1}s r\u{e1}pido y se ve igual.",
		"Salta ci\u{f2} che la telecamera non vede. Con S\u{ec} \u{e8} pi\u{f9} veloce e l'immagine non cambia.",
	],
	NO,
	1,
	Cost::None,
	None,
);

/// The effect rows (Lighting Enhanced) in R&C2's Graphics-page order, then the world rows.
pub static EFFECTS: [UiRow; 6] = [TEXFILTER, FOG, PARTICLES, VEGETATION, SUNRAYS, CLOUDS];
pub static WORLD: [UiRow; 2] = [DRAW, CULLING];

/// Every row of this file.
pub fn all() -> impl Iterator<Item = &'static UiRow> {
	EFFECTS.iter().chain(WORLD.iter())
}

/// Preset values of these rows (R&C2's modern_menu.rs LOW / MEDIUM; High = every row on its highest value;
/// clouds follow the 0/1/3 steps in modern_menu.rs).
pub const PRESET_LOW: [(&str, i32); 8] = [("texfilter", 1), ("draw", 0), ("clouds", 0), ("sunrays", 1), ("fog", 0), ("particles", 1), ("culling", 1), ("vegetation", 1)];
pub const PRESET_MEDIUM: [(&str, i32); 8] = [("texfilter", 1), ("draw", 1), ("clouds", 1), ("sunrays", 2), ("fog", 1), ("particles", 2), ("culling", 1), ("vegetation", 2)];
pub const PRESET_HIGH: [(&str, i32); 8] = [("texfilter", 1), ("draw", 2), ("clouds", 3), ("sunrays", 3), ("fog", 3), ("particles", 3), ("culling", 1), ("vegetation", 2)];

/// The value row `id` has in `o` (None = not one of these rows). No key = the row's default.
pub fn value(o: &PcOptions, id: &str) -> Option<i32> {
	Some(match id {
		"sunrays" => o.sun_rays.map_or(3, |v| v.min(3)) as i32,
		"fog" => o.fog.map_or(3, |v| v.min(3)) as i32,
		"clouds" => o.clouds.map_or(0, |v| v.min(3)) as i32,
		"vegetation" => o.vegetation.unwrap_or(1).min(2) as i32,
		"particles" => o.particles.map_or(3, |v| v.min(3)) as i32,
		"texfilter" => o.texfilter.unwrap_or(true) as i32,
		"draw" => o.draw.unwrap_or(1).min(2) as i32,
		"culling" => o.culling.unwrap_or(true) as i32,
		_ => return None,
	})
}

/// Writes row `id` = `v` into `o`; false = not one of these rows.
pub fn apply(o: &mut PcOptions, id: &str, v: i32) -> bool {
	let lvl = v.clamp(0, 3) as u8;
	match id {
		"sunrays" => o.sun_rays = Some(lvl),
		"fog" => o.fog = Some(lvl),
		"clouds" => o.clouds = Some(lvl),
		"vegetation" => o.vegetation = Some(lvl.min(2)),
		"particles" => o.particles = Some(lvl),
		"texfilter" => o.texfilter = Some(v != 0),
		"draw" => o.draw = Some(lvl.min(2)),
		"culling" => o.culling = Some(v != 0),
		_ => return false,
	}
	true
}

/// These rows' part of the Graphics verdict (R&C2's options.rs `verdict`), on top of `g` whose `lighting` is already set
/// (package S's rows): the effect rows act only with Lighting Enhanced; Draw distance and Culling with either lighting.
pub fn fill(g: Graphics, o: &PcOptions) -> Graphics {
	let lit = g.lighting != 0;
	let r = o.graphics_rows();
	let sun_q = if lit { o.sun_rays.map_or(3, |v| v.min(3)) } else { 0 };
	let particles_q = if lit { o.particles.map_or(3, |v| v.min(3)) } else { 0 };
	Graphics {
		sun_rays: sun_q != 0,
		sun_q,
		fog_q: if lit { o.fog.map_or(3, |v| v.min(3)) } else { 0 },
		clouds_q: if lit { o.clouds.map_or(0, |v| v.min(3)) } else { 0 },
		veg: if lit { o.vegetation.unwrap_or(1).min(2) } else { 0 }, // [b19 F] default Moderate as the engine's graphics_rows (veg.rs `grows` gates the levels)
		particles: particles_q != 0,
		particles_q,
		draw: pcopts::draw_level(r[12]),
		culling: o.culling.unwrap_or(true),
		..g
	}
}

/// The engine statics of these rows (options.rs `apply`, at the start and after every change): Smooth texture detail and the cloud
/// look mode (`cloudlook=`; review 17 B m4: set here, not in the pure verdict `fill`).
pub fn init(o: &PcOptions) {
	rac_engine::texfilter::set(o.texfilter.unwrap_or(true));
	crate::planet_sky::set_cloud_mode(o.extra_get(crate::planet_sky::KEY_LOOK));
	crate::opt_rows_water::invalidate();
}

/// A label for a test.
pub const fn label(r: &UiRow) -> &'static str {
	r.label[0]
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn defaults_round_trip_and_verdict() {
		let o = PcOptions::parse(crate::install_start::FIRST);
		for r in all() {
			assert_eq!(value(&o, r.id), Some(r.def), "{}: a new player's file reads the row's default", label(r));
		}
		let o = PcOptions::default();
		for r in all() {
			let mut o = PcOptions::default();
			let v = if r.def == 0 { 1 } else { 0 };
			assert!(apply(&mut o, r.id, v));
			assert_eq!(value(&o, r.id), Some(v), "{}", label(r));
			assert_eq!(value(&PcOptions::parse(&o.to_text()), r.id), Some(v), "{}: survives the file", label(r));
		}
		assert!(!apply(&mut PcOptions::default(), "hud", 1) && value(&o, "hud").is_none());
		// Classic lighting: every effect row off; draw distance / culling still follow the file.
		let g = fill(Graphics::CLASSIC, &o);
		assert!(!g.sun_rays && g.fog_q == 0 && g.clouds_q == 0 && g.veg == 0 && g.particles_q == 0 && g.culling && g.draw == 1);
		// Enhanced: R&C2's defaults (rays / fog / particles High, clouds Classic, vegetation Moderate; b19 F, the levels gated in veg.rs).
		let e = fill(Graphics { lighting: 1, ..Graphics::CLASSIC }, &o);
		assert!(e.sun_rays && e.sun_q == 3 && e.fog_q == 3 && e.clouds_q == 0 && e.veg == 1 && e.particles && e.particles_q == 3 && e.culling);
		let mut c = PcOptions::default();
		apply(&mut c, "clouds", 2);
		apply(&mut c, "culling", 0);
		apply(&mut c, "draw", 2);
		let e = fill(Graphics { lighting: 1, ..Graphics::CLASSIC }, &c);
		assert!(e.clouds_q == 2 && !e.culling && e.draw == 2);
		for p in [&PRESET_LOW, &PRESET_MEDIUM, &PRESET_HIGH] {
			assert!(p.iter().all(|(id, _)| all().any(|r| r.id == *id)));
		}
		assert!(PRESET_HIGH.iter().all(|(id, v)| all().find(|r| r.id == *id).is_some_and(|r| r.values.is_empty() || *v as usize == r.values.len() - 1)), "High = every row highest");
	}
}
