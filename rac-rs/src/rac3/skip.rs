//! [b16 Q2] PC skip rules for R&C3's movies (items 11): the intro skip, the Start-skips-cutscenes rule and retail's own end-of-player
//! mode clear that the movie hook (movie.rs `movie_call`) replaces.
//!
//! - `intro=skip` (engine pcopts.rs `intro_skip`, default play): [C] the attract loop calls the movie player at 0x3a90ac
//!   (`jal 0x3afc48`, word 0x0c0ebf12, return address 0x3a90b4; title dump `./coord\title_500.bin`). v0 = 1 there ("the
//!   pad skipped it") makes the loop store byte [0x227464] = 1, reset the cycle word [0x227400] and leave to the title menu, the
//!   same path a pressed Start takes (run f19: title up by field ~405 with every movie skipped). So the skip answers v0 = 1 without
//!   playing (the logo 280 + intro 1042 movie frames).
//! - `skipcut=on` (default): Start skips every movie, also those retail makes unskippable (mode bit 0x80 or mode 2); off = retail's
//!   rule (`Skip::from_mode`). The New Game movie call at 0x3a7c28 (return 0x3a7c30) is a story movie, NOT the intro: it follows
//!   this rule like every other movie. R&C3's real-time (in-engine) cutscenes are left to retail [?: not researched].
//! - [C] Retail's player clears mode bit 0x80 on BOTH return paths
//!   The hook replaced the whole player and never cleared it, so after any hooked movie the
//!   bit stayed set (Veldin dump of run f19: mode 0x80) and every later movie was unskippable under retail's rule. The hook now
//!   clears it as retail does, at the address the copy's own words name (entry +0x180 / +0x184; a level copy names its own), and
//!   nothing when those words do not decode. THIS CHANGES GAME RAM ON PURPOSE (retail parity): the RAM hash after a hooked movie
//!   differs from build 15.

use crate::movie::Skip;

/// The attract loop's call of the movie player ([C] title dump).
pub const INTRO_CALL: u32 = 0x3a_90ac;
/// Its instruction word: `jal 0x3afc48`.
pub const INTRO_WORD: u32 = 0x0c0e_bf12;
/// The films of one round of the attract loop: the maker's logo and the intro.
pub const INTRO_FILMS: u32 = 2;
/// The New Game story movie's call (follows `rule`, never the intro skip; named for the tests and the docs).
#[allow(dead_code)]
pub const NEW_GAME_CALL: u32 = 0x3a_7c28;
pub const MODE_READ: u32 = 0x180;
/// The bit the player clears at its end.
pub const MODE_BIT: u32 = 0x80;

fn word(ram: &[u8], a: u32) -> Option<u32> {
	let a = a as usize;
	ram.get(a..a + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// The hook was reached from the attract loop's intro call: `ra` is its return address and RAM still holds the call word.
pub fn intro_call(ram: &[u8], ra: u32) -> bool {
	ra == INTRO_CALL + 8 && word(ram, INTRO_CALL) == Some(INTRO_WORD)
}

/// What skips a movie: `skipcut` on = Start always; off = retail's rule.
pub fn rule(retail: Skip, skipcut: bool) -> Skip {
	if skipcut { Skip::Start } else { retail }
}

/// None when the words are not those two instructions.
pub fn mode_addr(ram: &[u8], entry: u32) -> Option<u32> {
	let hi = word(ram, entry.checked_add(MODE_READ)?)?;
	let lo = word(ram, entry.checked_add(MODE_READ + 4)?)?;
	if hi & 0xffff_0000 != 0x3c03_0000 || lo & 0xffff_0000 != 0x8c63_0000 {
		return None;
	}
	let a = (hi << 16).wrapping_add(lo as u16 as i16 as i32 as u32);
	// A RAM word (kseg0 / kuseg alias of main memory), aligned.
	let a = a & 0x1fff_ffff;
	(a % 4 == 0 && (a as usize) + 4 <= ram.len()).then_some(a)
}


/// [b18 F3] The boot credit screens ("A game created and developed by ...", cold boot only): [C] a sequence record at 0x1d5690
/// (word 6, timer 0x1d5694 counting one a field from 0, then 0x20 and the fade thresholds 0x6c 0x77 0xc1 0xcb 0x114 0x11f 0x166:
/// dumps of fields 230 / 250 / 270 / 290 of a cold boot: timer 56 / 76 / 96 / 116, the text fades out at timer 0x6c..0x77 = field
/// ~282..293, the record is cleared at the end ~field 340). With `intro=skip` the timer is set to FADE the moment the record is seen
/// (signature = those words), so the text fades out at once.
const SEQ: u32 = 0x1d_5690;
const SEQ_SIG: [u32; 9] = [6, 0, 0x20, 0x6c, 0x77, 0xc1, 0xcb, 0x114, 0x11f];
/// Timer value to jump to: where the fade-out starts.
pub const CREDITS_FADE: u32 = 0x6c;

/// True when the RAM holds the credit sequence at its record with a timer below the fade-out.
pub fn credits_pending(ram: &[u8]) -> bool {
	for (i, w) in SEQ_SIG.iter().enumerate() {
		if i == 1 {
			continue;
		}
		if word(ram, SEQ + 4 * i as u32) != Some(*w) {
			return false;
		}
	}
	word(ram, SEQ + 4).is_some_and(|t| t < CREDITS_FADE)
}

/// Game thread, once a field with `intro=skip`: jump the credit timer to the fade.
pub fn credits_field(mem: &mut ee_oracle::mem::Mem) {
	if credits_pending(&mem.ram) {
		let to = std::env::var("RAC3_CREDITS_TO").ok().and_then(|v| v.parse().ok()).unwrap_or(CREDITS_FADE);
		mem.wr32(SEQ + 4, to);
	}
}

/// The mode word with the player's end clear applied.
pub fn cleared(mode: u32) -> u32 {
	mode & !MODE_BIT
}

#[cfg(test)]
mod tests {
	use super::*;

	fn ram_with(words: &[(u32, u32)]) -> Vec<u8> {
		let mut r = vec![0u8; 0x40_0000];
		for &(a, w) in words {
			r[a as usize..a as usize + 4].copy_from_slice(&w.to_le_bytes());
		}
		r
	}

	#[test]
	fn credits_record_is_found_by_its_signature() {
		let sig = [(0x1d_5690, 6), (0x1d_5694, 56), (0x1d_5698, 0x20), (0x1d_569c, 0x6c), (0x1d_56a0, 0x77), (0x1d_56a4, 0xc1), (0x1d_56a8, 0xcb), (0x1d_56ac, 0x114), (0x1d_56b0, 0x11f)];
		assert!(credits_pending(&ram_with(&sig)));
		// Timer already at the fade, or another record: nothing.
		let mut late = sig; late[1].1 = 0x6c;
		assert!(!credits_pending(&ram_with(&late)));
		let mut other = sig; other[3].1 = 0x70;
		assert!(!credits_pending(&ram_with(&other)));
		assert!(!credits_pending(&[0u8; 16]));
	}

	#[test]
	fn intro_call_needs_return_address_and_word() {
		let r = ram_with(&[(INTRO_CALL, INTRO_WORD)]);
		assert!(intro_call(&r, 0x3a90b4));
		assert!(!intro_call(&r, NEW_GAME_CALL + 8), "New Game movie is not the intro");
		let other = ram_with(&[(INTRO_CALL, 0)]);
		assert!(!intro_call(&other, 0x3a90b4), "another program in RAM");
		assert!(!intro_call(&[0u8; 16], 0x3a90b4), "short RAM");
	}

	#[test]
	fn skipcut_overrides_retail_rule() {
		assert_eq!(rule(Skip::Never, true), Skip::Start);
		assert_eq!(rule(Skip::Start, true), Skip::Start);
		assert_eq!(rule(Skip::Never, false), Skip::Never);
		assert_eq!(rule(Skip::Start, false), Skip::Start);
	}

	#[test]
	fn mode_addr_decodes_front_end_copy() {
		let e = crate::movie::FRONT;
		let r = ram_with(&[(e + 0x180, 0x3c03_001d), (e + 0x184, 0x8c63_4d40)]);
		assert_eq!(mode_addr(&r, e), Some(crate::movie::MODE));
		// A negative low half (lw v1,-0x10(v1)) borrows from the high half.
		let r = ram_with(&[(e + 0x180, 0x3c03_001d), (e + 0x184, 0x8c63_fff0)]);
		assert_eq!(mode_addr(&r, e), Some(0x1c_fff0));
	}

	#[test]
	fn mode_addr_refuses_other_words() {
		let e = crate::movie::FRONT;
		assert_eq!(mode_addr(&ram_with(&[(e + 0x180, 0x3c02_001d), (e + 0x184, 0x8c63_4d40)]), e), None, "lui into v0");
		assert_eq!(mode_addr(&ram_with(&[(e + 0x180, 0x3c03_001d), (e + 0x184, 0x8c43_4d40)]), e), None, "lw base v0");
		assert_eq!(mode_addr(&ram_with(&[]), e), None);
		assert_eq!(mode_addr(&[0u8; 8], e), None, "short RAM");
		assert_eq!(mode_addr(&ram_with(&[(e + 0x180, 0x3c03_001d), (e + 0x184, 0x8c63_4d41)]), e), None, "unaligned");
	}

	#[test]
	fn clear_takes_only_bit_0x80() {
		assert_eq!(cleared(0x80), 0);
		assert_eq!(cleared(0xc1), 0x41);
		assert_eq!(cleared(0x2), 0x2);
		assert_eq!(cleared(0xffff_ffff), 0xffff_ff7f);
	}
}
