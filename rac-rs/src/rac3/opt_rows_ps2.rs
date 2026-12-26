//! [PC] The row "PS2 picture (F1)": how finely the console's own picture is drawn (engine gsfine, `choice.rs`: key `ps2pic`, the card's memory
//! decides until the player does). It stands under the Picture row, whose text names F1; no preset touches it.
use crate::opt_rows::{row, t, CH};
use rac_engine::gsfine::choice;
use rac_engine::pcopts::PcOptions;
use rac_engine::ui::{Cost, UiRow};

pub static ROWS: [UiRow; 1] = [ROW];
pub const ROW: UiRow = row(
	choice::KEY,
	CH,
	["PS2 picture (F1)", "Image PS2 (F1)", "PS2-Bild (F1)", "Imagen de PS2 (F1)", "Immagine PS2 (F1)"],
	[
		"How sharp the PS2 picture under F1 is. Original draws it as the PS2 did. 2x and 4x draw the same picture with finer pixels; 4x needs about 0.5 GB of graphics memory while it is shown.",
		"Netteté de l'image PS2 sous F1. Original la dessine comme la PS2. 2x et 4x dessinent la même image avec des pixels plus fins ; 4x prend environ 0,5 Go de mémoire graphique tant qu'elle est affichée.",
		"Wie scharf das PS2-Bild unter F1 ist. Original zeichnet es wie die PS2. 2x und 4x zeichnen dasselbe Bild mit feineren Pixeln; 4x braucht etwa 0,5 GB Grafikspeicher, solange es zu sehen ist.",
		"Nitidez de la imagen de PS2 con F1. Original la dibuja como la PS2. 2x y 4x dibujan la misma imagen con píxeles más finos; 4x usa unos 0,5 GB de memoria gráfica mientras se muestra.",
		"Nitidezza dell'immagine PS2 con F1. Originale la disegna come la PS2. 2x e 4x disegnano la stessa immagine con pixel più fini; 4x usa circa 0,5 GB di memoria grafica finché è visibile.",
	],
	&[["Original", "Original", "Original", "Original", "Originale"], t("2x"), t("4x")],
	2,
	Cost::Medium,
	None,
);

/// `opt_rows::value` hook: None = not this row.
pub fn value(o: &PcOptions, id: &str) -> Option<i32> {
	(id == choice::KEY).then(|| choice::from_opts(o))
}

/// `opt_rows::apply` hook: false = not this row.
pub fn apply(o: &mut PcOptions, id: &str, v: i32) -> bool {
	if id != choice::KEY {
		return false;
	}
	choice::write(o, v);
	true
}

/// The first value of a row that is found out on this PC ("Reset to default" sets it).
pub fn start_value(id: &str) -> Option<i32> {
	if id == choice::KEY { Some(choice::first()) } else { rac_engine::viewer::upscale_choice::start_value(id) }
}
