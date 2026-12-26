//! Aim preferences for the PC follow modes. Classic keeps the retail camera.
use crate::opt_rows::{CH, OFF, ON, TOG, NO, row, slider, t};
use rac_engine::modcam_shoulder_side::{KEY, SHOULDER};
use rac_engine::pcopts::PcOptions;
use rac_engine::ui::{Cost, UiRow, Needs, NeedsRule, T5};

const RETICLE: &str = "reticle";
pub const POSITION: UiRow = row(
	KEY, CH,
	["Strafe aiming", "Visée latérale", "Zielkamera", "Apuntado lateral", "Mira laterale"],
	[
		"With Smooth or Static, aim from above or over the shoulder.",
		"En mode Fluide ou Statique, visez en hauteur ou par-dessus l’épaule.",
		"Bei Weich oder Statisch von oben oder über die Schulter zielen.",
		"Con Suave o Estática, apunta desde arriba o sobre el hombro.",
		"Con Fluida o Statica, mira dall’alto o sopra la spalla.",
	],
	&[["Raised","Haute","Erhöht","Elevada","Rialzata"],["Shoulder","Épaule","Schulter","Hombro","Spalla"]],
	0, Cost::None, None,
);

pub const CROSSHAIR: UiRow = row(
	RETICLE, TOG,
	["Reticle aiming", "Visée au réticule", "Fadenkreuz-Zielen", "Apuntar con la mira", "Mira con reticolo"],
	[
		"With Smooth or Static, supported shots aim at the centre of the screen while strafing. Off keeps the original aim.",
		"En mode Fluide ou Statique, les tirs compatibles visent le centre de l’écran en déplacement latéral.",
		"Bei Weich oder Statisch zielen unterstützte Schüsse beim Seitwärtsgehen auf die Bildschirmmitte.",
		"Con Suave o Estática, los disparos compatibles apuntan al centro al moverte de lado.",
		"Con Fluida o Statica, i colpi compatibili mirano al centro durante il movimento laterale.",
	],
	&[OFF,ON], 1, Cost::None, None,
);

const LOCKONS: &[T5] = &[["Auto", "Auto", "Auto", "Auto", "Auto"], ON, OFF];
pub const LOCKON: UiRow = row(
		"lockon",
		CH,
		["Lock-on", "Verrouillage", "Zielerfassung", "Fijaci\u{f3}n de objetivo", "Aggancio"],
		[
			"Aim help while strafing. Auto is on with a controller, and off with keyboard and mouse.",
			"Aide \u{e0} la vis\u{e9}e en d\u{e9}placement. Auto est actif avec une manette, et inactif au clavier et \u{e0} la souris.",
			"Zielhilfe beim Strafen. Auto ist mit Controller an und mit Tastatur und Maus aus.",
			"Ayuda de punter\u{ed}a al desplazarte. Auto est\u{e1} activa con mando, y desactivada con teclado y rat\u{f3}n.",
			"Aiuto alla mira mentre ti sposti. Auto \u{e8} attivo col controller, e spento con tastiera e mouse.",
		],
		LOCKONS,
		0,
		Cost::None,
		None,
	);
pub const LOCKSTR: UiRow = row(
		"lockon_strength",
		slider(0, 100, 10, "%"),
		["Lock-on strength", "Force du verrouillage", "St\u{e4}rke der Zielerfassung", "Fuerza de fijaci\u{f3}n", "Forza dell'aggancio"],
		[
			"How strongly the aim snaps to enemies while strafing. At 100% the full area is active. Lower values require closer aim. Zero disables lock-on.",
			"Force avec laquelle la vis\u{e9}e s'accroche aux ennemis en d\u{e9}placement. 100 % = verrouillage complet. moins = il faut viser plus pr\u{e8}s d'un ennemi pour le verrouiller. 0 % = aucun verrouillage.",
			"Wie stark das Zielen beim Strafen auf Gegner springt. 100 % = volle Zielerfassung. weniger = man muss n\u{e4}her auf einen Gegner zielen, bevor er erfasst wird. 0 % = keine Zielerfassung.",
			"Con qu\u{e9} fuerza la punter\u{ed}a se fija en los enemigos al desplazarte. 100 % = fijaci\u{f3}n completa. menos = hay que apuntar m\u{e1}s cerca de un enemigo para fijarlo. 0 % = sin fijaci\u{f3}n.",
			"Quanto la mira si aggancia ai nemici mentre ti sposti. 100% = aggancio completo. meno = devi mirare pi\u{f9} vicino a un nemico perch\u{e9} si agganci. 0% = nessun aggancio.",
		],
		NO,
		100,
		Cost::None,
		Some(Needs { row: "lockon", min: 0, max: 1 }),
	);

pub const NEEDS_LOCKON: NeedsRule = NeedsRule {
	row: "lockon",
	set_to: 0,
	for_row: "",
	fix: None,
	banner: t(""),
	detail: [
		"Applies while Lock-on is Auto or On. Lock-on is {} now.",
		"S'applique quand le verrouillage est sur Auto ou Oui. Il est sur {} pour l'instant.",
		"Gilt, solange die Zielerfassung auf Auto oder Ein steht. Sie steht auf {}.",
		"Se aplica con la fijaci\u{f3}n en Auto o S\u{ed}. Ahora est\u{e1} en {}.",
		"Vale con l'aggancio su Auto o S\u{ec}. Ora \u{e8} su {}.",
	],
	button: ["Switch Lock-on to Auto", "Passer le verrouillage sur Auto", "Zielerfassung auf Auto stellen", "Poner la fijaci\u{f3}n en Auto", "Imposta l'aggancio su Auto"],
};

pub fn shoulder(o: &PcOptions) -> bool {
	o.extra_get(KEY).is_some_and(|s| s.trim().eq_ignore_ascii_case(SHOULDER))
}

pub fn reticle(o: &PcOptions) -> bool {
	!o.extra_get(RETICLE).is_some_and(|s| matches!(s.trim().to_ascii_lowercase().as_str(), "off" | "0" | "false"))
}

pub fn value(o: &PcOptions, id: &str) -> Option<i32> {
	match id {
		KEY => Some(shoulder(o) as i32),
		RETICLE => Some(reticle(o) as i32),
		"lockon" => Some(o.lockon_mode().into()),
		"lockon_strength" => Some(o.lockon_strength_pct().into()),
		_ => None,
	}
}

pub fn apply(o: &mut PcOptions, id: &str, v: i32) -> bool {
	let word = match id {
		KEY => (v > 0).then_some(SHOULDER),
		RETICLE => (v <= 0).then_some("off"),
		"lockon" => { o.lockon = Some(v.clamp(0, 2) as u8); return true; }
		"lockon_strength" => {
			o.lockon_strength = Some(v.clamp(0, 100) as u8);
			o.lockon_strength = Some(o.lockon_strength_pct());
			return true;
		}
		_ => return false,
	};
	o.extra_set(id, word.map(str::to_owned));
	true
}

#[cfg(test)]
mod tests {
	use super::*;
	#[test]
	fn lock_on_matches_the_shared_settings() {
		let mut o = PcOptions::parse("lockon=on\nlockon_strength=73\n");
		assert_eq!(value(&o, "lockon"), Some(1));
		assert_eq!(value(&o, "lockon_strength"), Some(70));
		assert!(apply(&mut o, "lockon", 2) && apply(&mut o, "lockon_strength", -3));
		assert_eq!((o.lockon_mode(), o.lockon_strength_pct()), (2, 0));
	}

	#[test]
	fn aim_defaults_and_overrides() {
		let mut o = PcOptions::parse("");
		assert!(!shoulder(&o) && reticle(&o));
		assert!(apply(&mut o, KEY, 1) && apply(&mut o, RETICLE, 0));
		assert!(shoulder(&o) && !reticle(&o));
		let mut saved = PcOptions::parse("aimcam=shoulder\nreticle=off\n");
		assert!(shoulder(&saved) && !reticle(&saved));
		assert!(apply(&mut saved, KEY, 0) && apply(&mut saved, RETICLE, 1));
		assert!(saved.extra_get(KEY).is_none() && saved.extra_get(RETICLE).is_none());
	}
}
