//! [PC] [b19 M] R&C3's Fur, Fur style, Metal and Metal reflections rows (parity P3): R&C2's rows, texts, keys and defaults
//! (rac2/modern_rows.rs `fur` / `furstyle`, rac2/modern_rows_metal.rs `metal` / `metal_reflect`; = R&C1's). Fur on Ratchet:
//! fur.rs / fur_armor.rs; metal surfaces: metal_mat.rs. Keys `fur=0..3` (no key = High on R&C3, `FUR_DEFAULT`), `furstyle` (no key = Soft), `metal=on|off`
//! (no key = Off), `metal_reflect=0..100` (no key = 75), `metal_detail` (engine metal_detail.rs). `fill` = the Graphics verdict part
//! (options.rs `verdict`), `init` = the engine's metal statics (options.rs `apply`).
use crate::opt_rows::{row, slider, CH, NO};
use crate::opt_rows_atmo::{LIGHT, Q4};
use rac_engine::gfx::Graphics;
use rac_engine::pcopts::PcOptions;
use rac_engine::ui::{Cost, UiRow, T5};
use rac_engine::viewer::metal_detail::{self, Detail};

const FUR_STYLES: &[T5] = &[["Soft", "Doux", "Weich", "Suave", "Morbido"], ["Fluffy", "Duveteux", "Flauschig", "Esponjoso", "Soffice"]];

/// Same initial quality as R&C1 and R&C2. Existing explicit Off is preserved.
pub const FUR_DEFAULT: u8 = 3;

pub const FUR: UiRow = row(
	"fur",
	CH,
	["Fur", "Fourrure", "Fell", "Pelo", "Pelo"],
	[
		"Fur shading for Ratchet. Off is the original look.",
		"Ombrage de la fourrure de Ratchet. Avec Non, c'est l'aspect d'origine.",
		"Fell-Schattierung f\u{fc}r Ratchet. Aus ist der Originallook.",
		"Sombreado del pelo de Ratchet. Con No se mantiene el aspecto original.",
		"Ombreggiatura del pelo di Ratchet. Con No resta l'aspetto originale.",
	],
	Q4,
	FUR_DEFAULT as i32,
	Cost::Low, // R&C1 rac1/modern_menu/costs.rs FUR
	LIGHT,
);

pub const FURSTYLE: UiRow = row(
	"furstyle",
	CH,
	["Fur style", "Style de fourrure", "Fellstil", "Estilo de pelo", "Stile del pelo"],
	[
		"Two looks for the fur: Soft or Fluffy.",
		"Deux aspects pour la fourrure : Doux ou Duveteux.",
		"Zwei Looks f\u{fc}r das Fell: Weich oder Flauschig.",
		"Dos aspectos para el pelo: Suave o Esponjoso.",
		"Due aspetti per il pelo: Morbido o Soffice.",
	],
	FUR_STYLES,
	1, // these defaults = a new player's file (install_start.rs `FIRST`)
	Cost::None,
	LIGHT,
);

/// No row on the page: on and off give the same picture. The key stays in the file
/// and does nothing: metal is always on (`init`).
pub const METAL: UiRow = row(
	"metal",
	CH,
	["Metal", "M\u{e9}tal", "Metall", "Metal", "Metallo"],
	[
		"Shiny metal: it mirrors the sky and the scene and gets sharp highlights. Off is the original look.",
		"M\u{e9}tal brillant : reflets du ciel et de la sc\u{e8}ne, et brillances nettes. Avec Non, c'est l'aspect d'origine.",
		"Gl\u{e4}nzendes Metall: Spiegelungen von Himmel und Szene und scharfe Glanzlichter. Aus ist der Originallook.",
		"Metal brillante: reflejos del cielo y de la escena, y brillos n\u{ed}tidos. Con No se mantiene el aspecto original.",
		"Metallo lucido: riflessi del cielo e della scena, e luci nitide. Con No resta l'aspetto originale.",
	],
	Q4,
	3,
	Cost::High, // R&C1's measured level (rac1/modern_menu/costs.rs METAL)
	LIGHT,
);

/// No row on the page: with the new light nothing on the screen reads the number. The key stays in the file.
pub const METAL_REFLECT: UiRow = row(
	"metal_reflect",
	slider(0, 100, 5, "%"),
	["Metal reflections", "Reflets du m\u{e9}tal", "Metallspiegelung", "Reflejos del metal", "Riflessi del metallo"],
	[
		"How strongly metal mirrors the sky and the scene. 100% = the full shiny look; lower = more matte; 0% = no reflections. Highlights from lights stay.",
		"Intensit\u{e9} des reflets du ciel et de la sc\u{e8}ne sur le m\u{e9}tal. 100 % = tout l'effet brillant ; moins = plus mat ; 0 % = aucun reflet. Les brillances des lumi\u{e8}res restent.",
		"Wie stark Metall Himmel und Szene spiegelt. 100 % = voller Glanz; weniger = matter; 0 % = keine Spiegelung. Glanzlichter von Lampen bleiben.",
		"Cu\u{e1}nto refleja el metal el cielo y la escena. 100 % = todo el brillo; menos = m\u{e1}s mate; 0 % = sin reflejos. Los brillos de las luces se mantienen.",
		"Quanto il metallo riflette cielo e scena. 100% = tutto l'effetto lucido; meno = pi\u{f9} opaco; 0% = nessun riflesso. Le luci nitide restano.",
	],
	NO,
	100,
	Cost::None,
	None,
);

/// The Graphics page's section of these rows (modern_menu.rs).
pub static ROWS: [UiRow; 4] = [FUR, FURSTYLE, METAL, METAL_REFLECT];

/// Only show fur settings with known body masks. Unknown textures stay bare.
pub static SHOWN: [UiRow; 4] = [crate::opt_rows_fire::FIRE, crate::opt_rows_fire::SMOKE, FUR, FURSTYLE];

/// Preset values (R&C2's modern_menu.rs LOW / MEDIUM / HIGH for these rows; High = every row on its highest value).
pub const PRESET_LOW: [(&str, i32); 2] = [("fur", 0), ("furstyle", 0)];
pub const PRESET_MEDIUM: [(&str, i32); 2] = [("fur", 1), ("furstyle", 0)];
pub const PRESET_HIGH: [(&str, i32); 2] = [("fur", 3), ("furstyle", 1)];

/// R&C1's Metal reflection detail default: High = the floor reflection at 1/4 of the render size per axis.
pub const DETAIL_DEFAULT: Detail = Detail::High;

/// The Low..High row value the saved detail gives.
pub fn saved_ui_value() -> i32 {
	metal_detail::get().ui().clamp(0, 2) + 1
}

pub fn metal_on(o: &PcOptions) -> bool {
	o.extra_get("metal").is_some_and(|v| v.trim().eq_ignore_ascii_case("on"))
}

pub fn reflect(o: &PcOptions) -> u8 {
	o.metal_reflect.map_or(rac_engine::metal_option::REFLECT_DEFAULT, |v| v.min(100) / 5 * 5)
}

fn fur_level(o: &PcOptions) -> u8 {
	o.fur.unwrap_or(FUR_DEFAULT).min(3)
}

/// The engine's live Metal statics from the file (options.rs `apply`).
pub fn init(o: &PcOptions) {
	metal_detail::init(o, DETAIL_DEFAULT);
	rac_engine::metal_option::set(true); // no row: an old "off" in the file could not be taken back
	rac_engine::metal_option::set_reflect(reflect(o));
}

/// These rows' part of the Graphics verdict (fur needs Lighting Enhanced: the engine's furfx checks `enhanced()` itself).
pub fn fill(g: Graphics, o: &PcOptions) -> Graphics {
	Graphics { fur_q: fur_level(o), fur_long: o.furstyle.unwrap_or(false), ..g }
}

pub fn value(o: &PcOptions, id: &str) -> Option<i32> {
	Some(match id {
		"fur" => fur_level(o) as i32,
		"furstyle" => o.furstyle.unwrap_or(false) as i32,
		"metal" => if !metal_on(o) { 0 } else if rac_engine::devtune::f32("metal_planar", 1.0) <= 0.0 { 3 } else { saved_ui_value() },
		"metal_reflect" => reflect(o) as i32,
		_ => return None,
	})
}

pub fn apply(o: &mut PcOptions, id: &str, v: i32) -> bool {
	match id {
		"fur" => o.fur = Some(v.clamp(0, 3) as u8),
		"furstyle" => o.furstyle = Some(v != 0),
		"metal" => {
			if v > 0 && rac_engine::devtune::f32("metal_planar", 1.0) > 0.0 {
				metal_detail::set_from_ui(o, Detail::from_ui(v.clamp(1, 3) - 1));
			}
			o.extra_set("metal", Some(if v > 0 { "on" } else { "off" }.to_string()));
		}
		"metal_reflect" => o.metal_reflect = Some((v.clamp(0, 100) / 5 * 5) as u8),
		_ => return false,
	}
	true
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn fx_rows_new_file_and_round_trip() {
		let mut o = PcOptions::parse("");
		assert_eq!(["fur", "furstyle", "metal", "metal_reflect"].map(|id| value(&o, id)), [Some(3), Some(0), Some(0), Some(75)]);
		let g = fill(Graphics::CLASSIC, &o);
		assert!(g.fur_q == 3 && !g.fur_long);
		assert!(apply(&mut o, "fur", 0) && fill(Graphics::CLASSIC, &o).fur_q == 0);
		assert!(apply(&mut o, "fur", 1) && apply(&mut o, "furstyle", 1) && apply(&mut o, "metal", 1) && apply(&mut o, "metal_reflect", 42));
		assert_eq!(["fur", "furstyle", "metal", "metal_reflect"].map(|id| value(&o, id)), [Some(1), Some(1), Some(1), Some(40)]);
		assert_eq!(o.extra_get("metal_detail"), Some("low"));
		assert!(apply(&mut o, "metal", 0) && !metal_on(&o));
		assert!(!apply(&mut o, "fog", 1) && value(&o, "fog").is_none());
		for p in [&PRESET_LOW, &PRESET_MEDIUM, &PRESET_HIGH] {
			assert!(p.iter().all(|(id, _)| ROWS.iter().any(|r| r.id == *id)));
		}
	}
}
