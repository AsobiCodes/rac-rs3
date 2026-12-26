//! [PC] R&C3's Enhanced ice (`Looks::ice_keys`, build 17 item 7; R&C2: rac2/planet_ice.rs). The engine's ice look
//! (engine/viewer/icefx.rs: a cold gloss, a fresnel rim, light through thin edges, sparkles; only added light; Lighting Enhanced)
//! runs on the tie and shrub textures listed here per level. RULE (B17_PLAN): only where a level PROVES ice, i.e. the key is seen
//! to land on ice in an ON / OFF picture pair (R&C2's method).
//!
//! B78 PAL texture traces. 19 has three bands on the blue crystalline spires
//! by the cave walls (q211 and q220). 35 uses shrub meshes for the hanging
//! spikes (q183, q188) and those rising out of the water (q190).
//! The liquid, cave walls, lights and ground have their own treatment.
//!
//! Dev aid: RAC3_ICE_KEYS="t:2002f,20031;s:30008" replaces the lists of every level (hex bare keys: tie 0x2xxxx, shrub 0x3xxxx),
//! for an ON / OFF pair without a rebuild (our notes, as R&C2's RAC2_ICE_KEYS).

use std::sync::OnceLock;

/// The level's ice textures: (tie keys, shrub keys) as bare texture keys.
pub fn ice_keys(level: usize) -> (&'static [u32], &'static [u32]) {
	if let Some(o) = env_keys() {
		return o;
	}
	match level {
		19 => (&[0x20037, 0x20046, 0x20047], &[]),
		35 => (&[], &[0x30004, 0x3000b]),
		_ => (&[], &[]),
	}
}

/// RAC3_ICE_KEYS parsed once (None: unset or empty).
fn env_keys() -> Option<(&'static [u32], &'static [u32])> {
	static V: OnceLock<Option<(&'static [u32], &'static [u32])>> = OnceLock::new();
	*V.get_or_init(|| {
		let v = std::env::var("RAC3_ICE_KEYS").ok().filter(|v| !v.trim().is_empty())?;
		let (t, s) = parse_keys(&v);
		Some((&*Box::leak(t.into_boxed_slice()), &*Box::leak(s.into_boxed_slice())))
	})
}

/// "t:2002f,20031;s:30008" -> (ties, shrubs); unknown parts are skipped.
fn parse_keys(v: &str) -> (Vec<u32>, Vec<u32>) {
	let (mut t, mut s) = (Vec::new(), Vec::new());
	for part in v.split(';') {
		let Some((kind, list)) = part.split_once(':') else { continue };
		let keys = list.split(',').filter_map(|k| u32::from_str_radix(k.trim().trim_start_matches("0x"), 16).ok());
		match kind.trim() {
			"t" => t.extend(keys),
			"s" => s.extend(keys),
			_ => {}
		}
	}
	(t, s)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn ice_keys_parse_and_only_cave_spikes_gloss() {
		assert_eq!(parse_keys("t:2002f,0x20031;s:30008;x:1"), (vec![0x2002f, 0x20031], vec![0x30008]));
		assert_eq!(parse_keys(""), (vec![], vec![]));
		if std::env::var_os("RAC3_ICE_KEYS").is_none() {
			for lv in 0..40 {
				let (t, s) = ice_keys(lv);
				assert_eq!(!t.is_empty(), lv == 19);
				assert_eq!(!s.is_empty(), lv == 35);
			}
		}
	}
}
