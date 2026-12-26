//! What stands where on the PC options page: the sections of the Display, Graphics, Controls (its last one), Game and Cheats tabs, in the
//! order a player looks for them, and the rules that grey a row (with the reason in the five languages). The rows themselves live in the
//! opt_rows*.rs tables; `find` copies one by its id.
use super::QUIT;
use crate::opt_rows::{self as base, find};
use crate::opt_rows_start::SHOWN as START;
use crate::{cheats, opt_rows_ach, opt_rows_atmo as atmo, opt_rows_display as display, opt_rows_fire as fire, opt_rows_fx as fx, opt_rows_ground as ground};
use crate::{opt_rows_light as light, opt_rows_ls as ls, opt_rows_p4 as p4, opt_rows_upscale::UPSCALING, opt_rows_water as water};
use rac_engine::ui::{Dead, UiRow, UiSection, UiTab, T5};

const fn sec(title: T5, rows: &'static [UiRow]) -> UiSection {
	UiSection { title, rows }
}

static SCREEN: [UiRow; 9] = [
	find(&base::SCREEN, "displaymode"), find(&base::SCREEN, "resolution"), base::ASPECT, base::FPS, base::SMOOTHING,
	find(&START, "p30vsync"), find(&START, "p30fps"), base::PICTURE, crate::opt_rows_ps2::ROW,
];
static PICTURE: [UiRow; 3] = [find(&display::PICTURE, "brightness"), find(&display::PICTURE, "contrast"), find(&START, "p30glow")];
static MENUS: [UiRow; 4] = [
	find(&crate::modern2_style::ROWS, crate::modern2_style::ID), find(&START, "p30language"), find(&START, "p30title"), find(&START, "p30bg"),
];
pub(super) static DISPLAY: [UiSection; 5] = [
	sec(["Screen", "Écran", "Bildschirm", "Pantalla", "Schermo"], &SCREEN),
	sec(["Picture", "Image", "Bild", "Imagen", "Immagine"], &PICTURE),
	sec(["HUD", "HUD", "HUD", "HUD", "HUD"], &base::HUD),
	sec(["Menus", "Menus", "Menüs", "Menús", "Menu"], &MENUS),
	sec(["Renderer", "Rendu", "Renderer", "Motor gráfico", "Renderer"], &display::RENDERER),
];

static UPSCALE: [UiRow; 6] = [
	find(&UPSCALING, "upscaler"), find(&UPSCALING, "upscale_q"), display::FRAMEGEN, base::RSCALE,
	find(&START, "dlss_preset"), find(&START, "scene_msaa"),
];
// Not shown, because the native renderer does not ask them (the keys stay in the file): Dynamic shadows, World shadows, Smooth texture
// detail, Surface detail, Culling, Metal, Metal reflections.
static LIGHT: [UiRow; 5] = [light::LIGHTING, find(&START, "p30tier"), find(&START, "p30rt"), light::GI, light::AO];
static EFFECTS: [UiRow; 9] = [
	atmo::PARTICLES, fire::FIRE, fire::SMOKE, find(&START, "p30haze"), atmo::SUNRAYS, atmo::FOG, atmo::CLOUDS, find(&START, "p30stars"),
	ground::SNOW,
];
static WORLD: [UiRow; 3] = [atmo::DRAW, atmo::VEGETATION, find(&START, "p30pages")];
static FUR: [UiRow; 2] = [fx::FUR, fx::FURSTYLE];
pub(super) static GRAPHICS: [UiSection; 8] = [
	sec(["Quality", "Qualité", "Qualität", "Calidad", "Qualità"], &super::QUALITY),
	sec(["Upscaling", "Mise à l'échelle", "Hochskalierung", "Escalado", "Upscaling"], &UPSCALE),
	sec(["Lighting", "Lumière", "Licht", "Luz", "Luce"], &LIGHT),
	sec(["Water and lava", "Eau et lave", "Wasser und Lava", "Agua y lava", "Acqua e lava"], &water::ROWS),
	sec(["Effects and sky", "Effets et ciel", "Effekte und Himmel", "Efectos y cielo", "Effetti e cielo"], &EFFECTS),
	sec(["World", "Monde", "Welt", "Mundo", "Mondo"], &WORLD),
	sec(["Ratchet's fur", "Fourrure de Ratchet", "Ratchets Fell", "Pelo de Ratchet", "Pelo di Ratchet"], &FUR),
	crate::weapon_options::SECTION,
];
/// The sections whose rows act on the PC picture only.
const PC_PICTURE: std::ops::Range<usize> = 2..8;

/// Every Graphics row must be in every preset (test in modern_menu.rs): what the older tables (`LOW` .. `HIGH`, the weapons) leave out.
/// Auto for the texture size, the edges and the DLSS model at every level: Auto is the best choice there, not a middle one. The light
/// quality follows the level.
type Change = (&'static str, i32);
pub(super) const fn whole(from: [Change; 41], tier: i32) -> [Change; 49] {
	let more = [("p30tier", tier), ("rscale", 2), ("p30rt", 1), ("p30pages", 0), ("p30stars", 1), ("p30haze", 1), ("scene_msaa", 1), ("dlss_preset", 0)];
	let mut out = [("", 0); 49];
	let mut i = 0;
	while i < out.len() {
		out[i] = if i < from.len() { from[i] } else { more[i - from.len()] };
		i += 1;
	}
	out
}

static BUTTONS: [UiRow; 3] = [find(&START, "keyprompts"), find(&p4::ROWS, crate::button_swap::KEY), find(&ls::ROWS, crate::strafe_lock::KEY)];
/// The last section of the Controls tab.
pub(super) const CONTROLS: UiSection = sec(["Buttons and hints", "Boutons et indications", "Tasten und Hinweise", "Botones e indicaciones", "Pulsanti e suggerimenti"], &BUTTONS);

static TIME: [UiRow; 3] = [base::INTRO, base::SKIPCUT, find(&p4::ROWS, p4::KEY_TRAVEL)];
static AWARDS: [UiRow; 2] = [find(&opt_rows_ach::ROWS, opt_rows_ach::KEY), find(&p4::ROWS, rac_engine::achievements::popup::KEY)];
static PLAY: [UiRow; 3] = [find(&START, "p30armour"), find(&p4::ROWS, "supporters"), find(&ls::ROWS, crate::ls_timer::KEY)];
pub(super) static GAME: [UiSection; 4] = [
	sec(["Movies and travel", "Vidéos et voyages", "Videos und Reisen", "Vídeos y viajes", "Filmati e viaggi"], &TIME),
	sec(["Gameplay", "Jeu", "Spielablauf", "Partida", "Partita"], &PLAY),
	sec(opt_rows_ach::S_ACH, &AWARDS),
	sec(["Quit", "Quitter", "Beenden", "Salir", "Esci"], &QUIT),
];

static HELP: [UiRow; 3] = [find(&ls::ROWS, crate::god_mode::KEY), find(&ls::ROWS, crate::ammo_max::KEY), find(&p4::ROWS, p4::KEY_DEBUG)];
pub(super) static CHEATS: [UiSection; 2] = [sec(cheats::S_SKIPS, &cheats::ROWS), sec(cheats::S_HELP, &HELP)];

static PACK_PICTURES: [UiRow; 1] = [find(&START, "p30hudtex")];
/// The last section of the Mods tab.
pub(super) const PACKS: UiSection = sec(["HUD and menus", "HUD et menus", "HUD und Menüs", "HUD y menús", "HUD e menu"], &PACK_PICTURES);

const PC_ONLY: T5 = [
	"Works with the PC picture only (launcher, Picture).",
	"Seulement avec l'image PC (launcher, Image).",
	"Nur mit dem PC-Bild (Launcher, Bild).",
	"Solo con la imagen de PC (launcher, Imagen).",
	"Solo con l'immagine PC (launcher, Immagine).",
];
const VULKAN: T5 = [
	"Ray tracing needs the Vulkan renderer.",
	"Le ray tracing demande le rendu Vulkan.",
	"Raytracing braucht den Vulkan-Renderer.",
	"El trazado de rayos necesita el motor Vulkan.",
	"Il ray tracing richiede il renderer Vulkan.",
];
const MODERN: T5 = [
	"Choose a Modern menu style first.",
	"Choisissez d'abord un style de menu moderne.",
	"Wähle zuerst einen modernen Menüstil.",
	"Elige primero un estilo de menú moderno.",
	"Scegli prima uno stile di menu moderno.",
];
const TEXPACKS: T5 = [
	"Turn on Texture packs first.",
	"Activez d'abord les packs de textures.",
	"Schalte zuerst die Texturpakete ein.",
	"Activa primero los packs de texturas.",
	"Attiva prima i pacchetti di texture.",
];
const MODS: T5 = [
	"Turn on Load mods first.",
	"Activez d'abord le chargement des mods.",
	"Schalte zuerst das Laden der Mods ein.",
	"Activa primero la carga de mods.",
	"Attiva prima il caricamento delle mod.",
];

/// (row, the row that decides, its values from .. to, why).
const RULES: [(&str, &str, i32, i32, T5); 14] = [
	(base::KEY_SHAPE, "menustyle", 4, 4, [
		"Modern 3.0 has its own HUD, always in proportion.",
		"Moderne 3.0 a son propre HUD, toujours bien proportionné.",
		"Modern 3.0 hat ein eigenes HUD, immer unverzerrt.",
		"Moderno 3.0 tiene su propio HUD, siempre proporcionado.",
		"Moderno 3.0 ha un proprio HUD, sempre proporzionato.",
	]),
	("p30hudtex", "texpacks_load", 0, 0, TEXPACKS),
	("p30haze", "fire", 0, 1, [
		"Heat shimmer needs Fire on Medium or High.",
		"L'air vibrant demande Feu sur Moyen ou Élevé.",
		"Hitzeflimmern braucht Feuer auf Mittel oder Hoch.",
		"El aire ondulante necesita Fuego en Media o Alta.",
		"Il tremolio richiede Fuoco su Media o Alta.",
	]),
	("p30rt", "renderer", 1, 1, VULKAN),
	("p30bg", "p30title", 0, 0, [
		"Turn on the modern title screen first.",
		"Activez d'abord l'écran-titre moderne.",
		"Schalte zuerst den modernen Titelbildschirm ein.",
		"Activa primero la pantalla de título moderna.",
		"Attiva prima la schermata del titolo moderna.",
	]),
	("p30bg", "picture", 1, 1, PC_ONLY),
	("p30title", "menustyle", 1, 2, MODERN),
	("p30bg", "menustyle", 1, 2, MODERN),
	("scene_msaa", "upscaler", 0, 0, [
		"Applies only while an upscaler runs.",
		"Seulement avec une mise à l'échelle active.",
		"Gilt nur, solange hochskaliert wird.",
		"Solo se aplica mientras hay escalado.",
		"Vale solo mentre l'upscaling è attivo.",
	]),
	("dlss_preset", "upscaler", 0, 1, [
		"Set the Upscaler to DLSS first.",
		"Réglez d'abord la mise à l'échelle sur DLSS.",
		"Stelle zuerst die Hochskalierung auf DLSS.",
		"Pon primero el escalado en DLSS.",
		"Imposta prima l'upscaling su DLSS.",
	]),
	("rscale", "upscaler", 1, 2, [
		"The Upscaler sets the size now (Upscale quality).",
		"La mise à l'échelle décide de la taille (sa qualité).",
		"Die Hochskalierung bestimmt die Größe (Skalierungsqualität).",
		"El escalado decide el tamaño (Calidad de escalado).",
		"L'upscaling decide la dimensione (Qualità upscaling).",
	]),
	("waves", "water", 1, 1, [
		"Waves need Water on Medium or High.",
		"Les vagues demandent Eau sur Moyen ou Élevé.",
		"Wellen brauchen Wasser auf Mittel oder Hoch.",
		"Las olas necesitan Agua en Media o Alta.",
		"Le onde richiedono Acqua su Media o Alta.",
	]),
	("furstyle", "fur", 0, 0, [
		"Turn on Fur first.",
		"Activez d'abord la fourrure.",
		"Schalte zuerst das Fell ein.",
		"Activa primero el pelo.",
		"Attiva prima il pelo.",
	]),
	("achpopup", "achievements", 0, 0, [
		"Turn on Achievements first.",
		"Activez d'abord les succès.",
		"Schalte zuerst die Erfolge ein.",
		"Activa primero los logros.",
		"Attiva prima gli obiettivi.",
	]),
];

pub(super) fn dead_rules(tabs: &[UiTab]) -> &'static [Dead] {
	let mut rules = Vec::new();
	let mut add = |row, by, min, max, why| rules.push(Dead { row, by, min, max, why });
	for (row, by, min, max, why) in RULES {
		add(row, by, min, max, why);
	}
	for id in [crate::aim_rows::POSITION.id, crate::aim_rows::CROSSHAIR.id] {
		add(id, "camera_mode", 1, 1, [
			"Works with the Smooth or Static camera.",
			"Fonctionne avec la caméra Fluide ou Statique.",
			"Geht mit der Kamera Weich oder Statisch.",
			"Funciona con la cámara Suave o Estática.",
			"Funziona con la telecamera Fluida o Statica.",
		]);
	}
	for r in &crate::weapon_options::ROWS {
		add(r.id, "particles", 0, 0, [
			"Weapon effects need Particles on Low or higher.",
			"Les effets d'armes demandent Particules sur Faible ou plus.",
			"Waffeneffekte brauchen Partikel ab Niedrig.",
			"Los efectos de armas necesitan Partículas en Baja o más.",
			"Gli effetti delle armi richiedono Particelle da Bassa in su.",
		]);
	}
	for r in GRAPHICS[PC_PICTURE].iter().flat_map(|s| s.rows) {
		add(r.id, "picture", 1, 1, PC_ONLY);
	}
	for r in tabs.iter().flat_map(|t| t.sections).flat_map(|s| s.rows) {
		if r.id.starts_with("texpack_") {
			add(r.id, "texpacks_load", 0, 0, TEXPACKS);
		} else if r.id.starts_with("mod_") {
			add(r.id, "mods_load", 0, 0, MODS);
		}
	}
	Box::leak(rules.into_boxed_slice())
}
