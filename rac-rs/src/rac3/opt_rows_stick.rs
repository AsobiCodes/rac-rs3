//! [PC] [b23 P5] The Stick dead zone row (Controls tab, Controller section; R&C2 `pc_stickdz.rs` ported: same maths, key `stickdz=small|minimal`, no key = High = retail untouched). The R&C3 game's own per-axis dead zone is assumed to be R&C2's (about 67 of 127 counts) [I, not measured on R&C3]. Original header of the R&C2 file follows.
//! (R&C2 text) The Stick dead zone row. High is
//! retail's rule untouched.
//! The left stick only; the key is
//! `stickdz=small|minimal` in pc_options.txt (read live, so the menu row takes effect on the next pad poll).
use crate::pc_controls::row;
use rac_engine::pcopts::PcOptions;
use rac_engine::ui::{Cost, RowKind, UiRow, UiSection, T5};

const NAMES: [&str; 3] = ["retail", "small", "minimal"];
/// PCSX2's analog sensitivity times the byte range: a push of fraction m gives 1.33 * 127 * m counts.
const COUNTS_PER_UNIT: f32 = 1.33 * 127.0;
/// A count safely past the game's own per-axis dead zone (about 67 of 127, see above): 72.
const LO: f32 = 72.0 / COUNTS_PER_UNIT;
/// From this much throw (largest axis) on, the push is retail's curve unchanged.
const FULL_FROM: f32 = 0.55;
/// The host's noise gate per mode (fraction of the full throw): High (retail), Medium and Low.
const GATE: [f32; 3] = [0.0, 0.12, 0.06];

const DEAD_ZONES: &[T5] = &[crate::opt_rows_atmo::HIGH, crate::opt_rows_atmo::MEDIUM, crate::opt_rows_atmo::LOW];
pub const S_CONTROLLER: T5 = ["Controller", "Manette", "Controller", "Mando", "Controller"];


const PCT: &[T5] = &[crate::opt_rows::OFF, ["10 %"; 5], ["20 %"; 5], ["30 %"; 5], ["40 %"; 5]];

const fn dz_row(id: &'static str, name: T5, tip: T5) -> UiRow {
	row(id, RowKind::Choice, name, tip, PCT, 0, Cost::None, None)
}

const LTIP: T5 = [
	"Ignores a left stick push smaller than this share of its range (walking and menus); the rest is stretched to full. Off = the original pad.",
	"Ignore une pouss\u{e9}e du stick gauche plus petite que cette part de sa course (marche et menus) ; le reste est \u{e9}tir\u{e9} jusqu'au maximum. Non = manette d'origine.",
	"Ignoriert einen kleineren Ausschlag des linken Sticks als diesen Anteil seines Wegs (Laufen und Men\u{fc}s); der Rest wird bis zum Anschlag gestreckt. Aus = Originalpad.",
	"Ignora un empuje del stick izquierdo menor que esta parte de su recorrido (caminar y men\u{fa}s); el resto se estira hasta el m\u{e1}ximo. No = mando original.",
	"Ignora una spinta dello stick sinistro minore di questa parte della corsa (camminare e menu); il resto viene esteso al massimo. No = pad originale.",
];
const RTIP: T5 = [
	"Ignores a right stick push smaller than this share of its range (camera and menus); the rest is stretched to full. Off = the original pad.",
	"Ignore une pouss\u{e9}e du stick droit plus petite que cette part de sa course (cam\u{e9}ra et menus) ; le reste est \u{e9}tir\u{e9} jusqu'au maximum. Non = manette d'origine.",
	"Ignoriert einen kleineren Ausschlag des rechten Sticks als diesen Anteil seines Wegs (Kamera und Men\u{fc}s); der Rest wird bis zum Anschlag gestreckt. Aus = Originalpad.",
	"Ignora un empuje del stick derecho menor que esta parte de su recorrido (c\u{e1}mara y men\u{fa}s); el resto se estira hasta el m\u{e1}ximo. No = mando original.",
	"Ignora una spinta dello stick destro minore di questa parte della corsa (telecamera e menu); il resto viene esteso al massimo. No = pad originale.",
];

pub static ROWS: [UiRow; 4] = [row(
	"stickdz",
	RowKind::Choice,
	["Left stick input filter", "Filtre du stick gauche", "Eingabefilter linker Stick", "Filtro del stick izquierdo", "Filtro stick sinistro"],
	[
		"Filters the left stick before the separate dead zone below. High ignores more drift.",
		"Filtre le stick gauche avant la zone morte s\u{e9}par\u{e9}e ci-dessous. \u{c9}lev\u{e9} ignore davantage de d\u{e9}rive.",
		"Filtert den linken Stick vor der eigenen Totzone darunter. Hoch ignoriert mehr Driften.",
		"Filtra el stick izquierdo antes de la zona muerta separada de abajo. Alta ignora m\u{e1}s deriva.",
		"Filtra lo stick sinistro prima della zona morta separata qui sotto. Alta ignora pi\u{f9} deriva.",
	],
	DEAD_ZONES,
	0,
	Cost::None,
	None,
),
	dz_row(
		crate::pad_dz::LEFT,
		["Left stick dead zone", "Zone morte stick gauche", "Totzone linker Stick", "Zona muerta stick izquierdo", "Zona morta stick sinistro"],
		LTIP,
	),
	dz_row(
		crate::pad_dz::RIGHT,
		["Right stick dead zone", "Zone morte stick droit", "Totzone rechter Stick", "Zona muerta stick derecho", "Zona morta stick destro"],
		RTIP,
	),
	crate::ru_rumble::ROW,
];

/// The row value in `o`: 0 High (retail), 1 Medium, 2 Low.
pub fn mode(o: &PcOptions) -> i32 {
	o.extra_get("stickdz").map_or(0, |v| NAMES.iter().position(|n| v.trim().eq_ignore_ascii_case(n)).unwrap_or(0)) as i32
}

/// The Controls tab's Controller section.
pub fn section() -> UiSection {
	UiSection { title: S_CONTROLLER, rows: &ROWS }
}

/// `opt_rows::value` hook: None = not this row.
pub fn value(o: &PcOptions, id: &str) -> Option<i32> {
	match id {
		"stickdz" => Some(mode(o)),
		crate::pad_dz::LEFT | crate::pad_dz::RIGHT => Some(crate::pad_dz::idx(o, id)),
		crate::ru_rumble::KEY => Some(crate::ru_rumble::idx(o)),
		_ => None,
	}
}

/// `opt_rows::apply` hook: false = not this row.
pub fn apply_row(o: &mut PcOptions, id: &str, v: i32) -> bool {
	if id == crate::pad_dz::LEFT || id == crate::pad_dz::RIGHT {
		crate::pad_dz::set(o, id, v);
		return true;
	}
	if id == crate::ru_rumble::KEY {
		crate::ru_rumble::set(o, v);
		return true;
	}
	if id != "stickdz" {
		return false;
	}
	apply(o, v);
	true
}

/// Writes the row into `o`.
pub fn apply(o: &mut PcOptions, v: i32) {
	let m = v.clamp(0, 2) as usize;
	o.extra_set("stickdz", (m != 0).then(|| NAMES[m].to_string()));
}

/// `rac_engine::input::pad::set_left_stick` hook: the left stick of an XInput report `(x, y)` and the radial gate (retail's) in, the
/// vector and the gate to give the byte conversion out.
pub fn left_stick(x: i16, y: i16, retail_gate: f32) -> ((i16, i16), f32) {
	left_stick_mode(x, y, retail_gate, mode(&crate::options::get()) as u8)
}

fn left_stick_mode(x: i16, y: i16, retail_gate: f32, mode: u8) -> ((i16, i16), f32) {
	let g = GATE[mode.min(2) as usize];
	if g == 0.0 {
		return ((x, y), retail_gate);
	}
	let (fx, fy) = (x as f32 / 32767.0, y as f32 / 32767.0);
	if (fx * fx + fy * fy).sqrt() <= g {
		return ((0, 0), 0.0);
	}
	let m = fx.abs().max(fy.abs());
	let k = lift(m, g) / m;
	let s = |v: f32| (v * k * 32767.0).round().clamp(-32767.0, 32767.0) as i16;
	((s(fx), s(fy)), 0.0)
}

/// A push `m` past the gate `g` as the game should see it: from `LO` at the gate, linear up to retail's value at `FULL_FROM`.
fn lift(m: f32, g: f32) -> f32 {
	if m >= FULL_FROM {
		m
	} else {
		LO + (FULL_FROM - LO) * ((m - g).max(0.0) / (FULL_FROM - g))
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn high_is_retail_untouched() {
		assert_eq!(left_stick_mode(1234, -20000, 7849.0, 0), ((1234, -20000), 7849.0));
	}

	/// Inside the gate the stick is centred; a lifted push clears the game's own dead zone (about 67 counts per axis) and never lowers one.
	#[test]
	fn deadzone_row_effect() {
		for mode in [1u8, 2] {
			let g = GATE[mode as usize];
			assert_eq!(left_stick_mode((g * 32767.0 * 0.9) as i16, 0, 7849.0, mode), ((0, 0), 0.0), "inside the gate: centred");
			let ((x, _), gate) = left_stick_mode((g * 32767.0 * 1.2) as i16, 0, 7849.0, mode);
			assert_eq!(gate, 0.0);
			let byte = 0x80 as f32 + x as f32 / 32767.0 * 1.33 * 127.0;
			assert!(byte - 128.0 > 67.0, "mode {mode}: the game sees a push past its dead zone ({byte})");
			assert_eq!(left_stick_mode(20000, 0, 7849.0, mode), ((20000, 0), 0.0), "from 55 % on the retail curve");
		}
		// Retail (High) swallows a push the Low mode passes: 8 % of the throw is inside the retail gate (7849 / 32767 = 24 %).
		let p = (0.08 * 32767.0) as i16;
		assert_eq!(left_stick_mode(p, 0, 7849.0, 0), ((p, 0), 7849.0));
		assert!(left_stick_mode(p, 0, 7849.0, 2).0 .0 > 0);
	}

	#[test]
	fn the_row_is_wired() {
		let mut o = PcOptions::parse("stickdz=small\n");
		assert_eq!(value(&o, "stickdz"), Some(1));
		assert!(apply_row(&mut o, "stickdz", 2));
		assert_eq!(value(&o, "stickdz"), Some(2));
		assert!(!apply_row(&mut o, "fire", 1) && value(&o, "fire").is_none());
		assert_eq!(section().rows[0].id, "stickdz");
		assert!(crate::opt_rows::all().any(|r| r.id == "stickdz"));
	}

	#[test]
	fn the_key_round_trips() {
		let mut o = PcOptions::parse("");
		assert_eq!(mode(&o), 0);
		apply(&mut o, 2);
		assert_eq!((mode(&o), o.extra_get("stickdz")), (2, Some("minimal")));
		apply(&mut o, 0);
		assert!(o.extra_get("stickdz").is_none());
	}
}
