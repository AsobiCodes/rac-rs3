//! [PC] [b16 M2] R&C3's PC Options page (the engine's `ui::menu_host` page): `Pack::ui` = `PACK`. Tabs Display / Graphics (the
//! rows of opt_rows*.rs, package O), Controls (pc_controls.rs `sections`: the key and button bindings, the mouse rows, Button
//! glyphs), Game (Quit to Desktop) and [b17] Mods (texture packs, opt_rows_mods.rs); the Graphics tab has the presets. Every row is a pc_options.txt key; `get` / `set` forward to the
//! module that owns the row. Opened from the retail pause Options page (modern_open.rs).
use rac_engine::ui::{Cost, NeedsRule, RowKind, UiChrome, UiMenu, UiPack, UiPresetDef, UiRow, UiSection, UiTab, T5};

pub(crate) mod native;
mod page;
mod launcher_only;
const OFF: T5 = ["Off", "Non", "Aus", "No", "No"];
use crate::opt_rows::ON;

/// The Game tab's Quit to Desktop row: a Bind-kind row, so Enter / click / Right report value 1 (no value of its own).
pub const QUIT_ID: &str = "quit_desktop";
static QUIT: [UiRow; 1] = [UiRow {
	id: QUIT_ID,
	kind: RowKind::Bind,
	label: ["Quit to Desktop", "Quitter vers le bureau", "Zum Desktop beenden", "Salir al escritorio", "Esci al desktop"],
	desc: [
		"Closes the game. Progress since your last save is lost.",
		"Ferme le jeu. La progression depuis la derni\u{e8}re sauvegarde est perdue.",
		"Beendet das Spiel. Fortschritt seit dem letzten Speichern geht verloren.",
		"Cierra el juego. Se pierde el progreso desde la \u{fa}ltima partida guardada.",
		"Chiude il gioco. I progressi dall'ultimo salvataggio vanno persi.",
	],
	values: &[],
	def: 0,
	cost: Cost::None,
	needs: None,
	note: None,
}];

/// The Preset row, first on the Graphics tab. What stands on which tab: modern_menu/page.rs.
static QUALITY: [UiRow; 1] = [UiRow {
	id: "preset",
	kind: RowKind::Preset,
	label: ["Preset", "Pr\u{e9}r\u{e9}glage", "Voreinstellung", "Preajuste", "Preset"],
	desc: [
		"Low, Medium and High set every graphics option at once, those of the launcher too; High is the best of everything. Change a row and the preset shows Custom.",
		"Faible, Moyen et \u{c9}lev\u{e9} r\u{e8}glent toutes les options graphiques, celles du launcher aussi ; \u{c9}lev\u{e9} = le meilleur partout. Changez une ligne et le pr\u{e9}r\u{e9}glage devient Personnalis\u{e9}.",
		"Niedrig, Mittel und Hoch stellen alle Grafikoptionen auf einmal ein, auch die im Launcher; Hoch ist \u{fc}berall das Beste. \u{c4}nderst du eine Zeile, zeigt die Voreinstellung Eigene.",
		"Baja, Media y Alta ajustan todas las opciones gr\u{e1}ficas, tambi\u{e9}n las del launcher; Alta es lo mejor en todo. Si cambias una fila, el preajuste pasa a Personal.",
		"Bassa, Media e Alta impostano tutte le opzioni grafiche, anche quelle del launcher; Alta \u{e8} il massimo ovunque. Se cambi una riga, il preset diventa Personale.",
	],
	values: &[],
	def: 0,
	cost: Cost::None,
	needs: None,
	note: Some([
		"Light quality and the full sky change after a restart",
		"La qualit\u{e9} de la lumi\u{e8}re et le ciel complet changent apr\u{e8}s un red\u{e9}marrage",
		"Lichtqualit\u{e4}t und der volle Himmel \u{e4}ndern sich nach einem Neustart",
		"La calidad de la luz y el cielo completo cambian tras reiniciar",
		"La qualit\u{e0} della luce e il cielo completo cambiano dopo un riavvio",
	]),
}];
// All Graphics choices, including the upscaler and its restart choices. Not the Renderer (Display tab): who went to DirectX 12 because Vulkan
// does not run well there must not be sent back by a preset. Native AA is the sharpest input.
// The menu resolves the requested upscaler and frame multiplier against this card.
const LOW: [(&str, i32); 20] = [("lighting", 0), ("ao", 1), ("gi", 0), ("fog", 0), ("particles", 1), ("vegetation", 1), ("sunrays", 1), ("clouds", 0), ("draw", 0), ("water", 1), ("waves", 0), ("lavalook", 0), crate::opt_rows_fx::PRESET_LOW[0], crate::opt_rows_fx::PRESET_LOW[1], crate::opt_rows_fire::PRESET_LOW, ("smoke", 0), crate::opt_rows_ground::PRESET_LOW[0], ("upscaler", 0), ("upscale_q", 3), ("framegen", 0)];
const MEDIUM: [(&str, i32); 20] = [("lighting", 1), ("ao", 2), ("gi", 1), ("fog", 1), ("particles", 2), ("vegetation", 2), ("sunrays", 2), ("clouds", 1), ("draw", 1), ("water", 2), ("waves", 1), ("lavalook", 1), crate::opt_rows_fx::PRESET_MEDIUM[0], crate::opt_rows_fx::PRESET_MEDIUM[1], crate::opt_rows_fire::PRESET_MEDIUM, ("smoke", 2), crate::opt_rows_ground::PRESET_MEDIUM[0], ("upscaler", 2), ("upscale_q", 1), ("framegen", 0)];
const HIGH: [(&str, i32); 20] = [("lighting", 1), ("ao", 3), ("gi", 3), ("fog", 3), ("particles", 3), ("vegetation", 2), ("sunrays", 3), ("clouds", 3), ("draw", 2), ("water", 3), ("waves", 1), ("lavalook", 1), crate::opt_rows_fx::PRESET_HIGH[0], crate::opt_rows_fx::PRESET_HIGH[1], crate::opt_rows_fire::PRESET_HIGH, ("smoke", 3), crate::opt_rows_ground::PRESET_HIGH[0], ("upscaler", 2), ("upscale_q", 0), ("framegen", 4)];
static PRESETS: [UiPresetDef; 3] = [
	UiPresetDef { name: crate::opt_rows_light::LOW, sets: &page::whole(crate::weapon_options::preset(LOW, 0), 0) },
	UiPresetDef { name: crate::opt_rows_light::MEDIUM, sets: &page::whole(crate::weapon_options::preset(MEDIUM, 1), 1) },
	UiPresetDef { name: crate::opt_rows_light::HIGH, sets: &page::whole(crate::weapon_options::preset(HIGH, 1), 2) },
];

/// The rows that need another row (engine `validate`: every `needs` has its texts here).
static NEEDS: [NeedsRule; 7] = [
	rac_engine::input::kbm::page_ui::NEEDS_TAB, // [b159 CONTROLS2] the page of the Controls tab
	crate::weapon_options::NEEDS,
	crate::aim_rows::NEEDS_LOCKON,
	NeedsRule {
		row: "lighting",
		set_to: 1,
		for_row: "",
		fix: None,
		banner: ["Most effects need Enhanced lighting", "La plupart des effets demandent l'\u{e9}clairage am\u{e9}lior\u{e9}", "Die meisten Effekte brauchen verbesserte Beleuchtung", "La mayor\u{ed}a de los efectos necesitan iluminaci\u{f3}n mejorada", "Quasi tutti gli effetti richiedono l'illuminazione migliorata"],
		detail: ["This only shows with Lighting set to Enhanced. Lighting is {} now.", "Visible seulement avec l'\u{e9}clairage am\u{e9}lior\u{e9}. L'\u{e9}clairage est {} pour l'instant.", "Das ist nur mit verbesserter Beleuchtung zu sehen. Die Beleuchtung steht auf {}.", "Solo se ve con la iluminaci\u{f3}n mejorada. Ahora est\u{e1} en {}.", "Si vede solo con l'illuminazione migliorata. Ora \u{e8} {}."],
		button: ["Switch Lighting to Enhanced", "Passer \u{e0} l'\u{e9}clairage am\u{e9}lior\u{e9}", "Auf verbesserte Beleuchtung umstellen", "Cambiar a iluminaci\u{f3}n mejorada", "Passa all'illuminazione migliorata"],
	},
	NeedsRule {
		row: "water",
		set_to: 3,
		for_row: "",
		fix: None,
		banner: [""; 5],
		detail: ["Applies while Water is not Classic. Water is {} now.", "S'applique quand l'eau n'est pas sur Classique. Elle est sur {} pour l'instant.", "Gilt, solange Wasser nicht auf Klassisch steht. Wasser steht auf {}.", "Se aplica con el agua distinta de Cl\u{e1}sico. Ahora est\u{e1} en {}.", "Vale con l'acqua diversa da Classico. Ora \u{e8} su {}."],
		button: ["Switch Water to High", "Passer l'eau sur \u{c9}lev\u{e9}", "Wasser auf Hoch stellen", "Poner el agua en Alta", "Imposta l'acqua su Alta"],
	},
	NeedsRule {
		row: "hud",
		set_to: 0,
		for_row: "",
		fix: None,
		banner: [""; 5],
		detail: ["Applies to the Sharp HUD only. HUD is {} now.", "S'applique au HUD net seulement. Le HUD est sur {} pour l'instant.", "Gilt nur f\u{fc}r das scharfe HUD. Das HUD steht auf {}.", "Solo se aplica al HUD n\u{ed}tido. Ahora est\u{e1} en {}.", "Vale solo per l'HUD nitido. Ora \u{e8} su {}."],
		button: ["Switch the HUD to Sharp", "Passer le HUD sur Net", "HUD auf Scharf stellen", "Poner el HUD en N\u{ed}tido", "Imposta l'HUD su Nitido"],
	},
	crate::opt_rows_upscale::NEEDS_UPSCALER,
];
const T_DISPLAY: T5 = ["Display", "Affichage", "Anzeige", "Pantalla", "Schermo"];
const T_GRAPHICS: T5 = ["Graphics", "Graphismes", "Grafik", "Gr\u{e1}ficos", "Grafica"];
const T_CAMERA: T5 = ["Camera", "Cam\u{e9}ra", "Kamera", "C\u{e1}mara", "Telecamera"];
const T_CONTROLS: T5 = ["Controls", "Commandes", "Steuerung", "Controles", "Comandi"];
const T_GAME: T5 = ["Game", "Jeu", "Spiel", "Juego", "Gioco"];

const CHROME: UiChrome = UiChrome {
	title: ["Paused - PC Options", "Pause - Options PC", "Pause - PC-Optionen", "Pausa - Opciones de PC", "Pausa - Opzioni PC"],
	title_front: ["PC Options", "Options PC", "PC-Optionen", "Opciones de PC", "Opzioni PC"],
	autosave: ["Saved automatically", "Enregistr\u{e9} automatiquement", "Automatisch gespeichert", "Se guarda solo", "Salvataggio automatico"],
	now: ["Now", "Actuel", "Jetzt", "Ahora", "Ora"],
	default: ["Default", "Par d\u{e9}faut", "Standard", "Original", "Predefinito"],
	speed_impact: ["Speed impact", "Impact sur la vitesse", "Leistungsbedarf", "Impacto en velocidad", "Impatto sulla velocit\u{e0}"],
	cost_names: [["Low", "Faible", "Gering", "Bajo", "Basso"], ["Medium", "Moyen", "Mittel", "Medio", "Medio"], ["High", "\u{c9}lev\u{e9}", "Hoch", "Alto", "Alto"]],
	peek_note: ["Look at the game behind", "Regarder le jeu derri\u{e8}re", "Das Spiel dahinter ansehen", "Mirar el juego de fondo", "Guarda il gioco dietro"],
	view_game: ["View game", "Voir le jeu", "Spiel ansehen", "Ver juego", "Vedi gioco"],
	back_to_menu: ["Back to the menu", "Retour au menu", "Zur\u{fc}ck zum Men\u{fc}", "Volver al men\u{fa}", "Torna al menu"],
	change: ["Change", "Modifier", "\u{c4}ndern", "Cambiar", "Cambia"],
	back: ["Back", "Retour", "Zur\u{fc}ck", "Atr\u{e1}s", "Indietro"],
	reset: ["Reset to default", "Valeur par d\u{e9}faut", "Zur\u{fc}cksetzen", "Restablecer", "Ripristina"],
	switch_tab: ["Switch tab", "Changer d'onglet", "Tab wechseln", "Cambiar pesta\u{f1}a", "Cambia scheda"],
	off_on: [OFF, ON],
	custom: ["Custom", "Personnalis\u{e9}", "Eigene", "Personal", "Personale"],
};

/// The seven tabs (the Controls sections are built once by pc_controls.rs; [b17 X] the Mods tab from the mods folder as it is when
/// the table is built, opt_rows_mods.rs).
fn tabs() -> (&'static [UiTab], &'static [UiSection]) {
	let (camera, mut controls) = split_camera(crate::pc_controls::sections());
	controls.insert(controls.len().saturating_sub(1), page::CONTROLS); // above Reset
	let camera: &'static [UiSection] = Box::leak(camera.into_boxed_slice());
	let controls: &'static [UiSection] = Box::leak(controls.into_boxed_slice());
	launcher_only::split(
		vec![
			UiTab { id: "display", name: T_DISPLAY, sections: &page::DISPLAY },
			UiTab { id: "graphics", name: T_GRAPHICS, sections: &page::GRAPHICS },
			UiTab { id: "camera", name: T_CAMERA, sections: camera }, // [b20 U] R&C1 / R&C2's Camera tab
			UiTab { id: "controls", name: T_CONTROLS, sections: controls },
			UiTab { id: "game", name: T_GAME, sections: &page::GAME },
			UiTab { id: "cheats", name: crate::cheats::T_CHEATS, sections: &page::CHEATS },
			UiTab { id: "mods", name: crate::opt_rows_mods::T_MODS, sections: Box::leak(vec![crate::opt_rows_mods::section(), page::PACKS].into_boxed_slice()) },
		],
	)
}

/// [b20 U] The Camera tab's sections taken out of the Controls sections (pc_controls.rs `sections`, package K): the Mouse section
/// (pc_mouse.rs `ROWS`, package C's camera rows) goes to the Camera tab, the rest stays on Controls. SLOT for package C: a camera
/// section of its own is pushed at the SLOT line (or goes into pc_mouse.rs `ROWS`); a section listed here must not stay in pc_controls.
pub fn split_camera(all: Vec<UiSection>) -> (Vec<UiSection>, Vec<UiSection>) {
	let is_cam = |s: &UiSection| std::ptr::eq(s.rows.as_ptr(), crate::pc_mouse::ROWS.as_ptr());
	let (mut cam, rest): (Vec<UiSection>, Vec<UiSection>) = all.into_iter().partition(is_cam);
	cam.insert(0, crate::opt_rows_cam_mode::section()); // [b21 S] Camera: Smooth / Classic
	cam.push(crate::opt_rows_camera::section()); // [b20 C] Mouse camera response
	cam.push(crate::c4_rows::section()); // [b29 C4] wheel zoom, strafe aim, first-person toggle
	(cam, rest)
}

fn save_rows(changes: &[rac_engine::ui::model::Change]) -> bool {
	if !changes.iter().all(|c| crate::opt_rows::all().any(|r| r.id == c.id)) { return false; }
	if let Err(e) = crate::options::change(|o| {
		for c in changes { crate::opt_rows::apply(o, c.id, c.value); }
	}) {
		eprintln!("rac3: cannot save PC options {e}");
	}
	true
}

pub fn menu() -> &'static UiMenu {
	// [b17 X] rebuilt (every 2 s at most) when the mods folder changed, so the Mods tab lists the packs in it
	rac_engine::ui::live::probe_running("picture", crate::pc_frame::running_picture);
    rac_engine::ui::live::probe_running("p30tier",native::running);
    crate::memory_note::label();
    rac_engine::ui::live::set_dim("p30tier",native::running().is_none());
	for (id, name) in [("menustyle", "RAC3_MENU_STYLE"), ("picture", "RAC3_PICTURE"),
		("upscaler", "RAC_UPSCALE"), ("upscale_q", "RAC_UPSCALE"), ("dlss_preset", "RAC_DLSS_PRESET")] {
		rac_engine::ui::live::set_dim(id, std::env::var(name).is_ok());
	}
	if let Ok(wfx) = std::env::var("RAC_WFX") {
		for r in &crate::weapon_options::ROWS[1..] {
			rac_engine::ui::live::set_dim(r.id, wfx.trim() == "0");
		}
		rac_engine::ui::live::set_dim("weaponfx", true);
	}
	if std::env::var_os("RAC_P30_FAMILY").is_none() {
		for r in &crate::opt_rows_start::SHOWN {
			if r.id.starts_with("p30") { rac_engine::ui::live::set_dim(r.id, true); }
		}
	}
	rac_engine::ui::live::SHOW_DISABLED.store(true, std::sync::atomic::Ordering::Relaxed);
    let _ = rac_engine::ui::live::BATCH.set(save_rows);
	// A new player's file says `auto` for these two and nothing about frame generation (install_start.rs `FIRST`).
	let _ = rac_engine::ui::live::START.set(crate::opt_rows_ps2::start_value);
	let _ = rac_engine::ui::live::UNTOUCHED.set(|id| rac_engine::viewer::upscale_choice::is_auto(id) || id == rac_engine::viewer::fgen_choice::KEY && rac_engine::viewer::fgen_choice::never_chosen());
	crate::opt_rows_mods::live_menu(|| {
		let (tabs, unlisted) = tabs();
		Box::leak(Box::new(UiMenu { tabs, presets: native::presets(), preset_reset: 2, preset_also: &[], unlisted, needs: &NEEDS,
			dead: page::dead_rules(tabs), notices: &[], chrome: CHROME }))
	})
}

/// The row's value in force (None = no such row).
pub fn get(id: &str) -> Option<i32> {
	if let Some(v) = crate::opt_rows_mods::get_row(id) {
		return Some(v); // [b17 X] the Mods tab
	}
	if id.starts_with("bind_") || id.starts_with("kopt_") {
		return crate::pc_controls::value(id);
	}
	if id == QUIT_ID {
		quit_tick(std::time::Instant::now());
		return Some(0);
	}
	crate::pc_mouse::value(id).or_else(|| crate::pc_prompts::value(id)).or_else(|| crate::modern2_style::get(id)).or_else(|| crate::opt_rows::get(id))
}

/// Sets a row (saved by the owning module). The Quit row acts on value 1 only (Enter / click / Right; Left 2 and Reset 3 do nothing),
/// and only on the second press within `QUIT_ARM` (the first shows "Press again to quit" on the row).
pub fn set(id: &str, v: i32) {
	if crate::opt_rows_mods::set_row(id, v) || crate::pc_controls::act(id, v) {
		return;
	}
	if id == QUIT_ID {
		if v == 1 {
			crate::qm_ask::open(); // [b31 QM] a Yes / No box first (default No), not the second press
		}
		return;
	}
	if !(crate::pc_mouse::set(id, v) || crate::pc_prompts::set(id, v) || crate::modern2_style::set(id, v) || crate::opt_rows::set(id, v)) {
		eprintln!("rac3: PC options: no row {id}");
	}
}

/// [b17 F, RV16 C M1] How long the armed Quit row waits for its second press. Right on the row fires the same value as Enter, so a
/// player stepping values (or a drifting stick) quit at once in build 16.
pub const QUIT_ARM: std::time::Duration = std::time::Duration::from_secs(3);
const QUIT_AGAIN: T5 = ["Press again to quit", "Appuyez encore pour quitter", "Zum Beenden erneut dr\u{fc}cken", "Pulsa otra vez para salir", "Premi di nuovo per uscire"];
/// When the Quit row was armed (None: not armed).
static ARMED: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// The armed state after a press at `now`: (quit now, armed from). A press within QUIT_ARM of the arming quits; else it arms.
pub fn quit_step(armed: Option<std::time::Instant>, now: std::time::Instant) -> (bool, Option<std::time::Instant>) {
	match armed {
		Some(t) if now.saturating_duration_since(t) < QUIT_ARM => (true, None),
		_ => (false, Some(now)),
	}
}

/// A Quit row press: true = quit now; else the row is armed and shows QUIT_AGAIN.
#[allow(dead_code)] // [b31 QM] the Yes / No box (qm_ask.rs) replaced the second press; kept for the tests
fn quit_press(now: std::time::Instant) -> bool {
	let mut a = ARMED.lock().unwrap_or_else(|e| e.into_inner());
	let (quit, next) = quit_step(*a, now);
	*a = next;
	if next.is_some() {
		rac_engine::ui::live::set(QUIT_ID, 0, QUIT_AGAIN[lang().min(4)].to_string());
	}
	quit
}

/// Every read of the row (the page asks each frame it shows it): an arming older than QUIT_ARM is dropped with its text. No
/// allocation while nothing is armed.
fn quit_tick(now: std::time::Instant) {
	let mut a = ARMED.lock().unwrap_or_else(|e| e.into_inner());
	if a.is_some_and(|t| now.saturating_duration_since(t) >= QUIT_ARM) {
		*a = None;
		rac_engine::ui::live::clear(QUIT_ID, 0);
	}
}

/// The clean way out (quit.rs: the window waits for a card save in flight). No `menu_host::close` here: `set` runs inside the
/// page's own input handling.
#[allow(dead_code)]
fn quit_to_desktop() {
	crate::quit::to_desktop();
}

/// The game's language for the page (l10n.rs: the retail language byte, 0 English .. 4 Italian).
fn lang() -> usize {
	crate::l10n::lang()
}

/// The Button glyphs row (pc_prompts.rs): 0 PlayStation, 1 Letters, 2 Letters (Switch).
fn glyphs() -> u8 {
	crate::pc_prompts::style()
}

/// `Pack::ui` for R&C3 (pack_bind.rs: `ui: Some(&crate::modern_menu::PACK)`).
pub static PACK: UiPack = UiPack { menu, get, set, lang, glyphs };

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn seven_tabs_with_rows() {
		let m = menu();
		let ids: Vec<&str> = m.tabs.iter().map(|t| t.id).collect();
		assert_eq!(ids, ["display", "graphics", "camera", "controls", "game", "cheats", "mods"]);
		for t in m.tabs {
			assert!(t.sections.iter().any(|s| !s.rows.is_empty()), "tab {} has no rows", t.id);
		}
	}

	#[test]
	fn the_mouse_rows_are_on_the_camera_tab_only() {
		let m = menu();
		let tab = |id: &str| m.tabs.iter().find(|t| t.id == id).unwrap();
		let has = |t: &UiTab, row: &str| t.sections.iter().any(|s| s.rows.iter().any(|r| r.id == row));
		let mouse = crate::pc_mouse::ROWS[0].id;
		assert!(has(tab("camera"), mouse) && !has(tab("controls"), mouse));
		assert!(has(tab("display"), crate::modern2_style::ID), "Menu style on the Display tab");
	}

	/// [b20 U] Every Graphics-kind row module's rows are on a tab (R3-10: "where are all the graphical settings").
	#[test]
	fn every_option_row_is_on_a_tab() {
		// The native renderer does not ask these (page.rs).
		const GONE: [&str; 5] = ["shadows", crate::opt_rows_light::KEY_WORLD, "texfilter", "surfdetail", "culling"];
		let shown: std::collections::HashSet<&str> = menu().rows().map(|(_, _, r)| r.id).collect();
		let tables: [&[UiRow]; 14] = [
			&crate::opt_rows_start::SHOWN,
			&crate::cheats::ROWS,
			&crate::opt_rows::SCREEN,
			&crate::opt_rows::HUD,
			&crate::opt_rows::GAME,
			&crate::opt_rows_display::PICTURE,
			&crate::opt_rows_display::RENDERER,
			&crate::opt_rows_upscale::UPSCALING,
			&crate::opt_rows_light::ROWS,
			&crate::opt_rows_atmo::EFFECTS,
			&crate::opt_rows_atmo::WORLD,
			&crate::opt_rows_water::ROWS,
			&crate::opt_rows_fx::SHOWN,
			&crate::opt_rows_ground::ROWS,
		];
		for t in tables {
			for r in t {
				assert!(shown.contains(r.id) != GONE.contains(&r.id), "row {} is on no tab", r.id);
			}
		}
	}

	#[test]
	fn row_ids_unique() {
		let mut seen = std::collections::HashSet::new();
		for (_, _, r) in menu().rows() {
			assert!(seen.insert(r.id), "row id {} twice", r.id);
		}
	}

	#[test]
	fn quit_row_has_value_zero_and_ignores_left_and_reset() {
		assert_eq!(get(QUIT_ID), Some(0));
		set(QUIT_ID, 2);
		set(QUIT_ID, 3);
	}

	/// [b17 F, RV16 C M1] One press arms, a second within 3 s quits, a late second press arms again.
	#[test]
	fn quit_needs_a_second_press_within_the_arm_time() {
		let t = std::time::Instant::now();
		let (q, a) = quit_step(None, t);
		assert!(!q && a == Some(t), "first press: armed, no quit");
		assert_eq!(quit_step(a, t + std::time::Duration::from_millis(500)), (true, None));
		let late = t + QUIT_ARM;
		assert_eq!(quit_step(a, late), (false, Some(late)), "too late: armed again");
	}

	/// [b17] The engine's table check: unique ids, defaults in range, presets / needs rules naming real rows.
	#[test]
	fn the_table_validates() {
		let bad = menu().validate();
		assert!(bad.is_empty(), "{bad:#?}");
	}

	/// [b17] "preset high means everything on high": every Graphics row is in every preset, High = its top value.
	#[test]
	fn presets_cover_every_graphics_row() {
		let m = menu();
		let tab = m.tabs.iter().position(|t| t.id == "graphics").unwrap();
		for (t, _, r) in m.rows() {
			if t != tab || r.kind == RowKind::Preset {
				continue;
			}
			let top = match r.kind {
				RowKind::Choice if r.id == "upscale_q" => 0,
				RowKind::Choice if matches!(r.id, "p30pages" | "dlss_preset") => 0, // Auto = the best that fits
				RowKind::Choice if r.id == "rscale" => 2,                           // the upscaler sets the size
				RowKind::Choice => r.values.len() as i32 - 1,
				RowKind::Toggle => 1,
				RowKind::Slider { max, .. } => max,
				_ => panic!("row {} has a kind the presets do not know", r.id),
			};
			for (n, p) in m.presets.iter().enumerate() {
				let v = p.sets.iter().find(|(id, _)| *id == r.id).unwrap_or_else(|| panic!("row {} is missing from preset {n}", r.id)).1;
				assert!(if r.kind == RowKind::Choice { (0..r.values.len() as i32).contains(&v) } else { (0..=top).contains(&v) }, "row {} preset {n} value {v}", r.id);
			}
			assert_eq!(m.presets[2].sets.iter().find(|(id, _)| *id == r.id).unwrap().1, top, "row {}: High must be its highest value", r.id);
		}
	}

	/// [b17] Each preset written through the rows gives the verdict it promises (Low = Classic lighting, High = every effect on).
	#[test]
	fn presets_reach_the_verdict() {
		let mut o = rac_engine::pcopts::PcOptions::parse("");
		for (id, v) in HIGH {
			assert!(crate::opt_rows::apply(&mut o, id, v), "{id}");
		}
		let g = crate::options::verdict(&o);
		assert!(g.lighting == 1 && g.ao && g.gi_q == 3 && g.fog_q == 3 && g.sun_rays, "{g:?}");
		for (id, v) in LOW {
			assert!(crate::opt_rows::apply(&mut o, id, v), "{id}");
		}
		let g = crate::options::verdict(&o);
		assert!(g.lighting == 0 && !g.ao && g.gi_q == 0 && g.fog_q == 0, "{g:?}");
	}

	/// [b17 S] A fresh file: Lighting Enhanced with AO / shadows on (world shadows need it).
	#[test]
	fn a_fresh_file_is_enhanced() {
		let g = crate::options::verdict(&rac_engine::pcopts::PcOptions::parse(""));
		assert!(g.lighting == 1 && g.ao && g.shadows, "{g:?}");
	}
}
