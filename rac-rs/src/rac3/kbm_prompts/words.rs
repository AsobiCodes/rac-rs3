//! START and SELECT stand in the disc's texts as written words, not as glyph bytes ("press the START button", "la touche START", "START-Taste").
//! With the keyboard they get the key that does it, in all five languages. Only beside a word for button or press: a menu row or a title
//! that says START stays.
use std::borrow::Cow;

const WORDS: [(&[u8], u16); 2] = [(b"START", 0x800), (b"SELECT", 0x100)];
/// How the word before may begin (lower case): press, touche, bouton, appuyez sur, Taste, drück, botón, pulsa, tasto, premi.
const BEFORE: [&[u8]; 10] = [b"press", b"touch", b"bout", b"sur", b"tast", b"dr", b"bot", b"puls", b"pul", b"prem"];
const AFTER: [&[u8]; 5] = [b"button", b"taste", b"dr", b"key", b"knopf"];

/// Part of a word: a letter, or the disc's accent byte with its letter.
fn letter(b: u8) -> bool {
	b.is_ascii_alphanumeric() || b >= 0x80
}
fn gap(b: u8) -> bool {
	matches!(b, 1 | 9 | b'\n' | b' ' | b'-' | b'"' | b'\'')
}
fn begins(s: &[u8], list: &[&[u8]]) -> bool {
	list.iter().any(|w| s.len() >= w.len() && s[..w.len()].eq_ignore_ascii_case(w))
}
fn word_before(s: &[u8]) -> &[u8] {
	let end = s.iter().rposition(|b| !gap(*b)).map_or(0, |i| i + 1);
	let start = s[..end].iter().rposition(|b| gap(*b)).map_or(0, |i| i + 1);
	&s[start..end]
}

/// The word at `i`: its length and pad bit, when it names the button.
fn at(s: &[u8], i: usize) -> Option<(usize, u16)> {
	let (w, bit) = WORDS.into_iter().find(|(w, _)| s[i..].starts_with(w))?;
	let end = i + w.len();
	if i > 0 && letter(s[i - 1]) || s.get(end).is_some_and(|b| letter(*b)) {
		return None;
	}
	let mut before = word_before(&s[..i]);
	if [&b"the"[..], b"die", b"den", b"el", b"il", b"la"].iter().any(|a| before.eq_ignore_ascii_case(a)) {
		let cut = before.as_ptr() as usize - s.as_ptr() as usize;
		before = word_before(&s[..cut]);
	}
	let after = &s[end..];
	let after = &after[after.iter().take_while(|b| gap(**b)).count()..];
	(begins(before, &BEFORE) || begins(after, &AFTER)).then_some((w.len(), bit))
}

pub(crate) fn any(s: &[u8]) -> bool {
	(0..s.len()).any(|i| matches!(s[i], b'S') && at(s, i).is_some())
}

/// `s` with the key's name for each; English "the START button" becomes the bare key.
pub(crate) fn spell(s: &[u8], key: impl Fn(u16) -> String) -> Cow<'_, [u8]> {
	if !any(s) {
		return Cow::Borrowed(s);
	}
	let mut out = Vec::with_capacity(s.len() + 8);
	let mut i = 0;
	while i < s.len() {
		let Some((n, bit)) = (s[i] == b'S').then(|| at(s, i)).flatten() else {
			out.push(s[i]);
			i += 1;
			continue;
		};
		i += n;
		if s[i..].len() >= 7 && gap(s[i]) && s[i + 1..i + 7].eq_ignore_ascii_case(b"button") && !s.get(i + 7).is_some_and(|b| letter(*b)) {
			i += 7;
			if out.len() > 4 && gap(out[out.len() - 5]) && out[out.len() - 4..].eq_ignore_ascii_case(b"the ") {
				out.truncate(out.len() - 4);
			}
		}
		out.extend_from_slice(key(bit).as_bytes());
	}
	Cow::Owned(out)
}

#[cfg(test)]
mod tests {
	use super::*;
	#[test]
	fn names_the_key_beside_a_button_word_only() {
		let k = |b: u16| if b == 0x800 { "Esc".to_string() } else { "M".to_string() };
		let t = |s: &str| String::from_utf8(spell(s.as_bytes(), k).into_owned()).unwrap();
		assert_eq!(t("map, press the START button then"), "map, press Esc then");
		assert_eq!(t("la touche START."), "la touche Esc.");
		assert_eq!(t("die START-Taste"), "die Esc-Taste");
		assert_eq!(t("Press SELECT to"), "Press M to");
		assert_eq!(t("START MISSION"), "START MISSION");
		assert_eq!(t("RESTART"), "RESTART");
	}
}
