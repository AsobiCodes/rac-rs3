//! [PC] [b19 S] R&C3's ground rows (parity P3; R&C2 rac2/modern_rows_snow.rs, modern_rows_detail.rs, modern_rows_crater.rs: same
//! texts, keys, values and defaults): Graphics "Snow & sand" (key `snow`, Off / Low / Medium / High, default High; engine
//! snow_option; on R&C3 the sand of rac3/ground.rs), Graphics "Surface detail" (key `surfdetail`, Off / Detail / Detail + Bump,
//! default Detail + Bump, needs Lighting Enhanced; engine detail_option) and Game "Craters" (key `cratercoll`, On by default, greyed
//! while Snow & sand is Off; engine ground_tune; the collision is rac3/crater_coll.rs). Presets as R&C2's.
use crate::opt_rows::{row, CH, NO, OFF, TOG};
use crate::opt_rows_atmo::{LIGHT, Q4};
use rac_engine::detail_option;
use rac_engine::pcopts::PcOptions;
use rac_engine::ui::{Cost, UiRow, UiSection, T5};

pub const SNOW: UiRow = row(
	"snow",
	CH,
	["Sand", "Sable", "Sand", "Arena", "Sabbia"],
	[
		"Footprints and dust in sand. Off restores the original ground.",
		"Empreintes et poussière dans le sable. Non rétablit le sol d’origine.",
		"Fußspuren und Staub im Sand. Aus zeigt den ursprünglichen Boden.",
		"Huellas y polvo en la arena. Desactiva esta opción para ver el suelo original.",
		"Impronte e polvere nella sabbia. No ripristina il terreno originale.",
	],
	Q4,
	3,
	Cost::Low,
	None,
);

const SURF: &[T5] = &[
	OFF,
	["Detail", "D\u{e9}tail", "Detail", "Detalle", "Dettaglio"],
	["Detail + Bump", "D\u{e9}tail + relief", "Detail + Relief", "Detalle + relieve", "Dettaglio + rilievo"],
];

pub const DETAIL: UiRow = row(
	"surfdetail",
	CH,
	["Surface detail", "D\u{e9}tail des surfaces", "Oberfl\u{e4}chendetail", "Detalle de superficies", "Dettaglio superfici"],
	[
		"Fine grain and relief on walls and floors. Off is the original look.",
		"Grain fin et relief sur les murs et les sols. Avec Non, c'est l'aspect d'origine.",
		"Feine K\u{f6}rnung und Relief auf W\u{e4}nden und B\u{f6}den. Aus ist das Originalbild.",
		"Grano fino y relieve en paredes y suelos. Con No se mantiene el aspecto original.",
		"Grana fine e rilievo su pareti e pavimenti. Con No resta l'aspetto originale.",
	],
	SURF,
	detail_option::MAX as i32,
	Cost::Low,
	LIGHT, // drawn only with Lighting Enhanced (engine viewer/detailfx.rs `uniform`)
);

/// The Graphics section's rows.
pub static ROWS: [UiRow; 2] = [SNOW, DETAIL];

pub const ID_CRATERS: &str = "cratercoll";

pub const S_TERRAIN: T5 = ["Terrain", "Terrain", "Gelände", "Terreno", "Terreno"];

/// Out of the menu while R&C3 digs no craters (`init`); back into page.rs `PLAY` and opt_rows.rs with them.
#[allow(dead_code)]
pub static CRATERS: [UiRow; 1] = [row(
	ID_CRATERS,
	TOG,
	["Craters", "Crat\u{e8}res", "Krater", "Cr\u{e1}teres", "Crateri"],
	[
		"A crater an explosion digs in sand or dirt is real ground: you and the enemies step down into it. Off keeps craters a picture only. Requires Sand.",
		"Un crat\u{e8}re creus\u{e9} par une explosion dans le sable ou la terre est un vrai sol : vous et les ennemis y descendez. Avec Non, les crat\u{e8}res ne sont qu'une image. Demande Sable activ\u{e9}.",
		"Ein Krater, den eine Explosion in Sand oder Erde gr\u{e4}bt, ist echter Boden: Du und die Gegner steigt hinein. Aus l\u{e4}sst Krater nur ein Bild sein. Braucht Sand an.",
		"Un cr\u{e1}ter que abre una explosi\u{f3}n en la arena o la tierra es suelo real: t\u{fa} y los enemigos bajan a \u{e9}l. No deja los cr\u{e1}teres solo como imagen. Necesita Arena activado.",
		"Un cratere scavato da un'esplosione nella sabbia o nella terra \u{e8} terreno vero: tu e i nemici ci scendete. No lascia i crateri solo come immagine. Richiede Sabbia attivo.",
	],
	NO,
	1,
	Cost::None,
	None,
)];

/// The Game tab's section of the Craters row.
pub fn section() -> UiSection {
	UiSection { title: S_TERRAIN, rows: &CRATERS }
}

/// Presets (R&C2's): Low = Snow Low + Surface Off, Medium = Medium + Detail, High = High + Detail + Bump. Craters is not in them.
pub const PRESET_LOW: [(&str, i32); 2] = [("snow", 1), ("surfdetail", 0)];
pub const PRESET_MEDIUM: [(&str, i32); 2] = [("snow", 2), ("surfdetail", 1)];
pub const PRESET_HIGH: [(&str, i32); 2] = [("snow", 3), ("surfdetail", 2)];

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
static NO_SAND: AtomicBool = AtomicBool::new(false);
static NO_CRATERS: AtomicBool = AtomicBool::new(false);

pub fn level_dim(dead: bool) {
	NO_SAND.store(dead, Relaxed);
	rac_engine::ui::live::set_dim(ID_CRATERS, dead || NO_CRATERS.load(Relaxed));
}

/// Greys Craters while it does nothing (Snow & sand Off or `craters=off`).
pub fn refresh_dim(o: &PcOptions) {
	let off = rac_engine::ground_tune::coll_dim(o);
	NO_CRATERS.store(off, Relaxed);
	rac_engine::ui::live::set_dim(ID_CRATERS, off || NO_SAND.load(Relaxed));
}

/// Options load (options.rs `apply`): the engine's live levels from the file.
pub fn init(o: &PcOptions) {
	rac_engine::snow_option::init(o);
	detail_option::init(o);
	rac_engine::ground_tune::init(o);
	// RAC_TUNE craters=1 = back.
	rac_engine::ground_tune::forbid_craters(rac_engine::devtune::f32("craters", 0.) < 0.5);
	refresh_dim(o);
}

/// `get` of the rows (opt_rows.rs); None = not one of them.
pub fn value(o: &PcOptions, id: &str) -> Option<i32> {
	match id {
		"snow" => Some(rac_engine::snow_option::from_opts(o) as i32),
		detail_option::KEY => Some(detail_option::from_opts(o) as i32),
		ID_CRATERS => Some(rac_engine::ground_tune::coll_setting(o) as i32),
		_ => None,
	}
}

/// `set` of the rows (opt_rows.rs); false = not one of them.
pub fn apply(o: &mut PcOptions, id: &str, v: i32) -> bool {
	match id {
		"snow" => {
			rac_engine::snow_option::set_from_ui(o, v);
			refresh_dim(o);
		}
		detail_option::KEY => {
			detail_option::set_from_ui(o, v);
		}
		ID_CRATERS => {
			rac_engine::ground_tune::set_coll_from_ui(o, v != 0);
		}
		_ => return false,
	}
	true
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn ground_rows_default_and_round_trip() {
		let mut o = PcOptions::parse("");
		assert_eq!((value(&o, "snow"), value(&o, "surfdetail"), value(&o, ID_CRATERS)), (Some(3), Some(2), Some(1)));
		assert!(apply(&mut o, "snow", 1) && value(&o, "snow") == Some(1));
		assert!(apply(&mut o, "surfdetail", 0) && o.extra_get("surfdetail") == Some("off"));
		assert!(apply(&mut o, ID_CRATERS, 0) && o.extra_get("cratercoll") == Some("off"));
		let back = PcOptions::parse(&o.to_text());
		assert_eq!((value(&back, "snow"), value(&back, "surfdetail"), value(&back, ID_CRATERS)), (Some(1), Some(0), Some(0)));
		assert!(!apply(&mut o, "fire", 1) && value(&o, "fire").is_none());
		assert_eq!((ROWS[0].id, ROWS[1].id, CRATERS[0].id), ("snow", "surfdetail", ID_CRATERS));
	}

	#[test]
	fn ground_craters_grey_while_snow_is_off() {
		init(&PcOptions::parse("snow=off\n"));
		assert!(rac_engine::ui::live::dim(ID_CRATERS));
		init(&PcOptions::parse(""));
		assert!(rac_engine::ui::live::dim(ID_CRATERS), "no craters in R&C3 for now");
	}
}
