//! [PC] The rows that are read once at the start of the program (install_start.rs `plan` turns the p30* keys into switches; keyprompts,
//! scene_msaa and dlss_preset have readers of their own). Each stands on the tab where it belongs (modern_menu/page.rs), with its restart
//! line. `HIDDEN`: keys that still work from the file but have no row on the page any more (the old look, builders' switches, dead ones).
use crate::opt_rows::{row, t, CH, NO, RESTART_NOTE, TOG};
use crate::opt_rows_light::{HIGH, LIGHT, LOW, MEDIUM};
use rac_engine::pcopts::PcOptions;
use rac_engine::ui::{Cost, Needs, UiRow, T5};

const AUTO: T5 = t("Auto");

const fn start(id: &'static str, label: T5, desc: T5, def: i32, values: &'static [T5], cost: Cost, needs: Option<Needs>) -> UiRow {
	let kind = if values.is_empty() { TOG } else { CH };
	UiRow { note: Some(RESTART_NOTE), ..row(id, kind, label, desc, values, def, cost, needs) }
}

/// A key without a row.
const fn key(id: &'static str, def: i32, values: &'static [T5]) -> UiRow {
	start(id, t(id), t(""), def, values, Cost::None, None)
}

pub static SHOWN: [UiRow; 16] = [
	start(
		"p30tier",
		["Light quality", "Qualité de la lumière", "Lichtqualität", "Calidad de la luz", "Qualità della luce"],
		[
			"How finely light, shadows and reflections are worked out. Lower levels trace fewer shadows and reflections and run faster. The Preset sets this too.",
			"Finesse du calcul de la lumière, des ombres et des reflets. Plus bas : moins d'ombres et de reflets calculés, plus rapide. Le préréglage la règle aussi.",
			"Wie fein Licht, Schatten und Spiegelungen berechnet werden. Niedriger: weniger Schatten und Spiegelungen, dafür schneller. Die Voreinstellung stellt es mit ein.",
			"Con qué detalle se calculan la luz, las sombras y los reflejos. Más bajo: menos sombras y reflejos, más rápido. El preajuste también la cambia.",
			"Con quanta finezza si calcolano luce, ombre e riflessi. Più basso: meno ombre e riflessi, più veloce. La cambia anche il preset.",
		],
		2, &[LOW, MEDIUM, HIGH], Cost::High, LIGHT,
	),
	start(
		"p30rt",
		["Ray tracing", "Ray tracing", "Raytracing", "Trazado de rayos", "Ray tracing"],
		[
			"True shadows and reflections worked out by the ray tracing part of the graphics card. Needs Vulkan and a card that can do it.",
			"Vraies ombres et vrais reflets calculés par la partie ray tracing de la carte graphique. Demande Vulkan et une carte compatible.",
			"Echte Schatten und Spiegelungen, berechnet vom Raytracing-Teil der Grafikkarte. Braucht Vulkan und eine passende Karte.",
			"Sombras y reflejos reales calculados por la parte de trazado de rayos de la tarjeta gráfica. Necesita Vulkan y una tarjeta compatible.",
			"Ombre e riflessi reali calcolati dalla parte ray tracing della scheda grafica. Richiede Vulkan e una scheda compatibile.",
		],
		1, NO, Cost::High, LIGHT,
	),
	UiRow {
		note: Some([
			"Applies when the next planet loads",
			"S'applique au chargement de la prochaine planète",
			"Gilt, sobald der nächste Planet lädt",
			"Se aplica al cargar el siguiente planeta",
			"Si applica al caricamento del prossimo pianeta",
		]),
		..start(
			"p30pages",
			["Scenery texture size", "Taille des textures du décor", "Texturgröße der Umgebung", "Tamaño de texturas del escenario", "Dimensione texture dello scenario"],
			[
				"Auto takes the largest size that fits the free memory of your graphics card. Smaller sizes only soften surfaces seen from close by.",
				"Auto prend la plus grande taille qui tient dans la mémoire libre de la carte graphique. Plus petit : seules les surfaces proches sont plus floues.",
				"Auto nimmt die größte Größe, die in den freien Speicher der Grafikkarte passt. Kleinere Größen machen nur nahe Flächen weicher.",
				"Auto usa el mayor tamaño que cabe en la memoria libre de la tarjeta gráfica. Los tamaños menores solo suavizan las superficies cercanas.",
				"Auto usa la dimensione più grande che entra nella memoria libera della scheda grafica. Quelle minori ammorbidiscono solo le superfici vicine.",
			],
			0, &[AUTO, HIGH, MEDIUM, LOW], Cost::Low, None,
		)
	},
	start(
		"p30stars",
		["Animated stars", "Étoiles animées", "Animierte Sterne", "Estrellas animadas", "Stelle animate"],
		[
			"Draws an extra star field in the skies that suit it.",
			"Dessine un champ d'étoiles en plus dans les ciels qui s'y prêtent.",
			"Zeichnet in passenden Himmeln ein zusätzliches Sternenfeld.",
			"Dibuja un campo de estrellas extra en los cielos adecuados.",
			"Disegna un campo di stelle in più nei cieli adatti.",
		],
		1, NO, Cost::Low, None,
	),
	start(
		"p30haze",
		["Heat shimmer", "Air chaud vibrant", "Hitzeflimmern", "Aire caliente ondulante", "Tremolio del calore"],
		[
			"The air above flames and hot ground wavers.",
			"L'air tremble au-dessus des flammes et des sols brûlants.",
			"Die Luft über Flammen und heißem Boden flimmert.",
			"El aire ondea sobre las llamas y el suelo caliente.",
			"L'aria trema sopra le fiamme e il terreno rovente.",
		],
		1, NO, Cost::Low, LIGHT,
	),
	start(
		"p30glow",
		["Original glow", "Halo d'origine", "Originales Leuchten", "Resplandor original", "Bagliore originale"],
		[
			"Puts the PS2 game's own soft glow around bright lights and objects back.",
			"Remet le halo doux du jeu PS2 autour des lumières et objets vifs.",
			"Bringt das weiche Leuchten des PS2-Spiels um helle Lichter und Objekte zurück.",
			"Recupera el resplandor suave del juego de PS2 alrededor de luces y objetos brillantes.",
			"Riporta il bagliore morbido del gioco PS2 attorno a luci e oggetti brillanti.",
		],
		0, NO, Cost::Low, None,
	),
	start(
		"p30vsync",
		["Vertical sync", "Synchro verticale", "Vertikale Synchronisation", "Sincronización vertical", "Sincronia verticale"],
		[
			"Each picture waits for the monitor, so the image never tears. Can add a little input lag.",
			"Chaque image attend l'écran : plus de déchirure. Peut ajouter un léger retard.",
			"Jedes Bild wartet auf den Monitor, so zerreißt es nie. Kann die Eingabe leicht verzögern.",
			"Cada imagen espera al monitor, así no se rompe. Puede añadir un poco de retraso.",
			"Ogni immagine aspetta il monitor, così non si spezza. Può aggiungere un po' di ritardo.",
		],
		0, NO, Cost::None, None,
	),
	start(
		"p30fps",
		["Show frame rate", "Afficher les images/s", "Bildrate anzeigen", "Mostrar fotogramas/s", "Mostra fotogrammi/s"],
		[
			"Shows the drawn frames per second and the speed of the game. Generated frames are not counted.",
			"Affiche les images dessinées par seconde et la vitesse du jeu. Les images générées ne comptent pas.",
			"Zeigt die gezeichneten Bilder pro Sekunde und das Spieltempo. Generierte Bilder zählen nicht.",
			"Muestra los fotogramas dibujados por segundo y la velocidad del juego. Los generados no cuentan.",
			"Mostra i fotogrammi disegnati al secondo e la velocità del gioco. Quelli generati non contano.",
		],
		0, NO, Cost::None, None,
	),
	start(
		"p30language",
		["PC menu language", "Langue des menus PC", "Sprache der PC-Menüs", "Idioma de los menús de PC", "Lingua dei menu PC"],
		[
			"Language of the PC pages. Voices and texts of the game itself follow the game's own setting.",
			"Langue des pages PC. Les voix et textes du jeu suivent le réglage du jeu.",
			"Sprache der PC-Seiten. Stimmen und Texte des Spiels folgen der Einstellung im Spiel.",
			"Idioma de las páginas de PC. Las voces y textos del juego siguen el ajuste del propio juego.",
			"Lingua delle pagine PC. Voci e testi del gioco seguono l'impostazione del gioco.",
		],
		0, &[["Same as the game", "Comme le jeu", "Wie das Spiel", "Como el juego", "Come il gioco"], t("English"), t("Français"), t("Deutsch"), t("Español"), t("Italiano")], Cost::None, None,
	),
	start(
		"p30title",
		["Modern title screen", "Écran-titre moderne", "Moderner Titelbildschirm", "Pantalla de título moderna", "Schermata del titolo moderna"],
		[
			"Shows the PC title screen. Off shows the original one.",
			"Affiche l'écran-titre PC. Non affiche celui d'origine.",
			"Zeigt den PC-Titelbildschirm. Aus zeigt den originalen.",
			"Muestra la pantalla de título de PC. No muestra la original.",
			"Mostra la schermata del titolo PC. No mostra quella originale.",
		],
		1, NO, Cost::None, None,
	),
	start(
		"p30bg",
		["Title background", "Fond de l'écran-titre", "Hintergrund des Titels", "Fondo del título", "Sfondo del titolo"],
		[
			"Shows a scene of the game behind the modern title.",
			"Affiche une scène du jeu derrière le titre moderne.",
			"Zeigt hinter dem modernen Titel eine Szene des Spiels.",
			"Muestra una escena del juego detrás del título moderno.",
			"Mostra una scena del gioco dietro il titolo moderno.",
		],
		1, NO, Cost::None, None,
	),
	start(
		"p30hudtex",
		["Textures for HUD and menus", "Textures du HUD et des menus", "Texturen für HUD und Menüs", "Texturas del HUD y los menús", "Texture per HUD e menu"],
		[
			"Texture packs may also replace the pictures of the HUD, the menus and the lettering.",
			"Les packs de textures peuvent aussi remplacer les images du HUD, des menus et des textes.",
			"Texturpakete dürfen auch die Bilder von HUD, Menüs und Schrift ersetzen.",
			"Los packs de texturas también pueden cambiar las imágenes del HUD, los menús y las letras.",
			"I pacchetti di texture possono sostituire anche le immagini di HUD, menu e scritte.",
		],
		1, NO, Cost::None, None,
	),
	start(
		"p30armour",
		["Armour appearance", "Apparence de l'armure", "Aussehen der Rüstung", "Aspecto de la armadura", "Aspetto dell'armatura"],
		[
			"Ratchet looks as if he wore this suit. The protection stays that of the armour he really wears.",
			"Ratchet semble porter cette tenue. La protection reste celle de l'armure réellement portée.",
			"Ratchet sieht aus, als trüge er diesen Anzug. Der Schutz bleibt der seiner echten Rüstung.",
			"Ratchet se ve como si llevara este traje. La protección sigue siendo la de su armadura real.",
			"Ratchet appare come se indossasse questa tuta. La protezione resta quella dell'armatura vera.",
		],
		0,
		&[
			["Equipped", "Équipée", "Angelegt", "Equipada", "Indossata"],
			["Suit 1", "Tenue 1", "Anzug 1", "Traje 1", "Tuta 1"],
			["Suit 2", "Tenue 2", "Anzug 2", "Traje 2", "Tuta 2"],
			["Suit 3", "Tenue 3", "Anzug 3", "Traje 3", "Tuta 3"],
			["Suit 4", "Tenue 4", "Anzug 4", "Traje 4", "Tuta 4"],
			["Suit 5", "Tenue 5", "Anzug 5", "Traje 5", "Tuta 5"],
		],
		Cost::None, None,
	),
	start(
		"keyprompts",
		["Keyboard hints", "Touches du clavier affichées", "Tastennamen anzeigen", "Mostrar teclas", "Mostra i tasti"],
		[
			"While you use the keyboard, the game's hints show key names instead of controller buttons.",
			"Au clavier, les indications du jeu montrent les touches au lieu des boutons de la manette.",
			"Mit der Tastatur zeigen die Hinweise des Spiels Tasten statt Controllerknöpfen.",
			"Con el teclado, las indicaciones del juego muestran teclas en vez de botones del mando.",
			"Con la tastiera, i suggerimenti del gioco mostrano i tasti invece dei pulsanti del controller.",
		],
		1, NO, Cost::None, None,
	),
	start(
		"scene_msaa",
		["Edge smoothing while upscaling", "Lissage des bords avec mise à l'échelle", "Kantenglättung beim Hochskalieren", "Suavizado de bordes con escalado", "Bordi morbidi con l'upscaling"],
		[
			"Auto leaves the edges to the upscaler: best for nearly everybody. 4x smooths them once more before it, which costs speed.",
			"Auto laisse les bords à la mise à l'échelle : le meilleur choix en général. 4x les lisse une fois de plus avant, plus lent.",
			"Auto überlässt die Kanten der Hochskalierung: fast immer die beste Wahl. 4x glättet sie vorher noch einmal und kostet Tempo.",
			"Auto deja los bordes al escalado: lo mejor casi siempre. 4x los suaviza una vez más antes, y va más lento.",
			"Auto lascia i bordi all'upscaling: quasi sempre la scelta migliore. 4x li ammorbidisce prima un'altra volta, più lento.",
		],
		1, &[t("4x"), AUTO], Cost::Medium, None,
	),
	start(
		"dlss_preset",
		["DLSS model", "Modèle DLSS", "DLSS-Modell", "Modelo de DLSS", "Modello DLSS"],
		[
			"Which NVIDIA model rebuilds the picture. Auto takes the one that suits the Upscale quality.",
			"Le modèle NVIDIA qui reconstruit l'image. Auto prend celui qui convient à la qualité choisie.",
			"Welches NVIDIA-Modell das Bild aufbaut. Auto nimmt das passende zur Skalierungsqualität.",
			"El modelo de NVIDIA que reconstruye la imagen. Auto usa el adecuado a la calidad de escalado.",
			"Quale modello NVIDIA ricostruisce l'immagine. Auto usa quello adatto alla qualità di upscaling.",
		],
		0, &[AUTO, t("M"), t("L"), t("K"), t("J")], Cost::Low, None,
	),
];

/// Keys without a row: `p30quality` 1 / 3 and `p30optimized` off bring the old scenery back, `p30bounds` is a builder's switch, `p30glass`
/// touches three panes of one map, the installed game reads none of the others.
pub static HIDDEN: [UiRow; 8] = [
	key("p30look", 0, &[t("Plain"), t("Surfaces"), t("Textures")]),
	key("p30quality", 1, &[t("Fast"), t("Standard"), t("Photo")]),
	key("p30bounds", 1, NO),
	key("p30optimized", 1, NO),
	key("p30cast", 0, NO),
	key("p30glass", 1, NO),
	key("p30menus", 0, NO),
	key("p30hud", 0, NO),
];

fn words(id: &str) -> &'static [&'static str] {
	match id {
		"p30language" => &["game", "0", "1", "2", "3", "4"],
		"p30look" => &["plain", "surfaces", "textures"],
		"p30quality" => &["1", "2", "3"],
		"p30tier" => &["low", "medium", "high"],
		"p30pages" => &["auto", "high", "medium", "low"], // memory_note.rs
		"p30armour" => &["equipped", "0", "1", "2", "3", "4"],
		"scene_msaa" => &rac_engine::viewer::scene_msaa::NAMES,
		"dlss_preset" => &rac_engine::viewer::dlss_preset::NAMES,
		_ => &["off", "on"],
	}
}

fn find(id: &str) -> Option<&'static UiRow> {
	SHOWN.iter().chain(&HIDDEN).find(|r| r.id == id)
}

/// `opt_rows::value` hook: None = not this row.
pub fn value(o: &PcOptions, id: &str) -> Option<i32> {
	let r = find(id)?;
	if id == "p30cast" && std::env::var_os("RAC_P30_FIXED_CAST").is_some() {
		return Some(1);
	}
	let choice = o.extra_get(id).and_then(|v| words(id).iter().position(|w| v.eq_ignore_ascii_case(w)));
	Some(choice.map_or(r.def, |n| n as i32))
}

/// `opt_rows::apply` hook: false = not this row.
pub fn apply(o: &mut PcOptions, id: &str, v: i32) -> bool {
	if find(id).is_none() {
		return false;
	}
	let Some(&word) = words(id).get(v as usize) else { return false };
	o.extra_set(id, Some(word.to_owned()));
	true
}
