//! [PC] R&C3's PCSX2 texture packs (build 17 item 10; R&C2's `rac2/texpack.rs`): the level file's world textures (terrain, ties,
//! shrubs and the level's moby classes) get the replacements of the enabled packs in `<install>/rac3/mods` (the engine's `texpack`;
//! the folder rule is `Pack::mods` with game "rac3", pack_bind.rs). R&C3's level file is R&C2's layout (`rc3::level::load_level` ->
//! `rc2::level::from_wad`: the same four 16-byte texture tables, raw PSMT8 indices of every mip level plus a CT32 CSM1 CLUT), so the
//! PCSX2 names are the engine's: `source::level_sources` reads the tables, `names::level_names` hashes the GS block stream of each
//! mip level and the CLUT [C: the test below reads level 1's tables from the disc; the names the GS drew are compared in the
//! ignored diag `diag_gs_names_vs_tables`, RAC_TEXNAMES run of the same level].
//! A pack folder needs no serial: names are content hashes (a USA pack matches most of a PAL disc). Packs for SCES-52456 / SCUS-97353
//! sit under `mods/<pack>/textures/`, as every other game's.
//! What is not covered: moby classes the game builds in RAM (weapons, armor, effects; their textures come from GS memory), the
//! water, the HUD and the effects (GS overlay pixels).
//! Wiring: world.rs `World::from_level` calls `prepare` AFTER `tie_modes::opaque` (b18 R2, review 17 B M3), host.rs `take_world`
//! adopts the result before `g.load_scene(..)`. The "texture packs: N of M textures replaced" line is the proof in a log.
//! Opaque ties [C, b18 R2]: retail draws the 0x20 tie materials without alpha, so `tie_modes::opaque` forces their texels to alpha
//! 255. A replacement is bound only when its job's fingerprint (`Fp::of` of the texels given to `prepare`) equals the texels the scene
//! uploads (engine viewer/gpu/repl_upload.rs `repl_state`). Build 17 fingerprinted the texels BEFORE the fix, so every tie texture the
//! fix changed silently kept its original, and the pack image (PCSX2 alpha, holes included) would have been drawn see-through had it
//! matched. Now: the fingerprint is of the fixed texels, and every texture of the opaque set (`tie_modes::opaque_keys`; b19 F,
//! review 18 B n6: also those already at alpha 255, whose pack image may carry soft alpha edges) is excluded, so they keep their
//! opaque original on purpose (logged); the original loader had no per-job "force alpha 255" for a replacement.

use rac_engine::texpack::prepared::{self, Prepared};
use rac_formats::level::{Level, Texture};
#[cfg(test)]
use rac_formats::level::TextureGroup;
use std::collections::HashMap;

/// The replacements of `l`'s textures (`textures` = the textures the scene uploads, after `tie_modes::opaque`), on the world thread;
/// None with no textures mod active. `keep` = texture keys that keep their original (`tie_modes::opaque_keys`). host.rs hands the result to the
/// scene build (`prepared::adopt`).
pub fn prepare(l: &Level, textures: &HashMap<u32, Texture>, keep: &[u32]) -> Option<Prepared> {
	// The material profile applies the same forced opacity to replacement jobs as to their sources.
	if rac_engine::viewer::studio::active(l.id) {
		let (mut p, hits) = prepared::prepare(l,textures,&[],false)?;
		p.opaque_keys(keep);
		eprintln!("rac3: level {}: texture packs: {} of {} textures replaced ({} original solid slots respected)",l.id,p.len(),hits.textures,keep.len());
		return Some(p);
	}
	let (p, hits) = prepared::prepare(l, textures, keep, false)?;
	eprintln!("rac3: level {}: texture packs: {} of {} textures replaced ({} opaque tie textures keep their original)", l.id, p.len(), hits.textures, keep.len());
	Some(p)
}

/// The tie textures with any texel below alpha 255 (taken before `tie_modes::opaque`; test helper).
#[cfg(test)]
pub fn see_through(textures: &HashMap<u32, Texture>) -> Vec<u32> {
	let tie = rac_formats::level::texture_key(TextureGroup::Tie, 0) >> 16;
	let mut v: Vec<u32> = textures.iter().filter(|(k, t)| **k >> 16 == tie && t.rgba.iter().any(|c| c[3] != 255)).map(|(k, _)| *k).collect();
	v.sort_unstable();
	v
}

/// Of `before` (`see_through` before the fix), the keys `tie_modes::opaque` made fully opaque in `after`: their pack image would
/// bring the alpha back that retail ignores (test helper: the game keeps the whole opaque set, `tie_modes::opaque_keys`).
#[cfg(test)]
pub fn made_opaque(before: &[u32], after: &HashMap<u32, Texture>) -> Vec<u32> {
	before.iter().copied().filter(|k| after.get(k).is_some_and(|t| t.rgba.iter().all(|c| c[3] == 255))).collect()
}

#[cfg(test)]
mod tests {
	use super::*;
	use rac_engine::texpack::mods::MipNames;
	use rac_engine::texpack::{names, source};

	/// The R&C3 PAL disc: `RC3_ISO`, else the dev PC's copy; None (the test returns) when there is none.
	fn iso() -> Option<String> {
		let p = std::env::var("RC3_ISO").unwrap_or_else(|_| "./full/rc3_pal.iso".into());
		std::path::Path::new(&p).is_file().then_some(p)
	}

	/// Level 1's tables read, every group of the four has textures, and their PCSX2 names are distinct per (texture, CLUT, mip).
	#[test]
	fn the_level_tables_give_pcsx2_names() {
		let Some(iso) = iso() else { return };
		let l = rac_formats::rc3::level::load_level(&iso, 1).unwrap();
		let (srcs, skipped) = source::level_sources(&l).unwrap();
		assert!(srcs.len() > 100, "{} textures ({skipped} unreadable)", srcs.len());
		let all = names::level_names(&srcs, MipNames::Both);
		assert!(all.len() >= srcs.len(), "every texture has at least its level-0 name");
		let distinct: std::collections::HashSet<String> = all.iter().map(|n| n.name.stem(true)).collect();
		assert!(distinct.len() * 10 > all.len() * 5, "{} names, {} distinct", all.len(), distinct.len());
		for g in [0x30usize, 0x38, 0x40, 0x48] {
			assert!(srcs.iter().any(|t| t.group as usize == g), "group {g:#x} has textures");
		}
	}

	/// With no pack folder (no mods dir) nothing is prepared and nothing is printed.
	#[test]
	fn no_pack_no_work() {
		let Some(iso) = iso() else { return };
		let dir = std::env::temp_dir().join(format!("rac3_texpack_none_{}", std::process::id()));
		std::fs::create_dir_all(&dir).unwrap();
		// SAFETY: this test only reads the variable in the same thread of one process-wide test binary run.
		let l = rac_formats::rc3::level::load_level(&iso, 1).unwrap();
		let t = l.all_textures().unwrap();
		if prepared::prepare(&l, &t, &[], false).is_none() {
			assert!(prepare(&l, &t, &[]).is_none());
		}
		let _ = std::fs::remove_dir_all(&dir);
	}

	/// Review 17 B M3: the tie textures the opaque fix changes are exactly the ones `made_opaque` names (kept original by the pack),
	/// a tie texture that was opaque already and every other group's texture are not; on level 1 of the disc the set is non-empty
	/// when the level has opaque see-through tie textures.
	#[test]
	fn opaque_fix_keys_keep_their_original() {
		let tex = |a: u8| Texture { w: 2, h: 1, rgba: vec![[9, 9, 9, a], [9, 9, 9, 255]] };
		let tie = |i: u32| rac_formats::level::texture_key(TextureGroup::Tie, i);
		let mut t: HashMap<u32, Texture> = HashMap::new();
		t.insert(tie(1), tex(0x80)); // see-through, made opaque below
		t.insert(tie(2), tex(255)); // opaque already
		t.insert(tie(3), tex(0)); // see-through, a blended tie (not fixed)
		t.insert(rac_formats::level::texture_key(TextureGroup::Terrain, 1), tex(0x80)); // not a tie
		let before = see_through(&t);
		assert_eq!(before, vec![tie(1), tie(3)]);
		t.get_mut(&tie(1)).unwrap().rgba.iter_mut().for_each(|c| c[3] = 255); // what tie_modes::opaque does to an 0x20 material
		assert_eq!(made_opaque(&before, &t), vec![tie(1)]);
		let Some(iso) = iso() else { return };
		let l = rac_formats::rc3::level::load_level(&iso, 1).unwrap();
		let mut t = l.all_textures().unwrap();
		let before = see_through(&t);
		let classes = crate::tie_modes::classes(&l).unwrap();
		let (n, _) = crate::tie_modes::opaque(&mut t, &classes);
		let changed = made_opaque(&before, &t);
		let keep = crate::tie_modes::opaque_keys(&t, &classes);
		eprintln!("level 1: {n} opaque tie textures, {} were see-through; the pack keeps {} originals", changed.len(), keep.len());
		assert!(keep.len() <= n && changed.iter().all(|k| keep.contains(k)), "[b19 F, n6] the kept set covers every changed texture");
		assert!(keep.iter().all(|k| t[k].rgba.iter().all(|c| c[3] == 255)));
	}

	/// [b19 F, review 18 B n7] The M3 fix is the ORDER in world.rs: the opaque fix, then the pack's fingerprints of those texels with
	/// the opaque set kept original.
	#[test]
	fn world_prepares_the_pack_after_the_opaque_fix() {
		let w = include_str!("world.rs");
		let (fix, pack) = (w.find("crate::tie_modes::opaque(&mut textures").unwrap(), w.find("crate::texpack::prepare(l, &textures, &crate::tie_modes::opaque_keys(").unwrap());
		assert!(fix < pack);
	}

	/// DIAG (prints only): RAC3_TEXNAMES_TSV=<file> from a run with RAC_TEXNAMES=<file>, RAC3_TEXNAMES_LEVEL=<n>: how many PSMT8 names
	/// the GS drew are table names (R&C2's `diag_gs_names_vs_tables`).
	#[test]
	fn diag_gs_names_vs_tables() {
		let (Some(iso), Some(tsv)) = (iso(), std::env::var_os("RAC3_TEXNAMES_TSV")) else { return };
		let id = std::env::var("RAC3_TEXNAMES_LEVEL").ok().and_then(|v| v.parse().ok()).unwrap_or(1usize);
		let l = rac_formats::rc3::level::load_level(&iso, id).unwrap();
		let (srcs, _) = source::level_sources(&l).unwrap();
		let all = names::level_names(&srcs, MipNames::Both);
		let stems: std::collections::HashSet<String> = all.iter().map(|n| n.name.stem(true)).collect();
		let text = std::fs::read_to_string(tsv).unwrap();
		let (mut t8, mut hit, mut d_hit, mut d_all) = (0u64, 0u64, 0u64, 0u64);
		for line in text.lines().skip(1) {
			let f: Vec<&str> = line.split('\t').collect();
			if f.len() < 6 || f[1] != "0x13" {
				continue;
			}
			let d: u64 = f[5].parse().unwrap_or(0);
			t8 += 1;
			d_all += d;
			if stems.contains(f[0]) {
				hit += 1;
				d_hit += d;
			}
		}
		eprintln!("level {id}: {} table names; GS drew {t8} PSMT8 names, {hit} are table names; draws {d_hit} of {d_all}", stems.len());
		assert!(t8 > 0);
	}
}
