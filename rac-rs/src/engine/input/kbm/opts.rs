//! [b159 CONTROLS2] The options of the keyboard + mouse controls, one list for every game: what the rows are called, which game has them
//! (`available`) and what they do (the questions at the end). Every option is the index of one of its `values`; the options file holds the
//! ones that differ from the default in one line, `kbmopts=aimspeed:3,crouch:1`. `Layout`, `WheelUse` and `WheelDir` have no value of their
//! own: they read and write the key bindings.
use super::live;
use super::rows::T5;
use super::sit::{self, Axis, AxisOut, Sit};
use super::types::*;
use std::sync::atomic::{AtomicU8, Ordering};

#[repr(u8)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Opt {
	Layout,
	AimSpeed,
	VehicleSpeed,
	FlyInvert,
	Smooth,
	HoldAim,
	HoldCrouch,
	HoldWheel,
	HoldAccel,
	InteractHold,
	SteerWith,
	SteerSpeed,
	SteerRamp,
	SteerCentre,
	SwapStrafe,
	WheelUse,
	WheelDir,
	SkipEmpty,
}

pub struct OptDef {
	pub opt: Opt,
	/// Name in `kbmopts=`.
	pub id: &'static str,
	/// Group on the page (`GROUPS`).
	pub group: u8,
	pub label: T5,
	pub desc: T5,
	pub values: &'static [T5],
	pub default: u8,
}

const fn w(s: &'static str) -> T5 {
	[s, s, s, s, s]
}

pub const GROUPS: [T5; 5] = [
	["Keyboard", "Clavier", "Tastatur", "Teclado", "Tastiera"],
	["Mouse", "Souris", "Maus", "Ratón", "Mouse"],
	["Hold or press", "Maintenir ou appuyer", "Halten oder drücken", "Mantener o pulsar", "Tieni o premi"],
	["Vehicles and ships", "Véhicules et vaisseaux", "Fahrzeuge und Schiffe", "Vehículos y naves", "Veicoli e navi"],
	["Weapons", "Armes", "Waffen", "Armas", "Armi"],
];
const SPEEDS: [T5; 6] = [w("50%"), w("75%"), w("100%"), w("125%"), w("150%"), w("200%")];
const SPEED_F: [f32; 6] = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0];
const HOLD_TOGGLE: [T5; 2] = [["Hold", "Maintenir", "Halten", "Mantener", "Tieni premuto"], ["Toggle", "Basculer", "Umschalten", "Alternar", "Attiva/disattiva"]];
const OFF_ON: [T5; 2] = [["Off", "Non", "Aus", "No", "No"], ["On", "Oui", "An", "Sí", "Sì"]];
pub const CUSTOM: T5 = ["Custom", "Personnalisé", "Eigene", "Personalizado", "Personalizzato"];

/// The option `Layout`'s value for changed keys (shown, never chosen).
pub const LAYOUT_CUSTOM: u8 = 3;

const fn o(opt: Opt, id: &'static str, group: u8, default: u8, values: &'static [T5], label: T5, desc: T5) -> OptDef {
	OptDef { opt, id, group, label, desc, values, default }
}

/// In `Opt` order.
pub static OPTS: [OptDef; N] = [
	o(Opt::Layout, "layout", 0, 0, &[["Modern", "Moderne", "Modern", "Moderno", "Moderno"], ["Classic PC", "PC classique", "Klassisch PC", "PC clásico", "PC classico"], ["Left-handed", "Gaucher", "Linkshänder", "Zurdos", "Mancini"], CUSTOM],
		["Keyboard layout", "Disposition du clavier", "Tastenbelegung", "Distribución del teclado", "Layout tastiera"],
		["Modern has its own keys for vehicles and ships, F interacts. Classic PC is the layout of the first versions. Choosing a layout replaces your keys.",
			"Moderne a ses propres touches pour véhicules et vaisseaux, F pour interagir. PC classique est la disposition des premières versions. Choisir une disposition remplace vos touches.",
			"Modern hat eigene Tasten für Fahrzeuge und Schiffe, F interagiert. Klassisch PC ist die Belegung der ersten Versionen. Eine Auswahl ersetzt deine Tasten.",
			"Moderno tiene teclas propias para vehículos y naves, F interactúa. PC clásico es la distribución de las primeras versiones. Elegir una sustituye tus teclas.",
			"Moderno ha tasti propri per veicoli e navi, F interagisce. PC classico è il layout delle prime versioni. Scegliere un layout sostituisce i tuoi tasti."]),
	o(Opt::AimSpeed, "aimspeed", 1, 2, &SPEEDS, ["Mouse speed while aiming", "Vitesse souris en visée", "Mausgeschwindigkeit beim Zielen", "Velocidad del ratón al apuntar", "Velocità mouse in mira"],
		["Multiplies the mouse speed while you aim.", "Multiplie la vitesse de la souris quand vous visez.", "Vervielfacht die Mausgeschwindigkeit beim Zielen.", "Multiplica la velocidad del ratón al apuntar.", "Moltiplica la velocità del mouse mentre miri."]),
	o(Opt::VehicleSpeed, "vehiclespeed", 1, 2, &SPEEDS, ["Mouse speed in vehicles", "Vitesse souris en véhicule", "Mausgeschwindigkeit in Fahrzeugen", "Velocidad del ratón en vehículos", "Velocità mouse nei veicoli"],
		["Multiplies the mouse speed in vehicles, ships and turrets.", "Multiplie la vitesse de la souris en véhicule, vaisseau et tourelle.", "Vervielfacht die Mausgeschwindigkeit in Fahrzeugen, Schiffen und Geschützen.", "Multiplica la velocidad del ratón en vehículos, naves y torretas.", "Moltiplica la velocità del mouse in veicoli, navi e torrette."]),
	o(Opt::FlyInvert, "flyinvert", 1, 0, &[["As on foot", "Comme à pied", "Wie zu Fuß", "Como a pie", "Come a piedi"], ["Normal", "Normal", "Normal", "Normal", "Normale"], ["Inverted", "Inversé", "Invertiert", "Invertido", "Invertito"]],
		["Mouse up/down in flight", "Souris haut/bas en vol", "Maus hoch/runter im Flug", "Ratón arriba/abajo en vuelo", "Mouse su/giù in volo"],
		["Turns the up and down of the mouse around while you fly a ship.", "Inverse le haut et le bas de la souris en vol.", "Kehrt hoch und runter der Maus im Flug um.", "Invierte arriba y abajo del ratón al volar.", "Inverte su e giù del mouse in volo."]),
	o(Opt::Smooth, "smooth", 1, 0, &[["Off", "Non", "Aus", "No", "No"], ["Low", "Faible", "Niedrig", "Bajo", "Basso"], ["High", "Élevé", "Hoch", "Alto", "Alto"]],
		["Mouse smoothing", "Lissage de la souris", "Mausglättung", "Suavizado del ratón", "Attenuazione mouse"],
		["Evens out jerky mouse movement; the view follows a little later.", "Adoucit les mouvements saccadés ; la vue suit un peu plus tard.", "Gleicht ruckige Mausbewegungen aus; die Sicht folgt etwas später.", "Suaviza los movimientos bruscos; la vista sigue un poco más tarde.", "Attenua i movimenti a scatti; la vista segue un po' più tardi."]),
	o(Opt::HoldAim, "aim", 2, 0, &HOLD_TOGGLE, ["Aim", "Viser", "Zielen", "Apuntar", "Mira"],
		["Hold the key, or press once to start and once to stop.", "Maintenir la touche, ou appuyer une fois pour commencer et une fois pour arrêter.", "Taste halten, oder einmal drücken zum Starten und einmal zum Beenden.", "Mantén la tecla, o pulsa una vez para empezar y otra para parar.", "Tieni premuto il tasto, oppure premi una volta per iniziare e una per finire."]),
	o(Opt::HoldCrouch, "crouch", 2, 0, &HOLD_TOGGLE, ["Crouch", "S'accroupir", "Ducken", "Agacharse", "Accovacciati"],
		["Hold the key, or press once to start and once to stop.", "Maintenir la touche, ou appuyer une fois pour commencer et une fois pour arrêter.", "Taste halten, oder einmal drücken zum Starten und einmal zum Beenden.", "Mantén la tecla, o pulsa una vez para empezar y otra para parar.", "Tieni premuto il tasto, oppure premi una volta per iniziare e una per finire."]),
	o(Opt::HoldWheel, "wheel", 2, 0, &HOLD_TOGGLE, ["Quick Select", "Sélection rapide", "Schnellwahl", "Selección rápida", "Selezione rapida"],
		["Hold the key, or press once to start and once to stop.", "Maintenir la touche, ou appuyer une fois pour commencer et une fois pour arrêter.", "Taste halten, oder einmal drücken zum Starten und einmal zum Beenden.", "Mantén la tecla, o pulsa una vez para empezar y otra para parar.", "Tieni premuto il tasto, oppure premi una volta per iniziare e una per finire."]),
	o(Opt::HoldAccel, "accel", 2, 0, &HOLD_TOGGLE, ["Accelerate", "Accélérer", "Gas geben", "Acelerar", "Accelera"],
		["Toggle: press once to keep driving, press again or press back to stop.", "Basculer : appuyer une fois pour rouler, encore une fois ou reculer pour arrêter.", "Umschalten: einmal drücken zum Fahren, nochmal oder zurück zum Anhalten.", "Alternar: pulsa una vez para avanzar, otra vez o atrás para parar.", "Attiva/disattiva: premi una volta per andare, di nuovo o indietro per fermarti."]),
	o(Opt::InteractHold, "interact", 2, 0, &[["Press", "Appuyer", "Drücken", "Pulsar", "Premi"], ["Hold", "Maintenir", "Halten", "Mantener", "Tieni premuto"]], ["Interact", "Interagir", "Interagieren", "Interactuar", "Interagisci"],
		["Hold: vendors, ships and people only answer after a short hold.", "Maintenir : vendeurs, vaisseaux et personnages répondent après un court maintien.", "Halten: Händler, Schiffe und Personen reagieren erst nach kurzem Halten.", "Mantener: vendedores, naves y personajes responden tras mantener un momento.", "Tieni premuto: venditori, navi e personaggi rispondono dopo una breve pressione."]),
	o(Opt::SteerWith, "steer", 3, 2, &[["Keyboard", "Clavier", "Tastatur", "Teclado", "Tastiera"], ["Mouse", "Souris", "Maus", "Ratón", "Mouse"], ["Both", "Les deux", "Beides", "Ambos", "Entrambi"]],
		["Steer with", "Diriger avec", "Lenken mit", "Dirigir con", "Sterza con"],
		["What turns ground vehicles. Ships always follow the mouse too.", "Ce qui dirige les véhicules terrestres. Les vaisseaux suivent toujours aussi la souris.", "Was Bodenfahrzeuge lenkt. Schiffe folgen immer auch der Maus.", "Qué dirige los vehículos terrestres. Las naves siguen siempre también el ratón.", "Cosa sterza i veicoli terrestri. Le navi seguono sempre anche il mouse."]),
	o(Opt::SteerSpeed, "steerspeed", 3, 2, &SPEEDS, ["Steering speed", "Vitesse de direction", "Lenkgeschwindigkeit", "Velocidad de dirección", "Velocità di sterzata"],
		["How fast keys and mouse turn a vehicle.", "Rapidité avec laquelle touches et souris tournent un véhicule.", "Wie schnell Tasten und Maus ein Fahrzeug lenken.", "Rapidez con la que teclas y ratón giran un vehículo.", "Quanto velocemente tasti e mouse girano un veicolo."]),
	o(Opt::SteerRamp, "steerramp", 3, 1, &[["Instant", "Immédiat", "Sofort", "Inmediato", "Immediata"], ["Quick", "Rapide", "Schnell", "Rápido", "Rapida"], ["Smooth", "Doux", "Sanft", "Suave", "Dolce"]],
		["Steering keys", "Touches de direction", "Lenktasten", "Teclas de dirección", "Tasti di sterzata"],
		["How softly a steering key starts to turn.", "Douceur avec laquelle une touche commence à tourner.", "Wie sanft eine Lenktaste zu lenken beginnt.", "Suavidad con la que una tecla empieza a girar.", "Quanto dolcemente un tasto inizia a sterzare."]),
	o(Opt::SteerCentre, "steercentre", 3, 1, &[["Slow", "Lent", "Langsam", "Lento", "Lento"], ["Normal", "Normal", "Normal", "Normal", "Normale"], ["Fast", "Rapide", "Schnell", "Rápido", "Veloce"]],
		["Return to centre", "Retour au centre", "Zurück zur Mitte", "Volver al centro", "Ritorno al centro"],
		["How fast a vehicle straightens when you let go.", "Rapidité du redressement quand vous relâchez.", "Wie schnell sich ein Fahrzeug nach dem Loslassen gerade stellt.", "Rapidez con la que se endereza al soltar.", "Quanto velocemente si raddrizza quando lasci."]),
	o(Opt::SwapStrafe, "swapstrafe", 3, 0, &OFF_ON, ["Sideways keys steer in flight", "Touches latérales dirigent en vol", "Seitwärtstasten lenken im Flug", "Teclas laterales dirigen en vuelo", "Tasti laterali sterzano in volo"],
		["On: the roll / strafe keys steer the ship and the steering keys roll.", "Oui : les touches de tonneau dirigent le vaisseau et les touches de direction font le tonneau.", "An: Die Rolltasten lenken das Schiff, die Lenktasten rollen.", "Sí: las teclas de giro lateral dirigen la nave y las de dirección la hacen rodar.", "Sì: i tasti di rollio sterzano la nave e quelli di sterzata fanno rollare."]),
	o(Opt::WheelUse, "wheeluse", 4, 0, &[["Weapons", "Armes", "Waffen", "Armas", "Armi"], ["Camera zoom", "Zoom caméra", "Kamerazoom", "Zoom de cámara", "Zoom telecamera"], ["Custom", "Personnalisé", "Eigene", "Personalizado", "Personalizzato"]],
		["Mouse wheel", "Molette", "Mausrad", "Rueda del ratón", "Rotella del mouse"],
		["What the mouse wheel does on foot.", "Ce que fait la molette à pied.", "Was das Mausrad zu Fuß macht.", "Qué hace la rueda a pie.", "Cosa fa la rotella a piedi."]),
	o(Opt::WheelDir, "wheeldir", 4, 0, &[["Normal", "Normal", "Normal", "Normal", "Normale"], ["Reversed", "Inversé", "Umgekehrt", "Invertido", "Invertita"]],
		["Wheel direction", "Sens de la molette", "Mausradrichtung", "Sentido de la rueda", "Direzione rotella"],
		["Normal: wheel down is the next weapon, wheel up zooms in.", "Normal : vers le bas l'arme suivante, vers le haut zoom avant.", "Normal: runter ist die nächste Waffe, hoch zoomt hinein.", "Normal: abajo es el arma siguiente, arriba acerca.", "Normale: giù è l'arma successiva, su avvicina."]),
	o(Opt::SkipEmpty, "skipempty", 4, 1, &OFF_ON, ["Skip empty weapons", "Ignorer armes vides", "Leere Waffen überspringen", "Saltar armas vacías", "Salta armi scariche"],
		["Next and previous weapon pass weapons without ammo.", "Arme suivante et précédente passent celles sans munitions.", "Nächste und vorige Waffe übergehen Waffen ohne Munition.", "Arma siguiente y anterior saltan las que no tienen munición.", "Arma successiva e precedente saltano quelle senza munizioni."]),
];

const N: usize = 18;
/// 0xff = the default.
static VALUES: [AtomicU8; N] = [const { AtomicU8::new(0xff) }; N];

pub fn def(o: Opt) -> &'static OptDef {
	&OPTS[o as usize]
}

pub fn get(o: Opt) -> u8 {
	match o {
		Opt::Layout => if live::custom() { LAYOUT_CUSTOM } else { live::layout() as u8 },
		Opt::WheelUse => wheel_now().0,
		Opt::WheelDir => wheel_now().1,
		_ => {
			let v = VALUES[o as usize].load(Ordering::Relaxed);
			if v == 0xff { def(o).default } else { v }
		}
	}
}

/// The player chose a value (kept in range); the options file is written by the next `take_lines`.
pub fn set(o: Opt, v: u8) {
	if v as usize >= def(o).values.len() || v == get(o) {
		return;
	}
	match o {
		Opt::Layout => {
			if let Some(l) = Layout::ALL.get(v as usize) {
				live::set_layout(*l);
			}
		}
		Opt::WheelUse => set_wheel(v, get(Opt::WheelDir)),
		Opt::WheelDir => set_wheel(get(Opt::WheelUse), v),
		_ => {
			VALUES[o as usize].store(v, Ordering::Relaxed);
			live::note_change();
		}
	}
}

/// One value on or back, round the end (a row's Left / Right).
pub fn step(o: Opt, dir: i32) {
	// Custom is what changed keys look like, not a choice.
	let n = match o {
		Opt::Layout => 3,
		Opt::WheelUse => 2,
		_ => def(o).values.len() as i32,
	};
	let now = get(o) as i32;
	set(o, if now >= n { if dir > 0 { 0 } else { n - 1 } } else { (now + dir).rem_euclid(n) } as u8);
}

/// Everything back to the defaults, the keys excepted.
pub fn reset() {
	for v in &VALUES {
		v.store(0xff, Ordering::Relaxed);
	}
	live::note_change();
}

/// The `kbmopts=` value (None = all defaults).
pub fn to_text() -> Option<String> {
	let v: Vec<String> = OPTS.iter().enumerate().filter_map(|(i, d)| {
		let v = VALUES[i].load(Ordering::Relaxed);
		(v != 0xff && v != d.default).then(|| format!("{}:{v}", d.id))
	}).collect();
	(!v.is_empty()).then(|| v.join(","))
}

/// Startup: the values of a `kbmopts=` line; what cannot be read keeps its default.
pub fn load(s: Option<&str>) {
	for v in &VALUES {
		v.store(0xff, Ordering::Relaxed);
	}
	for (id, v) in s.unwrap_or("").split(',').filter_map(|e| e.split_once(':')) {
		if let Some(i) = OPTS.iter().position(|d| d.id.eq_ignore_ascii_case(id.trim())) {
			if let Some(v) = v.trim().parse::<u8>().ok().filter(|v| (*v as usize) < OPTS[i].values.len()) {
				VALUES[i].store(v, Ordering::Relaxed);
			}
		}
	}
}

/// Whether the option does anything with this table.
pub fn available(t: &Table, o: Opt) -> bool {
	let has = |f: &dyn Fn(&ActionDef) -> bool| t.actions.iter().any(f);
	let vehicle = t.sits() & (sit::DRIVE | sit::FLY | sit::TURRET) != 0;
	let steers = |s: Sit| t.sits() & s.bit() != 0 && t.axis(s, Axis::Steer).is_some();
	match o {
		Opt::Layout | Opt::AimSpeed | Opt::Smooth => true,
		Opt::VehicleSpeed => vehicle,
		Opt::FlyInvert => t.sits() & sit::FLY != 0,
		Opt::HoldAim => has(&|a| a.toggle == Toggle::Aim),
		Opt::HoldCrouch => has(&|a| a.toggle == Toggle::Crouch),
		Opt::HoldWheel => has(&|a| a.toggle == Toggle::Wheel),
		Opt::HoldAccel => has(&|a| a.toggle == Toggle::Accel),
		Opt::InteractHold => has(&|a| a.output == Output::Interact),
		// A vehicle that goes where the stick points (`Heading`) turns with the camera, so the mouse steers it already.
		Opt::SteerWith => t.sits() & sit::DRIVE != 0 && matches!(t.axis(Sit::Drive, Axis::Steer), Some(AxisOut::Stick { .. } | AxisOut::Buttons { .. })),
		Opt::SteerSpeed | Opt::SteerRamp | Opt::SteerCentre => steers(Sit::Drive) || steers(Sit::Fly),
		Opt::SwapStrafe => t.axis(Sit::Fly, Axis::Strafe).is_some(),
		Opt::WheelUse | Opt::WheelDir => has(&|a| a.output == Output::Pc(pc::W_NEXT)) && has(&|a| a.output == Output::Pc(pc::ZOOM_IN)),
		Opt::SkipEmpty => has(&|a| a.output == Output::Pc(pc::W_NEXT)),
	}
}

// ---- the mouse wheel: read from and written to the bindings ----------------------------------------------------------------

fn pc_row(t: &Table, id: u8) -> Option<usize> {
	t.actions.iter().position(|a| a.output == Output::Pc(id)).filter(|&a| a < MAX_ACTIONS)
}

/// (use, direction): 0 weapons, 1 zoom, 2 something else.
fn wheel_now() -> (u8, u8) {
	let (t, b) = (live::table(), live::binds());
	let on = |id: u8, w: Wheel| pc_row(t, id).is_some_and(|a| b.has(a, Input::Wheel(w)));
	if on(pc::W_NEXT, Wheel::Down) && on(pc::W_PREV, Wheel::Up) {
		(0, 0)
	} else if on(pc::W_NEXT, Wheel::Up) && on(pc::W_PREV, Wheel::Down) {
		(0, 1)
	} else if on(pc::ZOOM_IN, Wheel::Up) && on(pc::ZOOM_OUT, Wheel::Down) {
		(1, 0)
	} else if on(pc::ZOOM_IN, Wheel::Down) && on(pc::ZOOM_OUT, Wheel::Up) {
		(1, 1)
	} else {
		(2, 0)
	}
}

fn set_wheel(what: u8, dir: u8) {
	let t = live::table();
	let (up, down) = if dir == 0 { (Wheel::Up, Wheel::Down) } else { (Wheel::Down, Wheel::Up) };
	let want = match what {
		0 => [(pc::W_NEXT, down), (pc::W_PREV, up)],
		1 => [(pc::ZOOM_IN, up), (pc::ZOOM_OUT, down)],
		_ => return,
	};
	live::edit(|b| {
		for id in [pc::W_NEXT, pc::W_PREV, pc::ZOOM_IN, pc::ZOOM_OUT] {
			if let Some(a) = pc_row(t, id) {
				for s in &mut b.0[a] {
					if matches!(s, Some(Input::Wheel(_))) {
						*s = None;
					}
				}
			}
		}
		for (id, w) in want {
			if let Some(a) = pc_row(t, id) {
				// The wheel goes to the empty slot, so Page Up / Page Down stay beside it.
				let s = if b.0[a][0].is_none() { 0 } else { 1 };
				b.0[a][s] = Some(Input::Wheel(w));
			}
		}
	});
}

// ---- what the options do ----------------------------------------------------------------------------------------------------

/// The factor on the mouse movement (on top of the game's own Mouse speed row).
pub fn mouse_scale(s: Sit, aiming: bool) -> f32 {
	match s {
		Sit::Drive | Sit::Fly | Sit::Turret => SPEED_F[get(Opt::VehicleSpeed) as usize % 6],
		_ if aiming => SPEED_F[get(Opt::AimSpeed) as usize % 6],
		_ => 1.0,
	}
}

/// Whether the mouse's up / down is inverted in flight; `foot` = whether it is on foot.
pub fn fly_invert(foot: bool) -> bool {
	match get(Opt::FlyInvert) {
		1 => false,
		2 => true,
		_ => foot,
	}
}

/// The mouse steers ground vehicles.
pub fn steer_mouse() -> bool {
	get(Opt::SteerWith) != 0
}

/// The keys steer ground vehicles.
pub fn steer_keys() -> bool {
	get(Opt::SteerWith) != 1
}

pub fn steer_speed() -> f32 {
	SPEED_F[get(Opt::SteerSpeed) as usize % 6]
}

pub fn skip_empty() -> bool {
	get(Opt::SkipEmpty) == 1
}

/// Per second: (how fast a steering key pushes the stick, how fast it returns).
pub fn ramp_rates() -> (f32, f32) {
	let attack = [f32::INFINITY, 1.0 / 0.12, 1.0 / 0.30][get(Opt::SteerRamp) as usize % 3];
	let back = [1.0 / 0.35, 1.0 / 0.12, 1.0 / 0.05][get(Opt::SteerCentre) as usize % 3];
	(attack * steer_speed(), if get(Opt::SteerRamp) == 0 { f32::INFINITY } else { back })
}
