//! [PC] [b31 L10N] The game's language for the Modern pages. R&C3 keeps its language byte in the saved option block at
//! 0x143a07 [C: the front end's movie call `lbu a3, 0x3a07(0x140000)` passes it as the PSS audio track, 0 English, 2 French,
//! 3 German, 4 Spanish, 5 Italian, movie.rs `Request::lang`; the same block as modern2_audio.rs SETTINGS, below level data]. The
//! game thread samples it once a field (pause_root.rs `field`), the window thread reads it (`lang()`: 0 English, 1 French, 2 German,
//! 3 Spanish, 4 Italian = the order of every `T5`). Test switch: env RAC3_LANG=0..4 forces the page language (retail texts stay).
use std::sync::atomic::{AtomicUsize, Ordering};

/// The language byte of the option block.
pub const BYTE: u32 = 0x14_3a07;
static LANG: AtomicUsize = AtomicUsize::new(0);

/// The page language index for the retail byte (unknown values: English).
pub fn index(b: u8) -> usize {
	match b {
		2 => 1,
		3 => 2,
		4 => 3,
		5 => 4,
		_ => 0,
	}
}

/// Game thread, once a field.
pub fn sample(ram: &[u8]) {
	let l = forced().unwrap_or_else(|| ram.get(BYTE as usize).copied().map_or(0, index));
	LANG.store(l, Ordering::Relaxed);
}

fn forced() -> Option<usize> {
	std::env::var("RAC3_LANG").ok().and_then(|v| v.trim().parse::<usize>().ok()).map(|l| l.min(4))
}

/// The language of the Modern pages (0..=4).
pub fn lang() -> usize {
	LANG.load(Ordering::Relaxed)
}

/// One of five words in the page language.
pub fn word(t: &[&str; 5]) -> String {
	t[lang().min(4)].to_string()
}

pub const LV: [&str; 5] = ["LV", "NIV", "STF", "NV", "LIV"];
pub const FOUND: [&str; 5] = ["FOUND:", "TROUVES :", "GEFUNDEN:", "HALLADOS:", "TROVATI:"];
pub const REMAIN: [&str; 5] = ["REMAIN:", "RESTANTS :", "REST:", "QUEDAN:", "RIMASTI:"];
pub const USED: [&str; 5] = ["USED:", "UTILISES :", "BENUTZT:", "USADOS:", "USATI:"];
pub const NOT_IN_RING: [&str; 5] = ["Not in ring 1", "Pas dans l'anneau 1", "Nicht in Ring 1", "No está en el anillo 1", "Non nell'anello 1"];
pub const RING_SLOT: [&str; 5] = ["Ring 1, slot", "Anneau 1, case", "Ring 1, Platz", "Anillo 1, hueco", "Anello 1, posto"];

/// [b31 LA] A retail message text of any language as a string. The PAL text bank writes an accented letter as the prefix byte 0x80 and
/// a code byte (German "R\x80\x36stung" = Rüstung, French "\x80'teindre" = éteindre [C cold German run la_ds2 text bank]). [b159 P12d-2]
/// The table holds every code the five PAL banks use [C read from the words around them, 13,246 texts], the same in every menu style
/// (only 0x01, 0x3a [I]; 0x05 / 0x09 could be the other pair of quotes: one place); an unknown code shows "?". Other bytes: printable
/// ASCII as is, control bytes dropped. The caller splits at its own separators (0x01) first.
pub fn accent(code: u8) -> char {
	match code {
		0x20 => '\u{e0}',
		0x27 => '\u{e9}',
		0x31 => '\u{f4}',
		0x23 => '\u{e4}',
		0x32 => '\u{f6}',
		0x36 => '\u{fc}',
		0x0e => '\u{c4}',
		0x1e => '\u{dc}',
		0x1f => '\u{df}',
		// [b159 P12d-2] these 20 were known under Modern 3.0 only
		0x02 => '\u{a1}', 0x07 => '\u{b0}', 0x0a => '\u{bf}', 0x0b => '\u{c0}',
		0x11 => '\u{c9}', 0x13 => '\u{cc}', 0x14 => '\u{cd}', 0x1b => '\u{d9}',
		0x21 => '\u{e1}', 0x26 => '\u{e8}', 0x28 => '\u{ea}', 0x2a => '\u{ec}',
		0x2b => '\u{ed}', 0x2e => '\u{f1}', 0x2f => '\u{f2}', 0x30 => '\u{f3}',
		0x33 => '\u{f9}', 0x34 => '\u{fa}', 0x3b => '\u{2019}', 0x3e => '\u{2026}',
		// [b159 P12d-2] and these were missing everywhere. 0x01 = a narrow space before "!" / ":" (a plain one: the page fonts have no U+2009)
		0x01 => ' ',
		0x03 => '\u{a9}', 0x04 => '\u{aa}', 0x05 => '\u{ab}', 0x06 => '\u{ae}', 0x08 => '\u{ba}', 0x09 => '\u{bb}',
		0x0c => '\u{c1}', 0x0d => '\u{c2}', 0x0f => '\u{c7}', 0x10 => '\u{c8}', 0x12 => '\u{ca}', 0x15 => '\u{ce}',
		0x16 => '\u{cf}', 0x17 => '\u{d1}', 0x18 => '\u{d3}', 0x19 => '\u{d4}', 0x1a => '\u{d6}', 0x1c => '\u{da}',
		0x1d => '\u{db}', 0x22 => '\u{e2}', 0x24 => '\u{e7}', 0x29 => '\u{eb}', 0x2c => '\u{ee}', 0x2d => '\u{ef}',
		0x35 => '\u{fb}', 0x37 => '\u{152}', 0x38 => '\u{153}', 0x3a => '\u{2018}', 0x3c => '\u{201c}', 0x3d => '\u{201d}',
		_ => '?',
	}
}

/// [b159 P12c-1] `accent` for a reader that takes a text whole or not at all: an unknown letter is a gap, never a reason to drop the page.
pub fn letter(code: u8) -> char {
	match accent(code) {
		'?' => ' ',
		c => c,
	}
}

/// The text of `b` (see `accent`).
pub fn text(b: &[u8]) -> String {
	chars(b, false)
}

/// [b73 M2] The one reader of R&C3's text bytes (`text`, pause_root.rs `decode`, the vendor's `label`): printable ASCII, 0x80 + a
/// code byte = an accented letter (`accent`), a run of 0x01 = one space (the bank separates sentences / paragraphs with 0x01 0x01:
/// "...electricity.\x01\x01Lock on mod enabled" [C save RAM 0x228f9cb, b73 U]; dropped, the Weapons page and the vendor joined
/// "enabledThe"), `glyphs`: R&C2's font glyph bytes too; every other control byte dropped. Not trimmed.
pub fn chars(b: &[u8], glyphs: bool) -> String {
	plain(&crate::kbm_prompts::description(b,crate::kbm_prompts::keyboard()), glyphs)
}

/// The word of a button at `at`: our pages draw the key or pad symbol themselves, so the one in the game's text goes, on every key
/// layout and on the pad ("E MISSIONS" beside the key F). A text the prompts already spelled is read from its original.
pub fn button(ram: &[u8], at: u32) -> Option<String> {
	let raw = || {
		let b = ram.get(at as usize..)?;
		b.get(..b.iter().take(512).position(|&x| x == 0)?)
	};
	Some(button_word(crate::kbm_prompts::prompt_original(ram, at).or_else(raw)?))
}

fn button_word(b: &[u8]) -> String {
	// `plain` drops the symbols' bytes; the letter codes after 0x80 stay whole.
	plain(b, false).split_whitespace().collect::<Vec<_>>().join(" ")
}

fn plain(b: &[u8], glyphs: bool) -> String {
	let mut s = String::new();
	let mut it = b.iter().copied();
	while let Some(c) = it.next() {
		match c {
			0x20..=0x7e => s.push(c as char),
			0x80 => {
				if let Some(k) = it.next() {
					s.push(accent(k));
				}
			}
			0x01 => {
				if !s.is_empty() && !s.ends_with(' ') {
					s.push(' ');
				}
			}
			_ => {
				if let Some(ch) = rac_formats::font_bytes::font_char(c).filter(|_| glyphs) {
					s.push(ch);
				}
			}
		}
	}
	s
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn retail_byte_to_page_language() {
		assert_eq!([0, 2, 3, 4, 5, 1, 9].map(index), [0, 1, 2, 3, 4, 0, 0]);
	}

	#[test]
	fn a_button_loses_the_symbol_of_the_games_text() {
		assert_eq!(button_word(b"\x13 MISSIONS"), "MISSIONS");
		assert_eq!(button_word(b"\x12 Zur\x80\x36ck"), "Zur\u{fc}ck");
		assert_eq!(button_word(b"VAC\x80\x14O \x12"), "VAC\u{cd}O");
	}

	#[test]
	fn accent_pairs_of_the_text_bank() {
		assert_eq!(text(b"Men\x80\x36 Rei\x80\x1fen\x80'"), "Men\u{fc} Rei\u{df}en\u{e9}");
		assert_eq!(text(b"Save failed!"), "Save failed!");
	}

	/// [b159 P12d-2] Every code of the banks has a letter, in every menu style; no two codes share one.
	#[test]
	fn every_code_of_the_banks_has_a_letter() {
		let all: std::collections::HashSet<char> = (0x01..=0x3e).filter(|&c| c != 0x25 && c != 0x39).map(accent).collect();
		assert!(!all.contains(&'?'));
		assert_eq!(all.len(), 60);
		assert_eq!(text(b"CONTROL / C\x80\x0cMARA"), "CONTROL / C\u{c1}MARA");
		assert_eq!(text(b"VAC\x80\x14O"), "VAC\u{cd}O");
		assert_eq!(text(b"Co\x80\x35t :"), "Co\u{fb}t :");
		assert_eq!((accent(0x7f), letter(0x7f)), ('?', ' '));
	}

	#[test]
	fn decode_and_clean_read_the_accent_pairs() {
		assert_eq!(crate::pause_root::decode(b"AKTUELLE R\x80\x1eSTUNG"), "AKTUELLE R\u{dc}STUNG");
		assert_eq!(crate::modern2_sp::clean(b"Zur\x80\x36ck"), "Zur\u{fc}ck");
	}

	#[test]
	fn the_byte_is_read_from_the_option_block() {
		let mut ram = vec![0u8; 0x15_0000];
		ram[BYTE as usize] = 3;
		sample(&ram);
		if forced().is_none() {
			assert_eq!(lang(), 2);
		}
		sample(&[]);
	}
}
