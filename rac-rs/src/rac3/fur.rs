//! [PC] [b19 M] Fur on Ratchet for R&C3 (parity P3; R&C1's / R&C2's Fur and Fur style rows, opt_rows_fx.rs): the engine's shell
//! fur (engine viewer/furfx.rs) drawn from Ratchet's prop slot (`Pack::fur_prop`, engine viewer/furfx/prop.rs), as R&C2's fur.rs.
//! The hero: R&C3 draws every moby as a prop of its RAM class (scene_draw.rs); Ratchet's record is the first record of the moby table
//! (addrs_moby.rs `hero_shape`: class id 0 at the table start [C]), so the hero unit is the base unit of the lowest record address
//! drawn this field (`follow`). Which of its textures are fur: the body-texture rows of fur_armor.rs, one per armor (R&C3 Ratchet
//! wears armor most of the game; a texture with no row gets no shells, so plates, helmets and full suits stay bare).

use rac_engine::furspec::{FurPart, FurRow, FurSpec};
use std::sync::atomic::{AtomicU32, Ordering};

/// R&C1's look (rac1/hero_fur.rs PARTS = R&C2's), unchanged.
pub static PARTS: [FurPart; 1] = [FurPart { name: "body", len: [0.010, 0.022], comb: [0.004, 0.010], density: 7.0, thick: [1.08, 1.2], halo: [1.8, 2.6], tip: [1.14, 1.08, 0.98], root: 0.05, sheen: [0.40, 0.55], occ: 0.5, spec: 0.6, spec_exp: 48.0, lift: 0.4, sharp: 0.45, strand: 0.3 }];

static SPEC: FurSpec = FurSpec { rows: &crate::fur_armor::ROWS, parts: &PARTS };

/// `Pack::fur`.
pub fn spec() -> Option<&'static FurSpec> {
	static TRY: std::sync::OnceLock<Option<&'static FurSpec>> = std::sync::OnceLock::new();
	Some(TRY.get_or_init(|| std::env::var("RAC3_FUR_FILE").ok().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| from_text(&t))).unwrap_or(&SPEC))
}

/// RAC3_FUR_FILE (dev, to fit the rows without a rebuild): one row per line, `<hash hex> [x0,y0,x1,y1;...]` = a body texture with
/// R&C1's colour rule (fur_armor.rs `row`) and these cut rectangles; `#` lines are notes. Leaked once.
fn from_text(t: &str) -> &'static FurSpec {
	let rows: Vec<FurRow> = t.lines().filter_map(|l| {
		let l = l.trim();
		if l.is_empty() || l.starts_with('#') {
			return None;
		}
		let mut w = l.split_whitespace();
		let hash = u64::from_str_radix(w.next()?.trim_start_matches("0x"), 16).ok()?;
		let cut: Vec<[u16; 4]> = w.next().unwrap_or("").split(';').filter_map(|r| {
			let n: Vec<u16> = r.split(',').filter_map(|x| x.trim().parse().ok()).collect();
			(n.len() == 4).then(|| [n[0], n[1], n[2], n[3]])
		}).collect();
		Some(crate::fur_armor::row(hash, Vec::leak(cut)))
	}).collect();
	eprintln!("rac3: fur: {} rows from RAC3_FUR_FILE", rows.len());
	Box::leak(Box::new(FurSpec { rows: Vec::leak(rows), parts: &PARTS }))
}

static HERO: AtomicU32 = AtomicU32::new(u32::MAX);

/// The hero's unit among this field's drawn units (`(record address, unit, class header)`): the base unit of the lowest record.
pub fn hero_of<'a>(list: impl Iterator<Item = (u32, u32, u32)> + 'a) -> Option<u32> {
	list.filter(|&(_, unit, hdr)| unit == hdr).min_by_key(|&(addr, _, _)| addr).map(|(_, unit, _)| unit)
}

/// scene_draw.rs `frame`, every field before `fur_prop_follow`: the hero unit drawn this field (unchanged = nothing changes in the
/// engine; it rebuilds the fur batch only when the class or its mesh changed). None (no record drawn: a movie, a level load) keeps
/// the last one.
pub fn follow(list: &[crate::scene::MobyRec]) {
	if let Some(u) = hero_of(list.iter().map(|m| (m.addr, m.class, m.hdr))) {
		if HERO.swap(u, Ordering::Relaxed) != u && std::env::var_os("RAC_FUR_LOG").is_some() {
			eprintln!("rac3: fur: hero unit {u:#x}");
		}
	}
}

/// A new level: the hero's class header is the new level's.
pub fn level_reset() {
	HERO.store(u32::MAX, Ordering::Relaxed);
}

/// `Pack::fur_prop`: the hero unit while fur can draw (`can_draw`), else none (u32::MAX: the engine's `fur_prop_follow` returns at
/// once, as on R&C1). [b20 F1, review 19 B m5] With no fur row (fur_armor.rs `ROWS` empty, this build) or the Fur row Off, a hero
/// flip (Ratchet hidden in a cutscene and back) rebuilt the fur batch (mesh, GPU buffer, texture copies) twice for nothing.
pub fn hero_class() -> u32 {
	if can_draw(spec().map_or(0, |s| s.rows.len()), crate::options::graphics().fur_q) {
		HERO.load(Ordering::Relaxed)
	} else {
		u32::MAX
	}
}

/// Fur can draw: some body-texture row (`rows`) and the Fur row not Off (`fur_q`).
fn can_draw(rows: usize, fur_q: u8) -> bool {
	rows > 0 && fur_q > 0
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn fur_hero_is_the_base_unit_of_the_first_record() {
		let part = crate::moby_parts::key(0x140_f6c0, 2);
		let list = [(0x1d3_b300, 0x150_0000, 0x150_0000), (0x1d3_b1c0, part, 0x140_f6c0), (0x1d3_b1c0, 0x140_f6c0, 0x140_f6c0), (0x1d3_b400, 0x160_0000, 0x160_0000)];
		assert_eq!(hero_of(list.into_iter()), Some(0x140_f6c0));
		assert_eq!(hero_of([].into_iter()), None);
		let f = from_text("# note\n0x184c373816d4613f 1,2,3,4;5,6,7,8\nnot-a-row\n");
		assert_eq!((f.rows.len(), f.rows[0].hash, f.rows[0].mask.cut), (1, 0x184c_3738_16d4_613f, &[[1u16, 2, 3, 4], [5, 6, 7, 8]][..]));
		assert!(spec().unwrap().rows.iter().all(|r| (r.part as usize) < PARTS.len()));
	}

	/// Review 19 B m5: no fur prop (no batch build) without a row or with the Fur row Off.
	#[test]
	fn fur_prop_only_when_fur_can_draw() {
		assert!(!can_draw(0, 3) && !can_draw(4, 0) && can_draw(4, 1));
		if crate::fur_armor::ROWS.is_empty() && std::env::var_os("RAC3_FUR_FILE").is_none() {
			assert_eq!(hero_class(), u32::MAX, "this build has no fur rows: the engine is handed no prop");
		}
	}
}
