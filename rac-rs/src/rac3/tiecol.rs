//! [R3T] R&C3's tie colours (model: rac2/tiecol.rs). Ties are lit by the game's own per-instance colour stream: the tie chain
//! builder sends each drawn instance's final RGBA8 colours (0x80 = 1.0) from its colour pool, and the oracle's tie capture
//! (`ee_oracle::rc2::tiecap`, R&C2 family) collects them by tie record. Without them every tie vertex keeps the neutral 128 and
//! the ties draw at full texture brightness (paler / whiter than the PS2 picture).
//! [C Veldin f19 RAM]: the level-data block {record base, record end = base + 0x20 count, end, count, pool base} is R&C2's
//! (0x1e0ed4 = 0x1c6c6c0, 0x1c7bbc0, 0x1c7bbc0, 1960, 0x822000), so `tiecap`'s signature search finds it unchanged; records
//! hold the pool range (u16 offset +0x14, u16 size in qwords +0x16) like R&C2's and the pool words have alpha 0x80.
//! R&C3 tie classes ship one to three LODs
//! A record's pool range is the padded stream of the LOD the game draws (sum of `(entry[10] + 3) & !3` per packet,
//! as R&C2), so `store` finds the LOD by the stream's length; no class of levels 1, 2, 5, 11 has two LODs of one length.

use rac_engine::viewer::Gpu;
use rac_formats::bytes::R;
use rac_formats::gameplay::DirLight;
use rac_formats::level::Level;
use rac_formats::ties::LitTie;
use std::collections::HashMap;
use std::sync::Arc;

/// Per decoded LOD of a tie class: every LOD-0 vertex's entry in that LOD's stream, and the stream's length.
pub type TieMaps = Arc<Vec<(Vec<u32>, u32)>>;

struct Tie {
	/// Index in the engine's tie list.
	at: usize,
	/// Per decoded LOD: its first entry in `cols`.
	base: Vec<usize>,
	maps: TieMaps,
	cols: Vec<[f32; 4]>,
	/// The decoded LODs whose colours the game sent.
	have: Vec<bool>,
}

/// The game's tie colours of one level, by tie record.
#[derive(Default)]
pub struct TieCols {
	by_record: Vec<Option<Tie>>,
	/// Per tie record: the engine has a tie for it (tie_hide.rs).
	placed: Vec<bool>,
}

/// The level's placed ties (engine order: records of unknown classes left out) and their colour state.
pub fn placed(l: &Level, lights: &[DirLight]) -> R<(Vec<LitTie>, TieCols)> {
	let placed = rac_formats::rc2::ties::lit_placements(l, lights)?;
	let mut maps: HashMap<u32, TieMaps> = HashMap::new();
	for e in l.table(0x20, 32)? {
		let (start, cid) = (u32::from_le_bytes(e[0..4].try_into().unwrap()) as usize, u32::from_le_bytes(e[4..8].try_into().unwrap()));
		if let Ok(x) = l.block(start).and_then(|d| rac_formats::ties::tie_colour_maps(l.game, d, &e[16..32])) {
			maps.insert(cid, Arc::new(x));
		}
	}
	let classes: Vec<u32> = rac_formats::rc2::gameplay::tie_placements(&l.gameplay)?.iter().map(|p| p.0).collect();
	let (mut ties, cols) = TieCols::new(placed, &classes, &maps);
	crate::tie_light::fill(l.id, &l.gameplay, lights, &cols.placed, &mut ties);
	Ok((ties, cols))
}

impl TieCols {
	/// The engine's tie list and the colour state of each record. `classes`: each record's tie class; `maps`: `tie_colour_maps` by
	/// class. A tie whose stream lengths do not add up to its `cols` keeps the neutral colours.
	pub fn new(placed: Vec<Option<LitTie>>, classes: &[u32], maps: &HashMap<u32, TieMaps>) -> (Vec<LitTie>, TieCols) {
		let (mut ties, mut by_record, mut bad) = (Vec::new(), Vec::new(), 0);
		let on: Vec<bool> = placed.iter().map(Option::is_some).collect();
		for (i, p) in placed.into_iter().enumerate() {
			let Some(t) = p else {
				by_record.push(None);
				continue;
			};
			let m = classes.get(i).and_then(|c| maps.get(c)).cloned().unwrap_or_default();
			let base: Vec<usize> = m.iter().scan(0, |at, x| Some(std::mem::replace(at, *at + x.1 as usize))).collect();
			let ok = !m.is_empty() && m.iter().map(|x| x.1 as usize).sum::<usize>() == t.cols.len();
			bad += !ok as usize;
			by_record.push(ok.then(|| Tie { at: ties.len(), have: vec![false; m.len()], base, maps: m, cols: t.cols.clone() }));
			ties.push(t);
		}
		if bad > 0 {
			eprintln!("rac3: {bad} of {} ties have no colour layout (neutral colours)", ties.len());
		}
		(ties, TieCols { by_record, placed: on })
	}

	/// Per tie record whether the engine has a tie for it (its engine index: the placed records before it).
	pub fn placed(&self) -> &[bool] {
		&self.placed
	}

	/// The tie records of the level (the capture's count: the game's tie instance count).
	pub fn records(&self) -> usize {
		self.by_record.len()
	}

	/// Starts the game-side capture for this level (when the engine has its ties).
	pub fn start(&self) {
		ee_oracle::rc2::tiecap::capture(Some(ee_oracle::rc2::tiecap::TieCap::new(self.by_record.len() as u32)));
	}

	/// Takes the colours the game sent since the last call and writes the ties that changed into the engine.
	pub fn apply(&mut self, gpu: &mut Gpu) {
		let got = ee_oracle::rc2::tiecap::take();
		let (mut stored, mut taken) = (0, 0);
		for (&i, w) in &got {
			if let Some(at) = self.store(i as usize, w) {
				let t = self.by_record[i as usize].as_ref().unwrap();
				stored += 1;
				crate::v3_tiedbg::changed(i, at, w, &t.cols);
				taken += gpu.set_tie_colours(at, &t.cols) as usize;
			}
		}
		crate::v3_tiedbg::note(gpu, self.by_record.iter().flatten().filter(|t| std::env::var("RAC3_TIECOL_HAVE").is_err() || t.have.iter().any(|&h| h)).map(|t| (t.at, t.cols.len())), got.len(), stored, taken);
		ee_oracle::rc2::tiecap::give_back(got);
	}

	/// [R3W11] Writes every tie the game has sent colours for into the engine again (the scene was rebuilt for another terrain
	/// chunk of the same level: its ties are the same records with neutral colours).
	pub fn reapply(&self, gpu: &mut Gpu) {
		for t in self.by_record.iter().flatten().filter(|t| t.have.iter().any(|&h| h)) {
			gpu.set_tie_colours(t.at, &t.cols);
		}
	}

	/// [b19 V] The colours the game already holds in RAM, written into the ties before the engine gets them: the pool range of
	/// each record the game drew last (the same words the capture takes from its chain), so the first native picture after a
	/// level load or a quick load is lit as the PS2 picture instead of at full texture brightness until the capture's first
	/// field (b18 E2: "cold bluish light" in the first fields of a state run, sheet_l18_modes2 n012). `ram` = the 32 MB snapshot
	/// the level load read. A stream whose drawn entries are not all alpha 0x80 (not the colour pool) is skipped. The number of
	/// records seeded.
	pub fn seed(&mut self, ties: &mut [LitTie], ram: &[u8]) -> usize {
		let mut n = 0;
		for (at, i) in self.seeded(ram) {
			if let (Some(x), Some(t)) = (ties.get_mut(at), self.by_record[i].as_ref()) {
				x.cols.clone_from(&t.cols);
				n += 1;
			}
		}
		n
	}

	/// `seed`'s reading: (engine index, record) of every record whose colours the RAM pool changed.
	fn seeded(&mut self, ram: &[u8]) -> Vec<(usize, usize)> {
		let mut out = Vec::new();
		let Some((rec, pool)) = pool_block(ram, self.by_record.len() as u32) else { return out };
		let rd = |a: usize, n: usize| ram.get(a..a + n);
		for i in 0..self.by_record.len() {
			let Some(r) = rd(rec + i * 0x20 + 0x14, 4) else { break };
			let (off, size) = (u16::from_le_bytes([r[0], r[1]]) as usize, u16::from_le_bytes([r[2], r[3]]) as usize);
			if off == 0xffff || size == 0 {
				continue;
			}
			let Some(b) = rd(pool + off * 16, size * 16) else { continue };
			let w: Vec<u32> = b.chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect();
			let Some(t) = self.by_record[i].as_ref() else { continue };
			let Some(j) = t.maps.iter().position(|x| x.1 as usize == w.len()) else { continue };
			if !t.maps[j].0.iter().all(|&e| w.get(e as usize).is_some_and(|x| x >> 24 == 0x80)) {
				continue;
			}
			if let Some(at) = self.store(i, &w) {
				out.push((at, i));
			}
		}
		out
	}

	/// Writes record `i`'s colour words (RGBA8) into its `cols`; Some(engine index) when they changed.
	fn store(&mut self, i: usize, w: &[u32]) -> Option<usize> {
		let t = self.by_record.get_mut(i)?.as_mut()?;
		let j = t.maps.iter().position(|x| x.1 as usize == w.len())?;
		let rgba = |c: u32| c.to_le_bytes().map(|b| b as f32);
		let at = t.base[j];
		let dst = &mut t.cols[at..at + w.len()];
		if t.have[j] && dst.iter().zip(w).all(|(c, &x)| *c == rgba(x)) {
			return None;
		}
		for (c, &x) in dst.iter_mut().zip(w) {
			*c = rgba(x);
		}
		t.have[j] = true;
		t.spread();
		Some(t.at)
	}
}

/// The level-data block {record base, record end = base + 0x20 count, ?, count, pool base} of `count` tie records in `ram`
/// (the signature `ee_oracle::rc2::tiecap` searches): (record base, pool base) as RAM offsets.
fn pool_block(ram: &[u8], count: u32) -> Option<(usize, usize)> {
	if count == 0 {
		return None;
	}
	let w = |a: usize| ram.get(a..a + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap())).unwrap_or(0);
	let ok = |a: usize| w(a + 0xc) == count && w(a) != 0 && (w(a) as usize) < ram.len() && w(a + 4) == w(a).wrapping_add(count * 0x20);
	let a = (0x10_0000..0x20_0000usize).step_by(4).find(|&a| ok(a))?;
	Some(((w(a) & 0x01ff_ffff) as usize, (w(a + 0x10) & 0x01ff_ffff) as usize))
}

impl Tie {
	/// The LODs the game has not sent take their colours from a LOD it did, through the LOD-0 vertices (LOD 0 first).
	fn spread(&mut self) {
		let Some(src) = (0..self.have.len()).find(|&j| self.have[j]) else { return };
		let v0: Vec<[f32; 4]> = self.maps[src].0.iter().map(|&e| self.cols[self.base[src] + e as usize]).collect();
		for j in 0..self.have.len() {
			if self.have[j] {
				continue;
			}
			let n = self.maps[j].1 as usize;
			let mut mapped = vec![false; n];
			for (v, &e) in self.maps[j].0.iter().enumerate() {
				if let (Some(c), Some(x)) = (v0.get(v), self.cols.get_mut(self.base[j] + e as usize)) {
					*x = *c;
					if let Some(m) = mapped.get_mut(e as usize) {
						*m = true;
					}
				}
			}
			if let Some(dst) = self.cols.get_mut(self.base[j]..self.base[j] + n) {
				fill_unmapped(dst, &mapped, &v0);
			}
		}
	}
}

/// [b24 V3] The entries of a LOD stream no LOD-0 vertex maps to (l36: 20 of LOD 1's 44, 17 of LOD 2's 32; class 6369: 169 of 448)
/// kept the neutral 128, so a tie drawn at that LOD (or blended into it by the morph Q) came out at full texture brightness
/// beside its game-lit neighbours: level 36's walls brown-orange where the PS2 shows them teal [C: runs v3d_l36_red / red2 (all
/// tie colours forced red: the walls turn red, so they are these ties), `tests::level_seed_report`]. Each such entry takes the
/// colour of the nearest mapped entry in stream order (the stream runs strip by strip, so the neighbour is on the same strip);
/// a LOD with no mapped entry takes the mean of the sent colours.
fn fill_unmapped(dst: &mut [[f32; 4]], mapped: &[bool], sent: &[[f32; 4]]) {
	let n = dst.len().min(mapped.len());
	// The nearest mapped entry before and after each entry (one pass each way); ties go to the earlier one.
	let mut prev = vec![None; n];
	let mut last = None;
	for k in 0..n {
		if mapped[k] {
			last = Some(k);
		}
		prev[k] = last;
	}
	let mut next = None;
	for k in (0..n).rev() {
		if mapped[k] {
			next = Some(k);
			continue;
		}
		let pick = match (prev[k], next) {
			(Some(p), Some(q)) => Some(if k - p <= q - k { p } else { q }),
			(p, q) => p.or(q),
		};
		dst[k] = pick.map_or_else(|| mean_of(sent), |i| dst[i]);
	}
}

/// The mean colour of `c` (neutral 128 when empty).
fn mean_of(c: &[[f32; 4]]) -> [f32; 4] {
	if c.is_empty() {
		return [128.0; 4];
	}
	let s = c.iter().fold([0f32; 4], |a, x| [a[0] + x[0], a[1] + x[1], a[2] + x[2], a[3] + x[3]]);
	s.map(|v| v / c.len() as f32)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn stored_words_become_rgba_and_unchanged_words_are_skipped() {
		let maps: TieMaps = Arc::new(vec![(vec![0, 1, 2, 3], 4)]);
		let t = Tie { at: 0, base: vec![0], maps, cols: vec![[128.0; 4]; 4], have: vec![false] };
		let mut c = TieCols { by_record: vec![None, Some(t)], placed: vec![false, true] };
		assert_eq!(c.records(), 2);
		let w = [0x8010_2030u32, 0x8000_0000, 0x8040_4040, 0x8001_0203];
		assert_eq!(c.store(1, &w), Some(0));
		assert_eq!(c.by_record[1].as_ref().unwrap().cols[0], [0x30 as f32, 0x20 as f32, 0x10 as f32, 128.0]);
		assert_eq!(c.store(1, &w), None);
		assert_eq!(c.store(1, &w[..3]), None, "a length of no LOD is dropped");
		assert_eq!(c.store(0, &w), None, "a record without a class");
	}

	/// b19 V: `seed` finds the record / pool block by its signature and takes the drawn records' pool words; a record with no
	/// range, and a stream whose entries are not alpha 0x80, keep the neutral colours.
	#[test]
	fn seed_takes_the_ram_pool_of_drawn_records() {
		let maps: TieMaps = Arc::new(vec![(vec![0, 1, 2, 3], 4)]);
		let tie = |at| Tie { at, base: vec![0], maps: maps.clone(), cols: vec![[128.0; 4]; 4], have: vec![false] };
		let mut c = TieCols { by_record: vec![Some(tie(0)), Some(tie(1)), Some(tie(2))], placed: vec![true; 3] };
		let mut ram = vec![0u8; 0x40_0000];
		let put = |ram: &mut Vec<u8>, a: usize, v: u32| ram[a..a + 4].copy_from_slice(&v.to_le_bytes());
		let (blk, rec, pool) = (0x1e_0ed4usize, 0x30_0000u32, 0x38_0000u32);
		for (o, v) in [(0, rec), (4, rec + 3 * 0x20), (8, rec + 3 * 0x20), (0xc, 3), (0x10, pool)] {
			put(&mut ram, blk + o, v);
		}
		// Record 0: offset 2 qwords, 1 qword (4 words); record 1: no range; record 2: offset 0, words not alpha 0x80.
		for (i, w) in [(0usize, 2u32 | 1 << 16), (1, 0xffff | 1 << 16), (2, 1 << 16)] {
			put(&mut ram, rec as usize + i * 0x20 + 0x14, w);
		}
		for k in 0..4 {
			put(&mut ram, pool as usize + 32 + k * 4, 0x8000_0010 + k as u32);
			put(&mut ram, pool as usize + k * 4, 0x1234_5678);
		}
		assert_eq!(c.seeded(&ram), [(0, 0)]);
		assert_eq!(c.by_record[0].as_ref().unwrap().cols.iter().map(|x| x[0]).collect::<Vec<_>>(), [16.0, 17.0, 18.0, 19.0]);
		assert_eq!(c.by_record[2].as_ref().unwrap().cols, vec![[128.0; 4]; 4]);
		assert!(c.by_record[0].as_ref().unwrap().have[0] && !c.by_record[2].as_ref().unwrap().have[0]);
		assert_eq!(c.store(0, &[0x8000_0010, 0x8000_0011, 0x8000_0012, 0x8000_0013]), None, "the capture's same words change nothing");
		assert_eq!(TieCols::default().seed(&mut [], &ram), 0);
	}

	/// R&C3 classes ship up to three LODs: a stream of LOD 1's length fills LOD 1 and reaches the LOD-0 vertices through the map.
	#[test]
	fn a_far_lod_stream_colours_its_lod_and_spreads_to_lod_0() {
		let maps: TieMaps = Arc::new(vec![(vec![0, 1, 4, 5], 8), (vec![0, 0, 1, 1], 4)]);
		let t = Tie { at: 3, base: vec![0, 8], maps, cols: vec![[128.0; 4]; 12], have: vec![false; 2] };
		let mut c = TieCols { by_record: vec![Some(t)], placed: vec![true] };
		let w = [0x8000_0010u32, 0x8000_0020, 0x8000_0030, 0x8000_0040];
		assert_eq!(c.store(0, &w), Some(3));
		let t = c.by_record[0].as_ref().unwrap();
		assert_eq!((t.have[0], t.have[1]), (false, true));
		assert_eq!(t.cols[8..12].iter().map(|c| c[0]).collect::<Vec<_>>(), [16.0, 32.0, 48.0, 64.0]);
		assert_eq!([t.cols[0][0], t.cols[1][0], t.cols[4][0], t.cols[5][0]], [16.0, 16.0, 32.0, 32.0], "LOD-0 vertices take their nearest LOD-1 entry");
		// [b24 V3] (was "padding keeps the neutral colour"): an unmapped entry (padding, or a vertex no LOD-1 entry maps to) takes
		// the nearest mapped entry's colour (`fill_unmapped`); padding is never drawn, so only the drawn ones change the picture.
		assert_eq!([t.cols[2][0], t.cols[3][0], t.cols[6][0], t.cols[7][0]], [16.0, 32.0, 32.0, 32.0]);
	}

	/// The resident records of a RAM dump: (record, pool words).
	fn resident(ram: &[u8]) -> Vec<(usize, Vec<u32>)> {
		let u32_at = |a: usize| u32::from_le_bytes(ram[a..a + 4].try_into().unwrap());
		let (rec, count, pool) = (u32_at(0x1e0ed4) as usize, u32_at(0x1e0ed4 + 0xc) as usize, u32_at(0x1e0ed4 + 0x10) as usize & 0x01ff_ffff);
		let u16_at = |a: usize| u16::from_le_bytes([ram[a], ram[a + 1]]) as usize;
		(0..count)
			.map(|i| (i, u16_at(rec + i * 0x20 + 0x14), u16_at(rec + i * 0x20 + 0x16)))
			.filter(|&(_, o, s)| o != 0xffff && s != 0)
			.map(|(i, o, s)| (i, (0..s * 4).map(|k| u32_at(pool + o * 16 + k * 4)).collect()))
			.collect()
	}

	/// Veldin (env RC3_ISO, RC3_RAM): every resident record's pool range is the padded colour stream of ONE decoded LOD of its
	/// class (R&C3 classes have up to three LODs; a far tie holds LOD 1 / 2's shorter stream), `store` takes it, the stream's
	/// used entries are RGBA8 with alpha 0x80, and vertices at one position get one colour (the stream order is the packet order).
	#[test]
	#[ignore]
	fn veldin_tie_layouts_fit_the_ram_pool() {
		let l = rac_formats::rc3::level::load_level(&std::env::var("RC3_ISO").expect("RC3_ISO"), 1).unwrap();
		let (ties, mut c) = placed(&l, &[]).unwrap();
		let ram = std::fs::read(std::env::var("RC3_RAM").expect("RC3_RAM")).unwrap();
		assert_eq!(u32::from_le_bytes(ram[0x1e0ee0..0x1e0ee4].try_into().unwrap()) as usize, c.records());
		let cls = rac_formats::rc2::gameplay::tie_placements(&l.gameplay).unwrap();
		let res = resident(&ram);
		// (stored, per sent LOD, coincident vertex pairs, of them one colour, far-apart pairs, of them one colour, alpha not 0x80, rgb sum, entries)
		let (mut ok, mut lods, mut pairs, mut same, mut far, mut far_same, mut alpha, mut sum, mut used) = (0, [0; 3], 0u64, 0u64, 0u64, 0u64, 0u64, [0f64; 3], 0u64);
		let (mut kinds, mut shifted, mut gap, mut far_gap) = ([[0u64; 2]; 3], [0u64; 2], 0f64, 0f64);
		// Per sent LOD: [pairs at one position with two stream entries, of them one colour].
		let mut apart = [[0u64; 2]; 3];
		let (mut bands, mut picks): (std::collections::BTreeMap<(u32, [i32; 3], usize), [[f32; 2]; 3]>, _) = (Default::default(), [0; 2]);
		for (i, w) in &res {
			let Some(at) = c.store(*i, w) else {
				eprintln!("veldin: record {i} class {}: {} pool words fit no LOD", cls[*i].0, w.len());
				continue;
			};
			ok += 1;
			let t = c.by_record[*i].as_ref().unwrap();
			let j = t.have.iter().position(|&h| h).unwrap();
			lods[j] += 1;
			let (lo, hi) = (t.base[j], t.base[j] + t.maps[j].1 as usize);
			let tie = &ties[at];
			let k = (0..3).find(|&k| tie.slots[k].iter().all(|s| (lo..hi).contains(&s.0[0]))).expect("the sent LOD's mesh");
			let (pos, slots) = (&tie.lods[k].positions, &tie.slots[k]);
			let col = |v: usize| t.cols[slots[v].0[0]];
			// The game's LOD against the distance from the eye (camera block 0x1e7800 + 0x30, 1 / 1024 m) and the class distances.
			let eye: [f32; 3] = std::array::from_fn(|n| f32::from_le_bytes(ram[0x1e7830 + n * 4..0x1e7834 + n * 4].try_into().unwrap()) / 1024.0);
			let d = (0..3).map(|n| (tie.cull.centre[n] - eye[n]).powi(2)).sum::<f32>().sqrt();
			let e = bands.entry((cls[*i].0, tie.cull.lod.map(|x| x as i32), t.maps.len())).or_insert([[f32::MAX, 0.0]; 3]);
			e[j] = [e[j][0].min(d), e[j][1].max(d)];
			picks[(rac_formats::ties::tie_pick_open(&tie.cull, d).0 == k) as usize] += 1;
			if std::env::var("RC3_TIE_DUMP").is_ok_and(|x| x.parse() == Ok(*i)) {
				for v in 0..pos.len() {
					eprintln!("dump {i} lod {k}: v {v} entry {} pos {:?} morph {} rgb {:?}", slots[v].0[0] - lo, [0, 1, 2].map(|n| ((pos[v][n] - pos[0][n]) * 100.0).round() / 100.0), tie.morph[k][v] != [0.0; 3], &col(v)[..3]);
				}
			}
			let mut first: HashMap<[u32; 3], usize> = HashMap::new();
			for v in 0..pos.len() {
				let x = col(v);
				alpha += (x[3] != 128.0) as u64;
				used += 1;
				(0..3).for_each(|n| sum[n] += x[n] as f64);
				let o = (v + pos.len() / 2) % pos.len();
				if pos[o] != pos[v] {
					far += 1;
					far_same += (col(o) == x) as u64;
					far_gap += (0..3).map(|n| (col(o)[n] - x[n]).abs()).fold(0.0, f32::max) as f64;
				}
				if let Some(&u) = first.get(&pos[v].map(f32::to_bits)) {
					pairs += 1;
					same += (col(u) == x) as u64;
					// By kind (a morphing vertex is a fat one): 0 regular pair, 1 mixed, 2 fat pair.
					let kind = (tie.morph[k][u] != [0.0; 3]) as usize + (tie.morph[k][v] != [0.0; 3]) as usize;
					if slots[u].0[0] != slots[v].0[0] {
						apart[j][0] += 1;
						apart[j][1] += (col(u) == x) as u64;
					}
					kinds[kind][0] += 1;
					kinds[kind][1] += (col(u) == x) as u64;
					// The same pair with v's entry one earlier / later in the stream.
					for (n, d) in [-1isize, 1].into_iter().enumerate() {
						let e = (slots[v].0[0] as isize + d).clamp(lo as isize, hi as isize - 1) as usize;
						shifted[n] += (col(u) == t.cols[e]) as u64;
					}
					if col(u) != x {
						gap += (0..3).map(|n| (col(u)[n] - x[n]).abs()).fold(0.0, f32::max) as f64;
					}
				} else {
					first.insert(pos[v].map(f32::to_bits), v);
				}
			}
		}
		eprintln!("veldin: {} ties, {} resident records, {ok} stored (LOD 0 / 1 / 2: {lods:?})", ties.len(), res.len());
		eprintln!("veldin: {used} drawn vertices, alpha not 0x80: {alpha}, mean rgb {:?}", sum.map(|s| (s / used.max(1) as f64).round()));
		eprintln!("veldin: vertices at one position with one colour {same} of {pairs}; unrelated vertex pairs with one colour {far_same} of {far}");
		eprintln!("veldin: by kind [pairs, one colour] regular {:?}, mixed {:?}, fat {:?}; with the entry one earlier / later {shifted:?}", kinds[0], kinds[1], kinds[2]);
		for ((class, lod, n), b) in &bands {
			let band = |x: [f32; 2]| if x[1] == 0.0 { String::from("-") } else { format!("{:.0}..{:.0}", x[0], x[1]) };
			eprintln!("veldin: class {class} ({n} LODs, class distances {lod:?}): eye distance of the records the game drew at LOD 0 {}, 1 {}, 2 {}", band(b[0]), band(b[1]), band(b[2]));
		}
		eprintln!("veldin: `tie_pick_open` at the eye distance picks another LOD than the game / the game's: {picks:?}");
		eprintln!("veldin: pairs at one position with two stream entries [pairs, one colour] per sent LOD: {apart:?}");
		eprintln!("veldin: mean largest channel gap: differing pairs at one position {:.1}, unrelated pairs {:.1}", gap / (pairs - same).max(1) as f64, far_gap / (far - far_same).max(1) as f64);
		assert_eq!(ok, res.len());
		assert!(ok > 0 && alpha == 0 && same * 2 >= pairs && same > shifted[0] * 2 && same > shifted[1] * 2, "the stream order is not the packet order");
	}

	/// Levels 1, 2, 5, 11 (env RC3_ISO): `store` tells the LODs apart by stream length; classes with two equal lengths are counted.
	#[test]
	#[ignore]
	fn lod_stream_lengths_census() {
		for id in [1, 2, 5, 11] {
			let l = rac_formats::rc3::level::load_level(&std::env::var("RC3_ISO").expect("RC3_ISO"), id).unwrap();
			let (mut n, mut by_lods, mut twins) = (0, [0; 4], Vec::new());
			for e in l.table(0x20, 32).unwrap() {
				let (start, cid) = (u32::from_le_bytes(e[0..4].try_into().unwrap()) as usize, u32::from_le_bytes(e[4..8].try_into().unwrap()));
				let m = l.block(start).and_then(|d| rac_formats::ties::tie_colour_maps(l.game, d, &e[16..32])).unwrap_or_default();
				n += 1;
				by_lods[m.len()] += 1;
				if (0..m.len()).any(|a| (0..a).any(|b| m[a].1 == m[b].1)) {
					twins.push((cid, m.iter().map(|x| x.1).collect::<Vec<_>>()));
				}
			}
			eprintln!("level {id}: {n} tie classes, with 0 / 1 / 2 / 3 decoded LODs {by_lods:?}, equal stream lengths: {twins:?}");
			assert_eq!(by_lods[0], 0);
		}
	}

	/// [K14] Level 16 (env RC3_ISO, RC3_RAM = a dump of a level 16 run): per 100 m band of eye distance, how many tie records the game
	/// holds a colour stream for and how many of those `store` accepts (the far skyline's ties).
	#[test]
	#[ignore]
	fn level16_far_ties_have_game_colours() {
		let l = rac_formats::rc3::level::load_level(&std::env::var("RC3_ISO").expect("RC3_ISO"), 16).unwrap();
		let (ties, mut c) = placed(&l, &[]).unwrap();
		let ram = std::fs::read(std::env::var("RC3_RAM").expect("RC3_RAM")).unwrap();
		let g = 0x1e1014;
		let u32_at = |a: usize| u32::from_le_bytes(ram[a..a + 4].try_into().unwrap());
		let u16_at = |a: usize| u16::from_le_bytes([ram[a], ram[a + 1]]) as usize;
		let (rec, count, pool) = (u32_at(g) as usize, u32_at(g + 0xc) as usize, u32_at(g + 0x10) as usize & 0x01ff_ffff);
		eprintln!("l16: ram records {count}, level records {}", c.records());
		// The level's camera basis (level 16: 0x1e7940), eye x1024 at +0x30.
		let e0 = crate::addrs::Addrs::find(&ram).map_or(0x1e7800, |a| a.basis) as usize + 0x30;
		let eye: [f32; 3] = std::array::from_fn(|n| f32::from_le_bytes(ram[e0 + n * 4..e0 + 4 + n * 4].try_into().unwrap()) / 1024.0);
		eprintln!("l16: eye {eye:?}");
		let mut band = std::collections::BTreeMap::<usize, [u32; 4]>::new();
		for i in 0..count.min(c.records()) {
			let Some(t) = c.by_record[i].as_ref() else { continue };
			let d = (0..3).map(|n| (ties[t.at].cull.centre[n] - eye[n]).powi(2)).sum::<f32>().sqrt();
			let (o, s) = (u16_at(rec + i * 0x20 + 0x14), u16_at(rec + i * 0x20 + 0x16));
			let res = o != 0xffff && s != 0;
			let w: Vec<u32> = if res { (0..s * 4).map(|k| u32_at(pool + o * 16 + k * 4)).collect() } else { Vec::new() };
			let e = band.entry((d / 100.0) as usize).or_default();
			e[0] += 1;
			e[1] += res as u32;
			if res && c.store(i, &w).is_some() {
				e[2] += 1;
			}
		}
		for (b, e) in &band {
			eprintln!("l16: {}..{} m: {} records, {} with a colour stream, {} stored", b * 100, b * 100 + 100, e[0], e[1], e[2]);
		}
		// [K2] The records' draw distances (gameplay +4) and the far skyline records the PS2 drew past 720 m in the dump.
		let mut dists = std::collections::BTreeMap::<i64, u32>::new();
		for t in &ties {
			*dists.entry(t.cull.dist as i64).or_default() += 1;
		}
		eprintln!("l16: record draw distances {dists:?}");
		for i in [534, 1292, 1294, 1443, 1453, 1455] {
			if let Some(t) = c.by_record.get(i).and_then(|t| t.as_ref()) {
				let k = &ties[t.at].cull;
				eprintln!("l16: record {i}: dist {} lod {:?} radius {} centre {:?}", k.dist, k.lod, k.radius, k.centre);
			}
		}
	}

	/// [b24 V3] Any level (env RC3_ISO, RC3_LV, RC3_RAM = the eeMemory of a quick save of that level): per resident record its
	/// class, pool words, the class's LOD stream lengths, whether `seed` stores it and the mean colour the engine tie then holds.
	#[test]
	#[ignore]
	fn level_seed_report() {
		let lv: usize = std::env::var("RC3_LV").expect("RC3_LV").parse().unwrap();
		let l = rac_formats::rc3::level::load_level(&std::env::var("RC3_ISO").expect("RC3_ISO"), lv).unwrap();
		let (mut ties, mut c) = placed(&l, &[]).unwrap();
		let ram = std::fs::read(std::env::var("RC3_RAM").expect("RC3_RAM")).unwrap();
		let cls = rac_formats::rc2::gameplay::tie_placements(&l.gameplay).unwrap();
		let before: Vec<[f32; 4]> = ties.iter().map(|t| mean(&t.cols)).collect();
		let seeded = c.seed(&mut ties, &ram);
		eprintln!("l{lv}: {} records, {} engine ties, seeded {seeded}", c.records(), ties.len());
		let (rec, _) = pool_block(&ram, c.records() as u32).expect("pool block");
		let u16_at = |a: usize| u16::from_le_bytes([ram[a], ram[a + 1]]) as usize;
		for i in 0..c.records() {
			let (o, s) = (u16_at(rec + i * 0x20 + 0x14), u16_at(rec + i * 0x20 + 0x16));
			if o == 0xffff || s == 0 {
				continue;
			}
			let t = c.by_record[i].as_ref();
			let lens: Vec<u32> = t.map(|t| t.maps.iter().map(|m| m.1).collect()).unwrap_or_default();
			let at = t.map(|t| t.at);
			eprintln!("l{lv}: rec {i} class {} pool {} words lods {lens:?} at {at:?} mean before {:?} after {:?} centre {:?}", cls[i].0, s * 4, at.map(|a| before[a]), at.map(|a| mean(&ties[a].cols)), at.map(|a| ties[a].cull.centre));
			if let Some(t) = t {
				// Per LOD: entries still neutral 128 after the seed / spread, of the LOD's stream length; LOD-0 vertices mapped.
				let neutral: Vec<(usize, u32, usize)> = (0..t.maps.len())
					.map(|j| (ties[t.at].cols[t.base[j]..t.base[j] + t.maps[j].1 as usize].iter().filter(|c| c[..3] == [128.0; 3]).count(), t.maps[j].1, t.maps[j].0.len()))
					.collect();
				eprintln!("l{lv}: rec {i} neutral per LOD (left, of, lod0 verts) {neutral:?}");
			}
		}
	}

	/// [b24 V3] Unmapped LOD entries take the nearest mapped entry's colour; with none mapped, the sent mean; mapped ones stay.
	#[test]
	fn unmapped_lod_entries_take_the_nearest_mapped_colour() {
		let (a, b) = ([10.0, 20.0, 30.0, 128.0], [50.0, 60.0, 70.0, 128.0]);
		let mut d = vec![[128.0; 4], a, [128.0; 4], [128.0; 4], [128.0; 4], b, [128.0; 4]];
		fill_unmapped(&mut d, &[false, true, false, false, false, true, false], &[]);
		assert_eq!(d, vec![a, a, a, a, b, b, b]);
		let mut e = vec![[128.0; 4]; 3];
		fill_unmapped(&mut e, &[false; 3], &[a, b]);
		assert_eq!(e, vec![[30.0, 40.0, 50.0, 128.0]; 3]);
		// A tie whose LOD 1 has an entry no LOD-0 vertex maps to: it is no longer left neutral after a LOD-0 store.
		let maps: TieMaps = Arc::new(vec![(vec![0, 1, 2], 3), (vec![0, 0, 1], 3)]);
		let mut t = Tie { at: 0, base: vec![0, 3], maps, cols: vec![[128.0; 4]; 6], have: vec![true, false] };
		t.cols[..3].copy_from_slice(&[a, a, b]);
		t.spread();
		assert_eq!(&t.cols[3..], &[a, b, b]);
	}

	fn mean(c: &[[f32; 4]]) -> [f32; 4] {
		let n = c.len().max(1) as f32;
		let s = c.iter().fold([0f32; 4], |a, x| [a[0] + x[0], a[1] + x[1], a[2] + x[2], a[3] + x[3]]);
		s.map(|v| (v / n).round())
	}
}
