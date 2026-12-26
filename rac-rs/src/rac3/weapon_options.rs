//! Graphics preferences follow a family through all of its upgrades.
//! The field producer reads one bitset. File parsing stays on the UI side.
use crate::arsenal::ALL;
use crate::opt_rows::{CH, row};
use rac_engine::pcopts::PcOptions;
use rac_engine::ui::{Cost, Needs, NeedsRule, T5, UiRow, UiSection};
use rac_engine::wfx_option as kit;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

const CHOICES: &[T5] = &[
	["Original", "Original", "Original", "Original", "Originale"],
	["Enhanced", "Amélioré", "Verbessert", "Mejorado", "Migliorato"],
];

const MAIN: UiRow = row(
	kit::KEY, CH, ["Weapon effects", "Effets des armes", "Waffeneffekte", "Efectos de armas", "Effetti delle armi"],
	[
		"Add trails, arcs and flashes to compatible attacks. Requires Enhanced lighting and particles. Each weapon keeps its own choice below.",
		"Ajoute traînées, arcs et éclats. Nécessite éclairage et particules améliorés. Réglage par arme ci-dessous.",
		"Spuren, Blitze und Leuchten mit verbesserter Beleuchtung und Partikeln. Unten einzeln einstellbar.",
		"Añade estelas, arcos y destellos. Requiere iluminación y partículas mejoradas. Configura cada arma debajo.",
		"Aggiunge scie, archi e lampi. Richiede illuminazione e particelle migliorate. Regola ogni arma qui sotto.",
	], CHOICES, 1, Cost::Medium, Some(Needs { row: "lighting", min: 1, max: 1 }),
);
const FAMILY: T5 = [
	"Applies to this weapon and all its upgrades. Original keeps the game's own effects.",
	"Pour cette arme et toutes ses améliorations. Original conserve les effets du jeu.",
	"Für diese Waffe und alle Ausbaustufen. Original behält die Effekte des Spiels bei.",
	"Se aplica al arma y a todas sus mejoras. Original conserva los efectos del juego.",
	"Vale per quest’arma e i suoi potenziamenti. Originale mantiene gli effetti del gioco.",
];

pub static ROWS: [UiRow; 21] = {
	let mut rows = [MAIN; 21];
	let mut i = 0;
	while i < ALL.len() {
		let f = &ALL[i];
		rows[i+1] = row(f.key, CH, [f.name; 5], FAMILY, CHOICES, 1, Cost::Low, Some(Needs { row: kit::KEY, min: 1, max: 1 }));
		i += 1;
	}
	rows
};

pub const SECTION: UiSection = UiSection {
	title: ["Weapon effects", "Effets des armes", "Waffeneffekte", "Efectos de armas", "Effetti delle armi"], rows: &ROWS,
};

pub const NEEDS: NeedsRule = NeedsRule {
	row: kit::KEY, set_to: 1, for_row: "", fix: None, banner: [""; 5],
	detail: [
		"Weapon effects are set to {}.", "Effets des armes sur {}.", "Waffeneffekte stehen auf {}.",
		"Los efectos de armas están en {}.", "Effetti delle armi impostati su {}.",
	],
	button: ["Enable enhanced effects", "Activer les effets améliorés", "Verbesserte Effekte aktivieren", "Activar efectos mejorados", "Attiva effetti migliorati"],
};

type Change = (&'static str, i32);
pub const fn preset(main: [Change; 20], enabled: i32) -> [Change; 41] {
	let mut full = [("",0); 41];
	let mut i = 0;
	while i < main.len() { full[i] = main[i]; i += 1; }
	let mut j = 0;
	while j < ROWS.len() { full[i+j] = (ROWS[j].id, enabled); j += 1; }
	full
}

static MASK: AtomicU32 = AtomicU32::new(u32::MAX);

fn on(o: &PcOptions, id: &str) -> bool {
	o.extra_get(id).and_then(kit::parse).unwrap_or(true)
}

fn mask(o: &PcOptions) -> u32 {
	ALL.iter().enumerate().fold(0, |m,(i, f)| m | ((on(o, f.key) as u32) << i))
}

pub fn init(o: &PcOptions) {
	let was_on = kit::enabled();
	kit::init(o);
	let next = mask(o);
	let old = MASK.swap(next, Relaxed);
	if (was_on && !kit::enabled()) || old & !next & ((1u32 << ALL.len()) - 1) != 0 {
		rac_engine::viewer::wfx::feed::invalidate_choices();
	}
}

pub fn enabled(index: usize) -> bool {
	index < ALL.len() && MASK.load(Relaxed) & (1 << index) != 0
}

fn has(id: &str) -> bool {
	id == kit::KEY || (id.starts_with("wfx_") && ALL.iter().any(|f| f.key == id))
}

pub fn value(o: &PcOptions, id: &str) -> Option<i32> {
	if id == kit::KEY && std::env::var_os("RAC_WFX").is_some() { return Some(kit::enabled() as i32); }
	has(id).then(|| on(o,id) as i32)
}

pub fn apply(o: &mut PcOptions, id: &str, value: i32) -> bool {
	if !has(id) { return false; }
	o.extra_set(id, Some(kit::NAMES[(value > 0) as usize].to_owned()));
	true
}

#[cfg(test)]
mod tests {
	use super::*;
	#[test]
	fn choices_survive_master_switch_and_reload() {
		let mut o = PcOptions::parse("");
		assert!(apply(&mut o, "wfx_storm", 0));
		assert!(apply(&mut o, "weaponfx", 0));
		assert!(!apply(&mut o, "wfx_typo", 1));
		let o = PcOptions::parse(&o.to_text());
		assert_eq!(value(&o, "wfx_storm"), Some(0));
		assert_eq!(value(&o, "weaponfx"), Some(0));
		assert_eq!(mask(&o), ((1 << ALL.len()) - 1) & !2);
		assert_eq!(ROWS.len(), ALL.len()+1);
	}
}
