//! [PC] R&C3's Options rows (build 16 items 1-6, 14, 15; R&C2's `modern_rows.rs` / `modern_rows_hud.rs` / `modern_menu.rs` way):
//! the row tables package M's Options screen shows (Display: `SCREEN`, `opt_rows_display::PICTURE` / `RENDERER`,
//! `opt_rows_upscale::UPSCALING`; HUD: `HUD`; Game: `GAME` = Skip intro, Start skips cutscenes) and the row values: `value` / `apply` on a `PcOptions`, `get` / `set` on the options
//! in force (options.rs; `set` saves the file). The five-language texts are R&C2's (= R&C1's); the Picture row is R&C3's own.
use rac_engine::pcopts::{PcOptions, FPS_LIST, RS_LIST};
use rac_engine::ui::{Cost, Needs, RowKind, UiRow, LANGS, T5};

pub const fn t(s: &'static str) -> T5 {
	[s; LANGS]
}

pub const NO: &[T5] = &[];

pub const OFF: T5 = ["Off", "Non", "Aus", "No", "No"];
pub const ON: T5 = ["On", "Oui", "Ein", "S\u{ed}", "S\u{ec}"];
pub const CLASSIC: T5 = ["Classic", "Classique", "Klassisch", "Cl\u{e1}sico", "Classico"];

pub const CH: RowKind = RowKind::Choice;
pub const TOG: RowKind = RowKind::Toggle;

#[allow(clippy::too_many_arguments)]
pub const fn row(id: &'static str, kind: RowKind, label: T5, desc: T5, values: &'static [T5], def: i32, cost: Cost, needs: Option<Needs>) -> UiRow {
	UiRow { id, kind, label, desc, values, def, cost, needs, note: None }
}

/// A copy of row `id` of a table, for the page's own order (modern_menu/page.rs). A wrong id does not compile.
pub const fn find(rows: &[UiRow], id: &str) -> UiRow {
	let mut i = 0;
	while i < rows.len() {
		let (a, b) = (rows[i].id.as_bytes(), id.as_bytes());
		let mut k = 0;
		while k < a.len() && k < b.len() && a[k] == b[k] {
			k += 1;
		}
		if k == a.len() && k == b.len() {
			let r = &rows[i];
			return UiRow { id: r.id, kind: r.kind, label: r.label, desc: r.desc, values: r.values, def: r.def, cost: r.cost, needs: r.needs, note: r.note };
		}
		i += 1;
	}
	panic!("no such row in this table")
}

/// `r` with the extra line `note` under its description.
pub const fn with_note(r: UiRow, note: T5) -> UiRow {
	UiRow { note: Some(note), ..r }
}

/// A slider row from `min` to `max` in `step`s with `unit` after the number.
pub const fn slider(min: i32, max: i32, step: i32, unit: &'static str) -> RowKind {
	RowKind::Slider { min, max, step, unit }
}

/// `pcopts::FPS_LIST` order.
pub const FPS_VALUES: &[T5] = &[["Display", "\u{c9}cran", "Anzeige", "Pantalla", "Schermo"], t("30"), t("60"), t("120"), t("144"), OFF];
/// `pcopts::RS_LIST` order.
pub const RS_VALUES: &[T5] = &[t("50%"), t("75%"), t("100%"), t("125%"), t("150%"), t("200%")];
pub const HUD_VALUES: &[T5] = &[["Sharp", "Net", "Scharf", "N\u{ed}tido", "Nitido"], ["Original", "Original", "Original", "Original", "Originale"]];
/// `rac_engine::viewer::aspect_box::ALL` order.
pub const ASPECT_VALUES: &[T5] = &[t("Auto"), t("4:3"), t("16:9"), t("16:10"), t("21:9"), t("32:9")];
/// The Picture row (options.rs `KEY_PICTURE`): PC = no key, PS2 = `picture=ps2`.
pub const PICTURE_VALUES: &[T5] = &[t("PC"), t("PS2")];
const POS_VALUES: &[T5] = &[t("4:3"), ["Corners", "Coins", "Ecken", "Esquinas", "Angoli"]];

/// The HUD position / scale keys (R&C2's hud_layout.rs `KEY_POS` / `KEY_SCALE`; R&C3's hud_layout.rs reads the same keys).
pub const KEY_POS: &str = "hudpos";
pub use rac_engine::hud_boxes::KEY as KEY_SHAPE;
pub const KEY_SCALE: &str = "hudscale";
const SCALE_MIN: i32 = 75;
const SCALE_MAX: i32 = 150;
const SCALE_STEP: i32 = 5;

pub const RESTART_NOTE: T5 = [
	"Applies after a restart",
	"S'applique apr\u{e8}s un red\u{e9}marrage",
	"Gilt nach einem Neustart",
	"Se aplica tras reiniciar",
	"Si applica dopo un riavvio",
];

/// [b16 item 14] The Picture row: the native PC picture (default) or the emulated PS2 picture; read once at the start (native.rs
/// `picture`), F1 still flips it for a look. Frame smoothing works on both.
pub const PICTURE: UiRow = with_note(
	row(
		"picture",
		CH,
		["Picture", "Image", "Bild", "Imagen", "Immagine"],
		[
			"PC draws the game with the PC renderer (sharp at any resolution, PC effects). PS2 shows the original PS2 picture. F1 switches between them for a look.",
			"PC dessine le jeu avec le moteur PC (net \u{e0} toute r\u{e9}solution, effets PC). PS2 montre l'image PS2 d'origine. F1 passe de l'une \u{e0} l'autre.",
			"PC zeichnet das Spiel mit dem PC-Renderer (scharf in jeder Aufl\u{f6}sung, PC-Effekte). PS2 zeigt das Original-PS2-Bild. F1 wechselt zum Vergleich.",
			"PC dibuja el juego con el motor de PC (n\u{ed}tido a cualquier resoluci\u{f3}n, efectos de PC). PS2 muestra la imagen original de PS2. F1 cambia entre ambas.",
			"PC disegna il gioco con il motore PC (nitido a ogni risoluzione, effetti PC). PS2 mostra l'immagine PS2 originale. F1 passa dall'una all'altra.",
		],
		PICTURE_VALUES,
		0,
		Cost::None,
		None,
	),
	RESTART_NOTE,
);

pub const ASPECT: UiRow = row(
	"aspect",
	CH,
	["Aspect ratio", "Format d'image", "Seitenverh\u{e4}ltnis", "Relaci\u{f3}n de aspecto", "Proporzioni"],
	[
		"Auto fills the window. Another shape draws the game in the largest box of that shape, with black bars around it (ReShade is off while they show). 4:3 is the shape of the original PS2 picture.",
		"Auto remplit la fen\u{ea}tre. Un autre format dessine le jeu dans le plus grand cadre de ce format, avec des bandes noires autour (ReShade est d\u{e9}sactiv\u{e9} tant qu'elles sont affich\u{e9}es). 4:3 est le format de l'image PS2 d'origine.",
		"Auto f\u{fc}llt das Fenster. Ein anderes Format zeichnet das Spiel im gr\u{f6}\u{df}ten Rahmen dieser Form, mit schwarzen Balken drumherum (solange sie zu sehen sind, ist ReShade aus). 4:3 ist das Format des Original-PS2-Bilds.",
		"Auto llena la ventana. Otro formato dibuja el juego en el mayor recuadro de esa forma, con barras negras alrededor (ReShade se desactiva mientras se ven). 4:3 es el formato de la imagen original de PS2.",
		"Auto riempie la finestra. Un altro formato disegna il gioco nel riquadro pi\u{f9} grande di quella forma, con bande nere intorno (ReShade \u{e8} disattivato finch\u{e9} sono visibili). 4:3 \u{e8} il formato dell'immagine PS2 originale.",
	],
	ASPECT_VALUES,
	0,
	Cost::None,
	None,
);

pub const RSCALE: UiRow = row(
	"rscale",
	CH,
	["Render scale", "Taille du rendu", "Render-Skalierung", "Escala de render", "Scala di rendering"],
	[
		"Draws the picture at this size of the window, then fits it to the window. Below 100% runs faster, above 100% looks sharper.",
		"Dessine l'image \u{e0} cette taille de la fen\u{ea}tre, puis l'ajuste. Sous 100 %, c'est plus rapide; au-dessus, plus net.",
		"Zeichnet das Bild in dieser Gr\u{f6}\u{df}e des Fensters und passt es dann an. Unter 100 % l\u{e4}uft es schneller, dar\u{fc}ber sch\u{e4}rfer.",
		"Dibuja la imagen a este tama\u{f1}o de la ventana y la ajusta. Por debajo de 100 % va m\u{e1}s r\u{e1}pido, por encima se ve m\u{e1}s n\u{ed}tido.",
		"Disegna l'immagine a questa dimensione della finestra e poi la adatta. Sotto il 100% \u{e8} pi\u{f9} veloce, sopra \u{e8} pi\u{f9} nitida.",
	],
	RS_VALUES,
	2,
	Cost::High,
	None,
);

pub const FPS: UiRow = row(
	"fps",
	CH,
	["FPS limit", "Limite FPS", "FPS-Limit", "L\u{ed}mite de FPS", "Limite FPS"],
	[
		"The most frames a second the game draws. Display matches your monitor, Off removes the limit.",
		"Le maximum d'images par seconde. \u{c9}cran suit votre moniteur, Non retire la limite.",
		"Die meisten Bilder pro Sekunde, die das Spiel zeichnet. Anzeige folgt deinem Monitor, Aus hebt das Limit auf.",
		"El m\u{e1}ximo de fotogramas por segundo. Pantalla sigue tu monitor, No quita el l\u{ed}mite.",
		"Il massimo di fotogrammi al secondo. Schermo segue il monitor, No toglie il limite.",
	],
	FPS_VALUES,
	0,
	Cost::None,
	None,
);

pub const SMOOTHING: UiRow = row(
	"smoothing",
	TOG,
	["Frame smoothing", "Lissage des images", "Bildgl\u{e4}ttung", "Suavizado de im\u{e1}genes", "Fluidit\u{e0} immagini"],
	[
		"Draws in-between frames so motion looks smooth on fast monitors. The game itself still runs at its original speed.",
		"Dessine des images interm\u{e9}diaires pour un mouvement fluide sur les \u{e9}crans rapides. Le jeu garde sa vitesse d'origine.",
		"Zeichnet Zwischenbilder, damit Bewegung auf schnellen Monitoren fl\u{fc}ssig wirkt. Das Spiel l\u{e4}uft weiter mit Originaltempo.",
		"Dibuja fotogramas intermedios para que el movimiento sea fluido en monitores r\u{e1}pidos. El juego sigue a su velocidad original.",
		"Disegna fotogrammi intermedi per un movimento fluido sui monitor veloci. Il gioco gira alla velocit\u{e0} originale.",
	],
	NO,
	1,
	Cost::Low,
	None,
);

/// The Display tab's screen rows (window, picture, size, speed). Brightness / Contrast: `opt_rows_display::PICTURE`; Renderer:
/// `opt_rows_display::RENDERER`; Upscaler / quality / Frame generation: `opt_rows_upscale::UPSCALING`.
pub static SCREEN: [UiRow; 7] = [crate::opt_rows_display::DISPLAYMODE, crate::opt_rows_display::RESOLUTION, PICTURE, ASPECT, RSCALE, FPS, SMOOTHING];

pub const HUD_ROW: UiRow = row(
	"hud",
	CH,
	["HUD", "HUD", "HUD", "HUD", "HUD"],
	[
		"Sharp draws the HUD at your screen resolution. Original keeps the PS2 look.",
		"Net dessine le HUD \u{e0} la r\u{e9}solution de l'\u{e9}cran. Original garde l'aspect PS2.",
		"Scharf zeichnet das HUD in deiner Bildschirmaufl\u{f6}sung. Original beh\u{e4}lt den PS2-Look.",
		"N\u{ed}tido dibuja el HUD a la resoluci\u{f3}n de tu pantalla. Original mantiene el aspecto de PS2.",
		"Nitido disegna l'HUD alla risoluzione dello schermo. Originale mantiene l'aspetto PS2.",
	],
	HUD_VALUES,
	0,
	Cost::None,
	None,
);

/// [b16 W] HUD position / scale act on the sharp HUD only (hud_layout.rs: `pc_frame::push_hud` draws its quads only while
/// `RETAIL_HD_TEX` is up): greyed while the HUD row is Original (value 1).
pub const SHARP_ONLY: Option<Needs> = Some(Needs { row: "hud", min: 0, max: 0 });

pub const HUDPOS: UiRow = row(
	KEY_POS,
	CH,
	["HUD position", "Position du HUD", "HUD-Position", "Posici\u{f3}n del HUD", "Posizione HUD"],
	[
		"Corners puts the parts of the HUD in the corners of the screen. 4:3 keeps them inside the game's old picture field on wide screens.",
		"Coins place les \u{e9}l\u{e9}ments du HUD dans les coins de l'\u{e9}cran. 4:3 les garde dans l'ancien cadre du jeu sur les \u{e9}crans larges.",
		"Ecken setzt die Teile des HUDs in die Ecken des Bildschirms. 4:3 l\u{e4}sst sie auf Breitbild im alten Bildfeld des Spiels.",
		"Esquinas pone las partes del HUD en las esquinas de la pantalla. 4:3 las deja en el campo antiguo del juego en pantallas anchas.",
		"Angoli mette le parti dell'HUD negli angoli dello schermo. 4:3 le lascia nel vecchio campo del gioco sugli schermi larghi.",
	],
	POS_VALUES,
	1,
	Cost::None,
	None, // the old HUD's limits: pc_frame.rs `place_dead`
);

pub const HUDSCALE: UiRow = row(
	KEY_SCALE,
	slider(SCALE_MIN, SCALE_MAX, SCALE_STEP, "%"),
	["HUD scale", "Taille du HUD", "HUD-Skalierung", "Escala del HUD", "Scala HUD"],
	[
		"Size of the HUD. 100% is the original size.",
		"Taille du HUD. 100 % est la taille d'origine.",
		"Gr\u{f6}\u{df}e des HUDs. 100 % ist die Originalgr\u{f6}\u{df}e.",
		"Tama\u{f1}o del HUD. 100 % es el tama\u{f1}o original.",
		"Dimensione dell'HUD. 100% \u{e8} la dimensione originale.",
	],
	NO,
	100,
	Cost::None,
	None, // the old HUD's limits: pc_frame.rs `place_dead`
);

/// The HUD rows (item 6).
pub const HUD_SHAPE: UiRow = row(
	KEY_SHAPE, CH,
	["HUD shape", "Forme du HUD", "HUD-Form", "Forma del HUD", "Forma HUD"],
	[
		"Square keeps the top HUD panels in proportion on widescreen displays. PS2 stretches them to fit.",
		"Carré garde les proportions du haut du HUD sur écran large. PS2 étire les panneaux.",
		"Quadratisch erhält die Proportionen der oberen HUD-Felder im Breitbild. PS2 streckt sie.",
		"Cuadrado conserva las proporciones de los paneles superiores en pantalla ancha. PS2 los estira.",
		"Quadrato mantiene le proporzioni dei pannelli superiori su schermo largo. PS2 li allarga.",
	],
	&[["Square", "Carré", "Quadratisch", "Cuadrado", "Quadrato"], t("PS2")], 0, Cost::None, SHARP_ONLY,
);
pub static HUD: [UiRow; 4] = [HUD_ROW, HUD_SHAPE, HUDPOS, HUDSCALE];

/// [b16 item 11, package Q2 reads them] Skip intro (`intro=play|skip`, default play = retail's logos).
pub const INTRO: UiRow = row(
	"intro",
	TOG,
	["Skip intro", "Passer l'intro", "Intro \u{fc}berspringen", "Saltar la intro", "Salta l'intro"],
	[
		"Skips the logos when the game starts.",
		"Passe les logos au d\u{e9}marrage du jeu.",
		"\u{dc}berspringt beim Spielstart die Logos.",
		"Salta los logotipos al iniciar el juego.",
		"Salta i loghi all'avvio del gioco.",
	],
	NO,
	0,
	Cost::None,
	None,
);

/// [b16 item 11, package Q2 reads it] Start skips cutscenes (`skipcut=on|off`, default on = retail's plain Start skip).
pub const SKIPCUT: UiRow = row(
	"skipcut",
	TOG,
	["Start skips cutscenes", "Start passe les sc\u{e8}nes", "Start \u{fc}berspringt Szenen", "Start salta escenas", "Start salta le scene"],
	[
		"Pressing Start during a cutscene skips it. Off plays every cutscene to the end.",
		"Appuyer sur Start pendant une sc\u{e8}ne la passe. Non les joue toutes jusqu'au bout.",
		"Start w\u{e4}hrend einer Zwischensequenz \u{fc}berspringt sie. Aus spielt jede bis zum Ende.",
		"Pulsar Start durante una escena la salta. No las reproduce todas hasta el final.",
		"Premere Start durante una scena la salta. No le riproduce tutte fino alla fine.",
	],
	NO,
	1,
	Cost::None,
	None,
);

/// The Game tab's rows of this package.
pub static GAME: [UiRow; 2] = [INTRO, SKIPCUT];

/// Every row of this package in the Options screen's order (Display, then HUD); package M picks its tabs from the named tables.
pub fn all() -> impl Iterator<Item = &'static UiRow> {
	SCREEN
		.iter()
		.chain(crate::opt_rows_start::SHOWN.iter())
		.chain(crate::opt_rows_ps2::ROWS.iter())
		.chain(crate::cheats::ROWS.iter())
		.chain(crate::opt_rows_display::PICTURE.iter())
		.chain(crate::opt_rows_display::RENDERER.iter())
		.chain(crate::opt_rows_upscale::UPSCALING.iter())
		.chain(HUD.iter())
		.chain(GAME.iter())
		.chain(crate::opt_rows_light::ROWS.iter()) // [b17] the Graphics rows of packages S, A, W
		.chain(crate::opt_rows_atmo::all())
		.chain(crate::opt_rows_water::all())
		.chain(crate::opt_rows_fx::ROWS.iter()) // [b19 M] Fur, Fur style, Metal, Metal reflections
		.chain(crate::weapon_options::ROWS.iter())
		.chain(crate::opt_rows_fire::ROWS.iter()) // [b19 X] Fire
		.chain(crate::opt_rows_stick::ROWS.iter()) // [b23 P5] Stick dead zone
		.chain(crate::opt_rows_p4::ROWS.iter()) // [b24 P4] Fast travel, Debug mode
		.chain(crate::c4_rows::ROWS.iter()) // [b29 C4]
		.chain(crate::opt_rows_ls::ROWS.iter()) // [b30 LS]
		.chain(crate::opt_rows_ach::ROWS.iter()) // [b25 A]
		.chain(crate::opt_rows_ground::ROWS.iter()) // [b19 S] Snow & sand, Surface detail (Craters: out for now)
}

/// [PC] HUD position: Corners unless `hudpos=4:3` (the old field; no key was 4:3 before 0.6.1).
pub fn hud_corners(o: &PcOptions) -> bool {
	!o.extra_get(KEY_POS).is_some_and(|v| v.trim() == "4:3")
}

/// [PC] HUD scale in percent (`hudscale`, 75..150 in steps of 5; no key or a bad one = 100).
pub fn hud_scale_pct(o: &PcOptions) -> u32 {
	o.extra_get(KEY_SCALE).and_then(|v| v.trim().parse::<i32>().ok()).map_or(100, snap_scale) as u32
}

fn snap_scale(v: i32) -> i32 {
	let v = v.clamp(SCALE_MIN, SCALE_MAX);
	SCALE_MIN + (v - SCALE_MIN + SCALE_STEP / 2) / SCALE_STEP * SCALE_STEP
}

fn pos<T: PartialEq>(list: &[T], v: T) -> i32 {
	list.iter().position(|x| *x == v).unwrap_or(0) as i32
}

/// The value row `id` has in `o` (None = not one of these rows).
pub fn value(o: &PcOptions, id: &str) -> Option<i32> {
	if let Some(v) = crate::opt_rows_start::value(o, id)
		.or_else(|| crate::cheats::value(o, id))
		.or_else(|| crate::opt_rows_ps2::value(o, id))
		.or_else(|| crate::opt_rows_display::value(o, id))
		.or_else(|| crate::opt_rows_upscale::value(id))
		.or_else(|| crate::opt_rows_light::value(o, id)) // [b17] S, A, W rows
		.or_else(|| crate::opt_rows_atmo::value(o, id))
		.or_else(|| crate::opt_rows_water::value(o, id))
		.or_else(|| crate::opt_rows_fx::value(o, id)) // [b19 M]
		.or_else(|| crate::weapon_options::value(o, id))
		.or_else(|| crate::opt_rows_fire::value(o, id)) // [b19 X]
		.or_else(|| crate::opt_rows_stick::value(o, id)) // [b23 P5]
		.or_else(|| crate::opt_rows_p4::value(o, id)) // [b24 P4]
		.or_else(|| crate::c4_rows::value(o, id)) // [b29 C4]
		.or_else(|| crate::opt_rows_ls::value(o, id)) // [b30 LS]
		.or_else(|| crate::opt_rows_ach::value(o, id)) // [b25 A]
		.or_else(|| crate::opt_rows_ground::value(o, id)) // [b19 S]
	{
		return Some(v);
	}
	Some(match id {
		"picture" => !crate::options::picture_pc(o) as i32,
		"aspect" => rac_engine::viewer::aspect_box::current() as i32,
		"rscale" => pos(&RS_LIST.map(|r| r as u32), o.render_scale()),
		"fps" => pos(&FPS_LIST, o.fps_limit()),
		"smoothing" => o.smoothing.unwrap_or(true) as i32,
		"hud" => !o.hud_sharp() as i32,
		KEY_POS => hud_corners(o) as i32,
		KEY_SHAPE => (!rac_engine::hud_boxes::square(o)) as i32,
		KEY_SCALE => hud_scale_pct(o) as i32,
		"intro" => o.intro_skip() as i32,
		"skipcut" => o.skipcut_on() as i32,
		_ => return None,
	})
}

/// Writes row `id` = `v` into `o`; false = not one of these rows.
pub fn apply(o: &mut PcOptions, id: &str, v: i32) -> bool {
	if crate::opt_rows_start::apply(o, id, v)
		|| crate::cheats::apply(o, id, v)
		|| crate::opt_rows_ps2::apply(o, id, v)
		|| crate::opt_rows_display::apply(o, id, v)
		|| crate::opt_rows_upscale::apply(o, id, v)
		|| crate::opt_rows_light::apply(o, id, v) // [b17] S, A, W rows
		|| crate::opt_rows_atmo::apply(o, id, v)
		|| crate::opt_rows_water::apply(o, id, v)
		|| crate::opt_rows_fx::apply(o, id, v) // [b19 M]
		|| crate::weapon_options::apply(o, id, v)
		|| crate::opt_rows_fire::apply(o, id, v) // [b19 X]
		|| crate::opt_rows_stick::apply_row(o, id, v) // [b23 P5]
		|| crate::opt_rows_p4::apply(o, id, v) // [b24 P4]
		|| crate::c4_rows::apply(o, id, v) // [b29 C4]
		|| crate::opt_rows_ls::apply(o, id, v) // [b30 LS]
		|| crate::opt_rows_ach::apply(o, id, v) // [b25 A]
		|| crate::opt_rows_ground::apply(o, id, v) // [b19 S]
	{
		return true;
	}
	match id {
		"picture" => o.extra_set(crate::options::KEY_PICTURE, (v != 0).then(|| "ps2".to_string())),
		"aspect" => {
			rac_engine::viewer::aspect_box::set_from_ui(o, v);
		}
		"rscale" => {
			let r = RS_LIST[v.clamp(0, RS_LIST.len() as i32 - 1) as usize];
			o.extra_set("renderscale", (r != 100).then(|| r.to_string()));
		}
		"fps" => {
			let f = FPS_LIST[v.clamp(0, FPS_LIST.len() as i32 - 1) as usize];
			o.extra_set("fps", match f {
				0 => None,
				u32::MAX => Some("off".to_string()),
				n => Some(n.to_string()),
			});
		}
		"smoothing" => o.smoothing = Some(v != 0),
		"hud" => o.hud = Some(v == 0),
		KEY_POS => o.extra_set(KEY_POS, (v == 0).then(|| "4:3".to_string())),
		KEY_SHAPE => o.extra_set(KEY_SHAPE, (v != 0).then(|| "ps2".to_string())),
		KEY_SCALE => {
			let p = snap_scale(v);
			o.extra_set(KEY_SCALE, (p != 100).then(|| p.to_string()));
		}
		"intro" => o.intro = Some(v != 0),
		"skipcut" => o.skipcut = Some(v != 0),
		_ => return false,
	}
	true
}

/// The row's value in force (options.rs `get`).
pub fn get(id: &str) -> Option<i32> {
	value(&crate::options::get(), id)
}

/// Sets row `id` = `v`: saved and in force from the next frame (nothing written when unchanged). False = not one of these rows.
pub fn set(id: &str, v: i32) -> bool {
	if !all().any(|r| r.id == id) {
		return false;
	}
	if get(id) == Some(v) {
		return true;
	}
	if let Err(e) = crate::options::change(|o| {
		apply(o, id, v);
	}) {
		eprintln!("rac3: PC options: cannot save {id}: {e}");
	}
	true
}

#[cfg(test)]
#[path = "opt_rows_tests.rs"]
mod tests;
