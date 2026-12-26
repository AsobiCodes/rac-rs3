//! Modern R3 menus use the player's loaded 989snd bank. No game calls or changes to its SPU voices.
//! PAL title capture (NM1 n_l1 field 700): list moves at 0x3bada8 / 0x3bae8c call 0x3a5748(3),
//! Cross and Triangle at 0x3b7dbc / 0x3b7ddc both play 4, empty Load at 0x3b6e60 plays 5.
//! Their 32-byte definitions at [0x1d9d2c] + index * 32 have volume 0x466 and +26 sound
//! indices 2, 3, 4. Same entries in the gameplay table, same one-shot samples in the title
//! and Veldin banks. Resolve sample offsets from each live bank, including after a quick load.
use ee_oracle::snd989::bank::{Bank, Banks, Tone};
use rac_engine::audio::{Audio, Clip};
use rac_engine::ui::UiSound;
use rac_formats::sound::{decode_adpcm, tone_pitch};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

const MOVE: i32 = 2;
const ACCEPT: i32 = 3;
const ERROR: i32 = 4;
const MAX_SAMPLE_BYTES: usize = 0x4000;
static REFUSED: AtomicBool = AtomicBool::new(false);

/// A refused empty slot is distinct from Back. No extra event type needed in the common UI.
pub fn refused() {
	REFUSED.store(true, Ordering::Relaxed);
}

fn requests(ticks: &[UiSound], refused: bool) -> [bool; 3] {
	let mut play = [false, false, refused];
	for tick in ticks {
		match tick {
			UiSound::Move => play[0] = true,
			UiSound::Select | UiSound::Back => play[1] = true,
		}
	}
	play
}

fn tone(bank: &Bank, index: i32) -> Option<Tone> {
	let sound = bank.playable(index)?;
	let [grain] = sound.grains.as_slice() else { return None };
	if sound.group != 4 || grain.delay != 0 || !grain.v3() {
		return None;
	}
	grain.tone()
}

fn clip(bank: &Bank, index: i32) -> Option<Clip> {
	let tone = tone(bank, index)?;
	let pitch = tone_pitch(tone.centre_note, tone.centre_fine, 60, 0).min(0x3fff) as u32;
	let rate = (pitch * 48000 + 0x800) >> 12;
	let data = bank.data.get(tone.sample as usize..)?;
	let (pcm, repeat) = decode_adpcm(&data[..data.len().min(MAX_SAMPLE_BYTES)]).ok()?;
	if repeat.is_some() || rate == 0 {
		return None;
	}
	Some(Clip { rate, pcm: Arc::new(pcm), loop_start: None, reverb: tone.reverb() })
}

fn find(banks: &Banks, index: i32) -> Option<Clip> {
	// Global during gameplay, EE-loaded at the front end. Other banks may coexist and
	// reuse the same indices, so check the entire UI group before playing any of it.
	banks.entries().into_iter().rev().find_map(|(handle, _, _)| {
		let bank = banks.get(handle)?;
		if !(MOVE..=ERROR).all(|i| tone(bank, i).is_some()) {
			return None;
		}
		clip(bank, index)
	})
}

fn gain(effects: u32) -> f32 {
	let max = crate::modern2_audio::MAX;
	(0x466 as f32 / 2048.0) * (effects.min(max) as f32 / max as f32)
}

/// Game thread, once per audio field. Coalesce repeats before decoding. Missing banks
/// (early boot or incomplete snapshots) stay quiet and are checked again on the next press.
pub fn drain(m: &ee_oracle::Machine, audio: &mut Audio) {
	let ticks = rac_engine::ui::sound::take_pending();
	let play = requests(&ticks, REFUSED.swap(false, Ordering::Relaxed));
	if !play.contains(&true) {
		return;
	}
	let effects = crate::pause_root::rd(&m.cpu.mem.ram, crate::modern2_audio::SETTINGS + 0x10).unwrap_or_default();
	if effects == 0 {
		return;
	}
	let c: &ee_oracle::cpu::Cpu = &m.cpu;
	let banks = c.snd.inner.as_ref().map(|inner| &inner.banks);
	for (index, wanted) in [MOVE, ACCEPT, ERROR].into_iter().zip(play) {
		if wanted {
			let clip = banks.and_then(|b| find(b, index));
			if std::env::var_os("RAC3_LOG").is_some() {
				eprintln!("rac3: menu bank sound {index}: {} samples", clip.as_ref().map_or(0, |c| c.pcm.len()));
			}
			if let Some(clip) = clip {
				audio.play(&clip, gain(effects), 0.0);
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use ee_oracle::snd989::bank::{BankKind, Grain, Signature, Sound};

	#[test]
	fn back_and_confirm_share_the_retail_sound_and_repeats_play_once() {
		use UiSound::*;
		assert_eq!(requests(&[Move, Move], false), [true, false, false]);
		assert_eq!(requests(&[Back, Select], false), [false, true, false]);
		assert_eq!(requests(&[], true), [false, false, true]);
		assert_eq!(gain(0), 0.0);
		assert_eq!(gain(512) * 2.0, gain(1024));
	}

	fn sample_bank() -> Bank {
		let mut p = [0; 32];
		p[2] = 72;
		p[16] = 16;
		p[28..].copy_from_slice(b"SBv3");
		let grain = Grain { kind: 1, delay: 0, p };
		let sound = Sound { volume: 127, group: 4, pan: 0, pad5: 0, flags: 0, grain_offset: 0, grains: vec![grain] };
		let mut data = vec![0; 32];
		data[17] = 1;
		data[18] = 1;
		Bank { signature: Signature { id: 1, sounds: 5, grains: 5, vags: 1 }, sounds: vec![sound; 5], data }
	}

	#[test]
	fn follows_loaded_bank_and_requires_one_shot_menu_group() {
		let mut banks = Banks::new();
		let handle = banks.insert(BankKind::Level, sample_bank(), None);
		let mut unrelated = sample_bank();
		unrelated.sounds[ERROR as usize].group = 0;
		banks.insert(BankKind::Global, unrelated, None);
		let c = find(&banks, MOVE).unwrap();
		assert_eq!(c.rate, 22043);
		assert_eq!(c.pcm.len(), 28);
		assert_eq!(c.pcm[0], 4096);
		banks.unload(handle);
		assert!(find(&banks, MOVE).is_none());
		let mut b = sample_bank();
		b.data[17] = 3;
		assert!(clip(&b, ACCEPT).is_none());
		b.data.truncate(20);
		assert!(clip(&b, ACCEPT).is_none());
	}

	#[test]
	#[ignore = "requires a local PAL title or Veldin SBlk container"]
	fn original_menu_tones() {
		let data = std::fs::read(std::env::var_os("RAC3_MENU_BANK").unwrap()).unwrap();
		let bank = Bank::parse(&data).unwrap();
		for (index, blocks) in [(MOVE, 61), (ACCEPT, 107), (ERROR, 514)] {
			let c = clip(&bank, index).unwrap();
			assert_eq!(c.pcm.len(), blocks * 28);
			assert!(c.pcm.iter().any(|&v| v != 0));
		}
	}
}
