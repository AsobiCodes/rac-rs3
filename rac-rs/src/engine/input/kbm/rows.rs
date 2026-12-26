//! [b159 CONTROLS2] The standard rows: one per thing a player does, with its name in the five languages and its keys in the three layouts.
//! A game pack takes the rows its game has and says what they press (`.out`), in which situations (`.on`), on which controller button
//! (`.pad`). `modern` / `left` are the design's table (`our notes`); `classic` = exactly the keys until build 158.
use super::sit::{self, Axis, Sits};
use super::types::*;
use winit::keyboard::KeyCode as K;

pub type T5 = [&'static str; 5];

/// Groups of rows on a page.
pub const G_MOVE: u8 = 0;
pub const G_ACTION: u8 = 1;
pub const G_WEAPON: u8 = 2;
pub const G_CAMERA: u8 = 3;
pub const G_OTHER: u8 = 4;
pub const GROUPS: [T5; 5] = [
	["Movement", "Mouvement", "Bewegung", "Movimiento", "Movimento"],
	["Actions", "Actions", "Aktionen", "Acciones", "Azioni"],
	["Weapons", "Armes", "Waffen", "Armas", "Armi"],
	["Camera", "Caméra", "Kamera", "Cámara", "Telecamera"],
	["Other buttons", "Autres boutons", "Weitere Tasten", "Otros botones", "Altri pulsanti"],
];

/// The tabs' names, in `Sit` order (`Menu` and `Wheel` have none).
pub const SIT_NAMES: [T5; 6] = [
	["On foot", "À pied", "Zu Fuß", "A pie", "A piedi"],
	["Vehicle", "Véhicule", "Fahrzeug", "Vehículo", "Veicolo"],
	["Ship", "Vaisseau", "Schiff", "Nave", "Nave"],
	["Turret", "Tourelle", "Geschütz", "Torreta", "Torretta"],
	["Giant Clank", "Clank géant", "Riesen-Clank", "Clank gigante", "Clank gigante"],
	["Clank", "Clank", "Clank", "Clank", "Clank"],
];

pub const fn k(c: K) -> Option<Input> {
	Some(Input::Key(c))
}
pub const fn m(b: Mouse) -> Option<Input> {
	Some(Input::Mouse(b))
}
pub const fn wh(w: Wheel) -> Option<Input> {
	Some(Input::Wheel(w))
}
const N: Option<Input> = None;

/// A row with these keys in the Modern layout; the Left-handed layout has the same until `.left`, Classic none until `.classic`.
pub const fn row(id: &'static str, section: u8, sits: Sits, output: Output, label: T5, a: Option<Input>, b: Option<Input>) -> ActionDef {
	ActionDef { id, label, section, sits, output, keys: [[a, b], [None, None], [a, b]], toggle: Toggle::None, keep_one: false, pad_ok: false, pad_defaults: [None, None], pad_follows: 0 }
}

impl ActionDef {
	pub const fn on(mut self, s: Sits) -> Self {
		self.sits = s;
		self
	}
	pub const fn out(mut self, o: Output) -> Self {
		self.output = o;
		self
	}
	pub const fn id(mut self, id: &'static str) -> Self {
		self.id = id;
		self
	}
	pub const fn label(mut self, l: T5) -> Self {
		self.label = l;
		self
	}
	pub const fn group(mut self, g: u8) -> Self {
		self.section = g;
		self
	}
	/// The controller button (`binds::PHYS` index: A 0, B 1, X 2, Y 3, LB 4, RB 5, Start 6, Back 7, L3 8, R3 9, D-pad 10..13, LT 14, RT 15).
	pub const fn pad(mut self, p: PadIn) -> Self {
		self.pad_ok = true;
		self.pad_defaults = [Some(p), None];
		self
	}
	pub const fn follows(mut self, bit: u16) -> Self {
		self.pad_follows = bit;
		self
	}
	/// Keys of Modern and Left-handed.
	pub const fn modern(mut self, a: Option<Input>, b: Option<Input>) -> Self {
		self.keys[0] = [a, b];
		self.keys[2] = [a, b];
		self
	}
	pub const fn classic(mut self, a: Option<Input>, b: Option<Input>) -> Self {
		self.keys[1] = [a, b];
		self
	}
	pub const fn left(mut self, a: Option<Input>, b: Option<Input>) -> Self {
		self.keys[2] = [a, b];
		self
	}
	pub const fn toggle(mut self, t: Toggle) -> Self {
		self.toggle = t;
		self
	}
	pub const fn keep(mut self) -> Self {
		self.keep_one = true;
		self
	}
}

use Mouse::{Back, Forward, Left, Middle, Right};
use Output as O;
use Wheel::{Down, Up};

/// The situations on two legs.
pub const LEGS: Sits = sit::FOOT | sit::GIANT | sit::CLANK;

// ---- on foot ---------------------------------------------------------------------------------------------------------------
pub const FORWARD: ActionDef = row("forward", G_MOVE, LEGS | sit::TURRET, O::Stick(3, -1), ["Move forward", "Avancer", "Vorwärts", "Avanzar", "Avanti"], k(K::KeyW), N).classic(k(K::KeyW), N).left(k(K::ArrowUp), N);
pub const BACKWARD: ActionDef = row("back", G_MOVE, LEGS | sit::TURRET, O::Stick(3, 1), ["Move back", "Reculer", "Rückwärts", "Retroceder", "Indietro"], k(K::KeyS), N).classic(k(K::KeyS), N).left(k(K::ArrowDown), N);
pub const LEFT: ActionDef = row("strafe_left", G_MOVE, LEGS | sit::TURRET, O::Stick(2, -1), ["Move left", "Aller à gauche", "Nach links", "Ir a la izquierda", "Vai a sinistra"], k(K::KeyA), N).classic(k(K::KeyA), N).left(k(K::ArrowLeft), N);
pub const RIGHT: ActionDef = row("strafe_right", G_MOVE, LEGS | sit::TURRET, O::Stick(2, 1), ["Move right", "Aller à droite", "Nach rechts", "Ir a la derecha", "Vai a destra"], k(K::KeyD), N).classic(k(K::KeyD), N).left(k(K::ArrowRight), N);
pub const JUMP: ActionDef = row("jump", G_MOVE, LEGS, O::Pad(0x40), ["Jump, glide", "Sauter, planer", "Springen, gleiten", "Saltar, planear", "Salta, plana"], k(K::Space), N).classic(k(K::Space), N).left(k(K::Numpad0), k(K::ControlRight));
pub const CROUCH: ActionDef = row("crouch", G_MOVE, LEGS, O::Pad(8), ["Crouch", "S'accroupir", "Ducken", "Agacharse", "Accovacciati"], k(K::ControlLeft), k(K::KeyC)).classic(k(K::ControlLeft), N).left(k(K::ShiftRight), N).toggle(Toggle::Crouch);
pub const DASH: ActionDef = row("dash", G_MOVE, sit::FOOT, O::Pc(pc::DASH), ["Charge Boots", "Bottes de charge", "Turbostiefel", "Botas de carga", "Stivali a carica"], k(K::ShiftLeft), N).left(k(K::NumpadDecimal), N);
pub const INTERACT: ActionDef = row("interact", G_ACTION, LEGS, O::Interact, ["Interact (vendor, ship, talk)", "Interagir (vendeur, vaisseau)", "Interagieren (Händler, Schiff)", "Interactuar (vendedor, nave)", "Interagisci (venditore, nave)"], k(K::KeyF), N).left(k(K::Enter), N);
pub const WRENCH: ActionDef = row("wrench", G_ACTION, sit::FOOT, O::Pad(0x80), ["Wrench", "Clé", "Schlüssel", "Llave", "Chiave"], k(K::KeyE), m(Back)).classic(k(K::KeyF), N).left(k(K::Numpad1), m(Back));
pub const MAP: ActionDef = row("map", G_ACTION, LEGS | sit::DRIVE | sit::FLY | sit::TURRET, O::Pad(0x100), ["Map", "Carte", "Karte", "Mapa", "Mappa"], k(K::KeyM), N).classic(k(K::KeyM), N);
/// Enter stays the second key: the title's "Press Start" and the movies take it.
pub const PAUSE: ActionDef = row("pause", G_ACTION, sit::ALL_PLAY, O::Pad(0x800), ["Pause", "Pause", "Pause", "Pausa", "Pausa"], k(K::Escape), k(K::Enter)).classic(k(K::Escape), k(K::Enter)).left(k(K::Escape), N).keep();
pub const FIRE: ActionDef = row("fire", G_WEAPON, sit::FOOT, O::Pad(0x20), ["Shoot, use gadget", "Tirer, utiliser gadget", "Feuern, Gadget benutzen", "Disparar, usar artilugio", "Spara, usa gadget"], m(Left), N).classic(m(Left), k(K::KeyG));
pub const AIM: ActionDef = row("aim", G_WEAPON, sit::FOOT, O::Pc(pc::AIM), ["Aim, strafe", "Viser, pas de côté", "Zielen, seitwärts gehen", "Apuntar, paso lateral", "Mira, passo laterale"], m(Right), N).classic(m(Right), N).toggle(Toggle::Aim);
pub const QUICK_SELECT: ActionDef = row("quick_select", G_WEAPON, sit::FOOT, O::Pad(0x10), ["Quick Select", "Sélection rapide", "Schnellwahl", "Selección rápida", "Selezione rapida"], k(K::Tab), m(Middle)).classic(k(K::KeyT), m(Middle)).left(k(K::Numpad5), m(Middle)).toggle(Toggle::Wheel);
pub const LAST_WEAPON: ActionDef = row("last_weapon", G_WEAPON, sit::FOOT, O::Pc(pc::W_LAST), ["Last weapon", "Arme précédente", "Letzte Waffe", "Última arma", "Ultima arma"], k(K::KeyQ), N).left(k(K::Numpad4), N);
pub const NEXT_WEAPON: ActionDef = row("next_weapon", G_WEAPON, sit::FOOT, O::Pc(pc::W_NEXT), ["Next weapon", "Arme suivante", "Nächste Waffe", "Arma siguiente", "Arma successiva"], wh(Down), N);
pub const PREV_WEAPON: ActionDef = row("prev_weapon", G_WEAPON, sit::FOOT, O::Pc(pc::W_PREV), ["Previous weapon", "Arme d'avant", "Vorige Waffe", "Arma anterior", "Arma prima"], wh(Up), N);
const fn weapon(i: u8, id: &'static str, label: T5, key: K) -> ActionDef {
	row(id, G_WEAPON, sit::FOOT, O::Pc(pc::WEAPON0 + i), label, k(key), N)
}
pub const WEAPON: [ActionDef; 8] = [
	weapon(0, "weapon_1", ["Weapon 1", "Arme 1", "Waffe 1", "Arma 1", "Arma 1"], K::Digit1),
	weapon(1, "weapon_2", ["Weapon 2", "Arme 2", "Waffe 2", "Arma 2", "Arma 2"], K::Digit2),
	weapon(2, "weapon_3", ["Weapon 3", "Arme 3", "Waffe 3", "Arma 3", "Arma 3"], K::Digit3),
	weapon(3, "weapon_4", ["Weapon 4", "Arme 4", "Waffe 4", "Arma 4", "Arma 4"], K::Digit4),
	weapon(4, "weapon_5", ["Weapon 5", "Arme 5", "Waffe 5", "Arma 5", "Arma 5"], K::Digit5),
	weapon(5, "weapon_6", ["Weapon 6", "Arme 6", "Waffe 6", "Arma 6", "Arma 6"], K::Digit6),
	weapon(6, "weapon_7", ["Weapon 7", "Arme 7", "Waffe 7", "Arma 7", "Arma 7"], K::Digit7),
	weapon(7, "weapon_8", ["Weapon 8", "Arme 8", "Waffe 8", "Arma 8", "Arma 8"], K::Digit8),
];
pub const LOOK: ActionDef = row("look", G_CAMERA, LEGS, O::Pad(4), ["First-person look", "Vue subjective", "Ego-Ansicht", "Vista en primera persona", "Vista in prima persona"], k(K::KeyV), N).classic(k(K::KeyC), N).left(k(K::Numpad7), N);
pub const CAMERA_UP: ActionDef = row("camera_up", G_CAMERA, LEGS | sit::DRIVE, O::Stick(1, -1), ["Camera up", "Caméra haut", "Kamera hoch", "Cámara arriba", "Telecamera su"], k(K::ArrowUp), N).classic(k(K::KeyX), N).left(k(K::KeyW), N);
pub const CAMERA_DOWN: ActionDef = row("camera_down", G_CAMERA, LEGS | sit::DRIVE, O::Stick(1, 1), ["Camera down", "Caméra bas", "Kamera runter", "Cámara abajo", "Telecamera giù"], k(K::ArrowDown), N).classic(k(K::KeyZ), N).left(k(K::KeyS), N);
pub const CAMERA_LEFT: ActionDef = row("camera_left", G_CAMERA, LEGS | sit::DRIVE, O::Stick(0, -1), ["Camera left", "Caméra gauche", "Kamera links", "Cámara izquierda", "Telecamera sinistra"], k(K::ArrowLeft), N).classic(k(K::KeyE), N).left(k(K::KeyA), N);
pub const CAMERA_RIGHT: ActionDef = row("camera_right", G_CAMERA, LEGS | sit::DRIVE, O::Stick(0, 1), ["Camera right", "Caméra droite", "Kamera rechts", "Cámara derecha", "Telecamera destra"], k(K::ArrowRight), N).classic(k(K::KeyQ), N).left(k(K::KeyD), N);
pub const ZOOM_IN: ActionDef = row("zoom_in", G_CAMERA, sit::ALL_PLAY, O::Pc(pc::ZOOM_IN), ["Camera zoom in", "Zoom caméra avant", "Kamera heranzoomen", "Acercar cámara", "Avvicina telecamera"], k(K::PageUp), N).classic(wh(Up), N);
pub const ZOOM_OUT: ActionDef = row("zoom_out", G_CAMERA, sit::ALL_PLAY, O::Pc(pc::ZOOM_OUT), ["Camera zoom out", "Zoom caméra arrière", "Kamera wegzoomen", "Alejar cámara", "Allontana telecamera"], k(K::PageDown), N).classic(wh(Down), N);

// ---- the PS2 buttons without a job of their own (Classic PC and the controller use them) ------------------------------------
pub const DPAD_UP: ActionDef = row("up", G_OTHER, sit::FOOT, O::Pad(0x1000), ["D-pad up", "Croix haut", "Steuerkreuz hoch", "Cruceta arriba", "Croce su"], N, N).classic(k(K::ArrowUp), N).pad(10);
pub const DPAD_DOWN: ActionDef = row("down", G_OTHER, sit::FOOT, O::Pad(0x4000), ["D-pad down", "Croix bas", "Steuerkreuz runter", "Cruceta abajo", "Croce giù"], N, N).classic(k(K::ArrowDown), N).pad(11);
pub const DPAD_LEFT: ActionDef = row("left", G_OTHER, sit::FOOT, O::Pad(0x8000), ["D-pad left", "Croix gauche", "Steuerkreuz links", "Cruceta izquierda", "Croce sinistra"], N, N).classic(k(K::ArrowLeft), N).pad(12);
pub const DPAD_RIGHT: ActionDef = row("right", G_OTHER, sit::FOOT, O::Pad(0x2000), ["D-pad right", "Croix droite", "Steuerkreuz rechts", "Cruceta derecha", "Croce destra"], N, N).classic(k(K::ArrowRight), N).pad(13);
pub const L3: ActionDef = row("l3", G_OTHER, sit::FOOT, O::Pad(0x200), ["L3", "L3", "L3", "L3", "L3"], N, N).classic(k(K::ShiftLeft), N).pad(8);
pub const R3: ActionDef = row("r3", G_OTHER, sit::FOOT, O::Pad(0x400), ["R3", "R3", "R3", "R3", "R3"], N, N).classic(k(K::KeyR), N).pad(9);

// ---- ground vehicle ----------------------------------------------------------------------------------------------------------
pub const DRIVE_ACCEL: ActionDef = row("drive_accel", G_MOVE, sit::DRIVE, O::Axis(Axis::Throttle, 1), ["Accelerate", "Accélérer", "Gas geben", "Acelerar", "Accelera"], k(K::KeyW), N).left(k(K::ArrowUp), N).toggle(Toggle::Accel);
pub const DRIVE_BRAKE: ActionDef = row("drive_brake", G_MOVE, sit::DRIVE, O::Axis(Axis::Throttle, -1), ["Brake, reverse", "Freiner, reculer", "Bremsen, rückwärts", "Frenar, marcha atrás", "Freno, retromarcia"], k(K::KeyS), N).left(k(K::ArrowDown), N);
pub const DRIVE_LEFT: ActionDef = row("drive_left", G_MOVE, sit::DRIVE, O::Axis(Axis::Steer, -1), ["Steer left", "Tourner à gauche", "Links lenken", "Girar a la izquierda", "Sterza a sinistra"], k(K::KeyA), N).left(k(K::ArrowLeft), N);
pub const DRIVE_RIGHT: ActionDef = row("drive_right", G_MOVE, sit::DRIVE, O::Axis(Axis::Steer, 1), ["Steer right", "Tourner à droite", "Rechts lenken", "Girar a la derecha", "Sterza a destra"], k(K::KeyD), N).left(k(K::ArrowRight), N);
pub const DRIVE_JUMP: ActionDef = row("drive_jump", G_ACTION, sit::DRIVE, O::Pad(0x40), ["Jump", "Sauter", "Springen", "Saltar", "Salta"], k(K::Space), N).left(k(K::Numpad0), N);
pub const DRIVE_BOOST: ActionDef = row("drive_boost", G_ACTION, sit::DRIVE, O::Pad(0x80), ["Boost", "Turbo", "Turbo", "Turbo", "Turbo"], k(K::ShiftLeft), N).left(k(K::ShiftRight), N);
pub const DRIVE_DRIFT: ActionDef = row("drive_drift", G_ACTION, sit::DRIVE, O::Pad(4), ["Drift", "Déraper", "Driften", "Derrapar", "Derapata"], k(K::ControlLeft), N).left(k(K::ControlRight), N);
pub const DRIVE_FIRE: ActionDef = row("drive_fire", G_WEAPON, sit::DRIVE, O::Pad(0x20), ["Shoot", "Tirer", "Feuern", "Disparar", "Spara"], m(Left), N);
pub const DRIVE_FIRE2: ActionDef = row("drive_fire2", G_WEAPON, sit::DRIVE, O::Pad(0), ["Second weapon", "Deuxième arme", "Zweite Waffe", "Segunda arma", "Seconda arma"], m(Right), N);
pub const DRIVE_BACK_VIEW: ActionDef = row("drive_look_back", G_CAMERA, sit::DRIVE, O::Pad(0), ["Look back", "Regarder derrière", "Nach hinten sehen", "Mirar atrás", "Guarda indietro"], k(K::KeyC), N);
pub const DRIVE_LEAVE: ActionDef = row("drive_leave", G_ACTION, sit::DRIVE, O::Pad(0x10), ["Get out", "Descendre", "Aussteigen", "Salir", "Esci"], k(K::KeyF), N).left(k(K::Enter), N);

// ---- flight --------------------------------------------------------------------------------------------------------------------
/// The id is the row's of build 45..158 ("Ship fire").
pub const FLY_FIRE: ActionDef = row("ship_fire", G_WEAPON, sit::FLY, O::Pad(0x40), ["Shoot", "Tirer", "Feuern", "Disparar", "Spara"], m(Left), N).classic(m(Left), N);
pub const FLY_FIRE2: ActionDef = row("fly_fire2", G_WEAPON, sit::FLY, O::Pad(0x20), ["Second weapon", "Deuxième arme", "Zweite Waffe", "Segunda arma", "Seconda arma"], m(Right), N);
pub const FLY_FASTER: ActionDef = row("fly_faster", G_MOVE, sit::FLY, O::Axis(Axis::Throttle, 1), ["Faster", "Plus vite", "Schneller", "Más rápido", "Più veloce"], k(K::KeyW), N).left(k(K::KeyW), k(K::Numpad8)).toggle(Toggle::Accel);
pub const FLY_SLOWER: ActionDef = row("fly_slower", G_MOVE, sit::FLY, O::Axis(Axis::Throttle, -1), ["Slower, back", "Moins vite, reculer", "Langsamer, zurück", "Más lento, atrás", "Più lento, indietro"], k(K::KeyS), N);
pub const FLY_LEFT: ActionDef = row("fly_left", G_MOVE, sit::FLY, O::Axis(Axis::Steer, -1), ["Turn left", "Tourner à gauche", "Nach links drehen", "Girar a la izquierda", "Gira a sinistra"], k(K::ArrowLeft), N);
pub const FLY_RIGHT: ActionDef = row("fly_right", G_MOVE, sit::FLY, O::Axis(Axis::Steer, 1), ["Turn right", "Tourner à droite", "Nach rechts drehen", "Girar a la derecha", "Gira a destra"], k(K::ArrowRight), N);
pub const FLY_UP: ActionDef = row("fly_up", G_MOVE, sit::FLY, O::Axis(Axis::Climb, 1), ["Up", "Monter", "Hoch", "Subir", "Su"], k(K::Space), k(K::ArrowUp)).left(k(K::Numpad0), k(K::ArrowUp));
pub const FLY_DOWN: ActionDef = row("fly_down", G_MOVE, sit::FLY, O::Axis(Axis::Climb, -1), ["Down", "Descendre", "Runter", "Bajar", "Giù"], k(K::ControlLeft), k(K::ArrowDown)).left(k(K::ControlRight), k(K::ArrowDown));
pub const FLY_ROLL_LEFT: ActionDef = row("fly_roll_left", G_MOVE, sit::FLY, O::Axis(Axis::Strafe, -1), ["Roll / strafe left", "Tonneau / côté gauche", "Rolle / seitwärts links", "Giro lateral izquierda", "Rollio a sinistra"], k(K::KeyA), N);
pub const FLY_ROLL_RIGHT: ActionDef = row("fly_roll_right", G_MOVE, sit::FLY, O::Axis(Axis::Strafe, 1), ["Roll / strafe right", "Tonneau / côté droit", "Rolle / seitwärts rechts", "Giro lateral derecha", "Rollio a destra"], k(K::KeyD), N);
pub const FLY_BOOST: ActionDef = row("fly_boost", G_ACTION, sit::FLY, O::Pad(0x80), ["Turbo", "Turbo", "Turbo", "Turbo", "Turbo"], k(K::ShiftLeft), N).left(k(K::ShiftRight), N);
pub const FLY_LEAVE: ActionDef = row("fly_leave", G_ACTION, sit::FLY, O::Pad(0x10), ["Leave, land", "Quitter, atterrir", "Verlassen, landen", "Salir, aterrizar", "Esci, atterra"], k(K::KeyF), N).left(k(K::Enter), N);

// ---- turret --------------------------------------------------------------------------------------------------------------------
pub const TURRET_FIRE: ActionDef = row("turret_fire", G_WEAPON, sit::TURRET, O::Pad(0x20), ["Shoot", "Tirer", "Feuern", "Disparar", "Spara"], m(Left), k(K::Space));
pub const TURRET_LEAVE: ActionDef = row("turret_leave", G_ACTION, sit::TURRET, O::Pad(0x10), ["Leave", "Quitter", "Verlassen", "Salir", "Esci"], k(K::KeyF), N).left(k(K::Enter), N);

// ---- the giant form and the companion ----------------------------------------------------------------------------------------
pub const GIANT_PUNCH: ActionDef = row("giant_punch", G_WEAPON, sit::GIANT, O::Pad(0x80), ["Punch", "Coup de poing", "Schlag", "Puñetazo", "Pugno"], k(K::KeyE), m(Back)).left(k(K::Numpad1), m(Back));
pub const GIANT_MISSILES: ActionDef = row("giant_missiles", G_WEAPON, sit::GIANT, O::Pad(0x20), ["Missiles", "Missiles", "Raketen", "Misiles", "Missili"], m(Left), N);
pub const GIANT_BOMB: ActionDef = row("giant_bomb", G_WEAPON, sit::GIANT, O::Pad(0x10), ["Bomb", "Bombe", "Bombe", "Bomba", "Bomba"], k(K::KeyQ), m(Middle)).left(k(K::Numpad4), m(Middle));
pub const CLANK_ATTACK: ActionDef = row("clank_attack", G_WEAPON, sit::CLANK, O::Pad(0x80), ["Attack", "Attaquer", "Angreifen", "Atacar", "Attacca"], m(Left), k(K::KeyE)).left(m(Left), k(K::Numpad1));
pub const CLANK_ORDERS: ActionDef = row("clank_orders", G_WEAPON, sit::CLANK, O::Pad(0x10), ["Helper commands", "Ordres aux aides", "Befehle an Helfer", "Órdenes a ayudantes", "Ordini agli aiutanti"], k(K::Tab), m(Middle)).left(k(K::Numpad5), m(Middle)).toggle(Toggle::Wheel);

/// A side button nobody uses by default (named so a pack can hand it out).
pub const MOUSE5: Option<Input> = m(Forward);
