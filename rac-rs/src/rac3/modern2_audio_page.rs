//! [PC] [b23 P1] The Modern 2.0 Audio / Visual page, pure builder (rows from modern2_audio.rs `Facts`; the shell is the Options list's).
use crate::modern2_audio::{Facts, MAX};
use crate::modern2_optlist_page::{word, OPTIONS_ID, ROWS as OPT_ROWS};
use crate::modern2_pause::{self, Look};
use crate::pause_root::Facts as Root;
use rac_engine::ui::kit::page::{PageRow, PageScreen, Panel};
use rac_engine::ui::T5;

pub const LABELS: [T5; 7] = [
	["Sound", "Son", "Ton", "Sonido", "Audio"],
	["Subtitles", "Sous-titres", "Untertitel", "Subt\u{ed}tulos", "Sottotitoli"],
	["Music volume", "Volume de la musique", "Musiklautst\u{e4}rke", "Volumen de la m\u{fa}sica", "Volume musica"],
	["Effects volume", "Volume des effets", "Effektlautst\u{e4}rke", "Volumen de efectos", "Volume effetti"],
	["16:9 (widescreen)", "16:9 (grand \u{e9}cran)", "16:9 (Breitbild)", "16:9 (panor\u{e1}mico)", "16:9 (widescreen)"],
	["Helpdesk text", "Texte du Helpdesk", "Helpdesk-Text", "Texto del Helpdesk", "Testo Helpdesk"],
	["Helpdesk voice", "Voix du Helpdesk", "Helpdesk-Stimme", "Voz del Helpdesk", "Voce Helpdesk"],
];
pub const CAPTION: T5 = ["Audio / Visual", "Audio / Vid\u{e9}o", "Audio / Video", "Audio / V\u{ed}deo", "Audio / Video"];
pub const TOGGLE: T5 = ["Toggle", "Changer", "Wechseln", "Cambiar", "Cambia"];
const STEREO: T5 = ["Stereo", "St\u{e9}r\u{e9}o", "Stereo", "Est\u{e9}reo", "Stereo"];
const MONO: T5 = ["Mono", "Mono", "Mono", "Mono", "Mono"];
const ON: T5 = ["On", "Oui", "An", "S\u{ed}", "S\u{ec}"];
const OFF: T5 = ["Off", "Non", "Aus", "No", "No"];

pub fn percent(v: u32) -> String {
	format!("{} %", v.min(MAX) * 100 / MAX)
}

/// The seven rows, the cursor row selected.
pub fn rows(f: &Facts, lang: usize) -> Vec<PageRow> {
	let on = |b: bool| word(if b { &ON } else { &OFF }, lang);
	let bar = |v: u32| Some(v.min(MAX) as f32 / MAX as f32);
	let vals = [
		(word(if f.stereo { &STEREO } else { &MONO }, lang), None),
		(on(f.subtitles), None),
		(percent(f.music), bar(f.music)),
		(percent(f.effects), bar(f.effects)),
		(on(f.wide), None),
		(on(f.help_text), None),
		(on(f.help_voice), None),
	];
	vals.into_iter().enumerate().map(|(i, (value, bar))| PageRow { label: word(&LABELS[i], lang), value, bar, selected: i == f.cur, ..Default::default() }).collect()
}

pub fn page(root: &Root, f: &Facts, look: Look) -> PageScreen {
	let lang = look.lang;
	let mut screen = modern2_pause::branch(root, look, OPTIONS_ID, true);
	screen.hints[0].text = word(&TOGGLE, lang);
	let _ = OPT_ROWS;
	PageScreen { panel: Panel::Rows { caption: word(&CAPTION, lang), rows: rows(f, lang) }, ..screen }
}
