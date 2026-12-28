//! [PC] The DLSS preset choice: which DLSS Super
//! Resolution model NGX runs.
//! Options file only (`dlss_preset=m|l|k|j`, written only when not Auto; absent or unknown = Auto): no RAM byte.
//! - Auto selects K for native DLAA, Quality and Balanced. Performance uses M on RTX 40 and newer,
//!   K on earlier cards. Ultra Performance retains L. Explicit overrides still choose one model for every mode.
//!   The hardware exception avoids the higher cost of M on the non-FP8 generations.
//! - The others ask NGX for that preset in every mode (rac_ngx.dll puts `RacNgxCreate.preset` on all 6 per-mode hints).
//! - What NVIDIA says the presets are for [C] (DLSS_Programming_Guide_Release.pdf 310.9.16 section 3.12 + nvsdk_ngx_defs.h):
//!   M = "similar image quality improvements as Preset L but closer in speed to Presets J, K" (default for Performance);
//!   L = "a sharper, more stable image with less ghosting than Preset J, K but more expensive" (default for Ultra performance);
//!   K = "less expensive performance wise compared to Preset L" (default for DLAA / Quality / Balanced; 1st-gen transformer);
//!   J = "similar to preset K ... slightly less ghosting at the cost of extra flickering; K is generally recommended over J".
//!   L and M are "peak performant on RTX 40 series GPUs and above". Other letters are removed / deprecated / reserved: not offered.
//! - A change applies at the next frame: the preset is part of dlss_frame.rs `Key`, so slot.rs makes the GPU idle and the feature
//!   is made again with the new hint (one short hitch). `RAC_DLSS_PRESET` (tests) wins over the row. The render thread reads
//!   `in_force` ONCE per frame (upscale.rs `upscale_begin` -> `Prep::dlss_row`; the worker thread writes the row any time), so the
//!   idle check and the new key always agree (review REVIEW3 F1).

use rac_ngx_abi as abi;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

/// Options file key of the DLSS preset row.
pub const KEY: &str = "dlss_preset";
/// The row's values in the file, in row order: Auto (never written), then the presets.
pub const NAMES: [&str; 5] = ["auto", "m", "l", "k", "j"];
/// The NGX preset of each row value (0 = Auto: per mode, `preset_of`).
const PRESETS: [u32; 5] = [0, abi::PRESET_M, abi::PRESET_L, abi::PRESET_K, abi::PRESET_J];

static CHOICE: AtomicU8 = AtomicU8::new(0);
/// The card runs the DLSS 4.5 models at full speed (`card`).
static FAST_45: AtomicBool = AtomicBool::new(false);

/// Start-up, once the adapter is known: RTX 40 and newer have the hardware the DLSS 4.5 models (M, L) are made for; RTX 20 / 30 run
/// them too, but at a high price.
pub(in crate::viewer) fn card(name: &str) {
	FAST_45.store(fast_45(name), Ordering::Relaxed);
}

/// Pure part of `card`: an RTX card that is not of the 20 / 30 generation.
fn fast_45(name: &str) -> bool {
	name.to_ascii_uppercase().contains("RTX") && !crate::viewer::fgen::choice::name_lacks_dlss_g(name)
}

/// The row value of a file / env value (case and spaces ignored; a missing or unknown value = Auto).
pub fn index(v: Option<&str>) -> u8 {
	v.and_then(|v| NAMES.iter().position(|n| n.eq_ignore_ascii_case(v.trim()))).map_or(0, |i| i as u8)
}

/// `RAC_DLSS_PRESET` (tests): a row value that wins over the menu; None = unset (the row).
fn env() -> Option<u8> {
	static ENV: std::sync::OnceLock<Option<u8>> = std::sync::OnceLock::new();
	*ENV.get_or_init(|| std::env::var("RAC_DLSS_PRESET").ok().map(|v| index(Some(&v))))
}

/// Start-up (upscale choice.rs `init`): the row from the options file.
pub fn init(opts: &crate::pcopts::PcOptions) {
	CHOICE.store(index(opts.extra_get(KEY)), Ordering::Relaxed);
	if let Some(e) = env() {
		eprintln!("upscale: RAC_DLSS_PRESET={} wins over the DLSS preset row", NAMES[e as usize]);
	}
}

/// The row's value: 0 Auto, 1 M, 2 L, 3 K, 4 J.
pub fn get() -> u8 {
	CHOICE.load(Ordering::Relaxed)
}

/// The value in force: `RAC_DLSS_PRESET`, else the row.
pub fn in_force() -> u8 {
	env().unwrap_or_else(get)
}

/// The menu set the row; true = the options file changed. Auto removes the key (the file stays as before the row existed).
pub fn set(opts: &mut crate::pcopts::PcOptions, v: i32) -> bool {
	let v = v.clamp(0, NAMES.len() as i32 - 1) as u8;
	if CHOICE.swap(v, Ordering::Relaxed) == v {
		return false;
	}
	opts.extra_set(KEY, (v != 0).then(|| NAMES[v as usize].to_string()));
	eprintln!("upscale: PC options: {KEY} {}", NAMES[v as usize]);
	true
}

/// The NGX preset for row value `v` and NGX quality mode `quality`: Auto = `auto_preset`.
pub fn preset_of(v: u8, quality: u32) -> u32 {
	match PRESETS.get(v as usize).copied().unwrap_or(0) {
		0 => auto_preset(quality, FAST_45.load(Ordering::Relaxed)),
		p => p,
	}
}

/// Auto follows the requested NGX quality mode. Keep Performance on K
/// on cards where the second-generation model costs more to evaluate.
pub const fn auto_preset(quality: u32, fast_45: bool) -> u32 {
	match quality {
		abi::QUALITY_ULTRA_PERFORMANCE => abi::PRESET_L,
		abi::QUALITY_MAX_PERF if fast_45 => abi::PRESET_M,
		_ => abi::PRESET_K,
	}
}

/// The log name of row value `v` ("auto", "L").
pub fn log_name(v: u8) -> String {
	match v {
		0 => String::from("auto"),
		v => NAMES.get(v as usize).map_or(String::from("?"), |n| n.to_ascii_uppercase()),
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::pcopts::PcOptions;

	/// Auto chooses by quality and cost. An explicit letter takes precedence on every adapter.
	#[test]
	fn auto_is_k_and_a_letter_is_asked_in_every_mode() {
		let modes = [abi::QUALITY_DLAA, abi::QUALITY_MAX_QUALITY, abi::QUALITY_BALANCED, abi::QUALITY_MAX_PERF, abi::QUALITY_ULTRA_PERFORMANCE];
		for ((q, older), newer) in modes.into_iter().zip(['K', 'K', 'K', 'K', 'L']).zip(['K', 'K', 'K', 'M', 'L']) {
			assert_eq!(abi::preset_letter(auto_preset(q, false)), older);
			assert_eq!(abi::preset_letter(auto_preset(q, true)), newer);
			for (v, letter) in [(1, 'M'), (2, 'L'), (3, 'K'), (4, 'J')] {
				assert_eq!(abi::preset_letter(preset_of(v, q)), letter);
			}
		}
		for q in [abi::QUALITY_DLAA, abi::QUALITY_MAX_QUALITY, abi::QUALITY_BALANCED] {
			assert_eq!(abi::preset_letter(preset_of(0, q)), 'K');
		}
		assert_eq!(abi::preset_letter(preset_of(0, abi::QUALITY_ULTRA_PERFORMANCE)), 'L');
		assert_eq!(preset_of(9, abi::QUALITY_DLAA), abi::PRESET_K, "out of range = Auto");
		assert_eq!((log_name(0), log_name(2)), (String::from("auto"), String::from("L")));
	}

	#[test]
	fn the_card_decides_the_automatic_model() {
		for n in ["NVIDIA GeForce RTX 4060", "NVIDIA GeForce RTX 5070 Ti", "NVIDIA RTX 6000 Ada Generation"] {
			assert!(fast_45(n), "{n}");
		}
		for n in ["NVIDIA GeForce RTX 3060 Laptop GPU", "NVIDIA GeForce RTX 2070 SUPER", "NVIDIA GeForce GTX 1660", "AMD Radeon RX 7800 XT"] {
			assert!(!fast_45(n), "{n}");
		}
	}

	#[test]
	fn file_values_parse_and_unknown_ones_are_auto() {
		assert_eq!(index(Some("l")), 2);
		assert_eq!(index(Some(" M ")), 1);
		assert_eq!(index(Some("K")), 3);
		assert_eq!(index(Some("j")), 4);
		assert_eq!(index(Some("auto")), 0);
		assert_eq!(index(Some("e")), 0, "a removed / deprecated preset = Auto");
		assert_eq!(index(None), 0);
	}

	/// Written only when not Auto; the same value writes nothing; Auto removes the key. (The process-wide cell is put back.)
	#[test]
	fn a_change_writes_the_key_only_when_not_auto() {
		let before = get();
		CHOICE.store(0, Ordering::Relaxed);
		let mut o = PcOptions::new();
		assert!(!set(&mut o, 0), "Auto again: no save");
		assert_eq!(o.extra_get(KEY), None);
		assert!(set(&mut o, 2));
		assert_eq!(o.extra_get(KEY), Some("l"));
		assert_eq!(index(o.extra_get(KEY)), 2, "read back");
		assert!(!set(&mut o, 2));
		assert!(set(&mut o, 9), "clamped to J");
		assert_eq!(o.extra_get(KEY), Some("j"));
		assert!(set(&mut o, 0));
		assert_eq!(o.extra_get(KEY), None, "Auto is never written");
		CHOICE.store(before, Ordering::Relaxed);
	}
}
