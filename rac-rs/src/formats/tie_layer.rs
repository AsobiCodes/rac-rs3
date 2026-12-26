//! [b14 G] R&C3's tie gloss / glow layer (rac3/tie_gloss.rs bakes and the engine's retail_glow_layer.rs draws it). A class whose
//! LAST material record sets GS ALPHA 0x58 (Cs * Ad + Cd, gloss) or 0x68 (Cs * FIX + Cd, glow) has its packets with control byte
//! +0x20 bit 0 drawn a second time by VU1 (tie_full.s MSCAL 0x70 -> L_2048): every strip of such a packet again, with the
//! packet's constant colour and that last material.
//! Here: which LOD 0 faces of the class mesh belong to layer packets (b18 G4: the packets the EE sends a layer pass for, entry
//! +0xe generator bits + a layer block; not the control byte flag), with each vertex's normal. Off (no cost) unless `tie_layer` runs.

use crate::bytes::{i16_at, span, u16_at, u32_at, R};
use crate::gamelayout::{layout, Game};
use std::cell::RefCell;

thread_local! {
	/// While `tie_layer` decodes a class: per packet (the mesh's face count after it, layer flag). None = off (every other call).
	static PACKETS: RefCell<Option<Vec<(usize, bool)>>> = const { RefCell::new(None) };
}

/// Called by `tie_mesh_full` after each packet: `faces_end` = the mesh's face count so far, `ctl20` = the packet's control byte
/// +0x20. A no-op unless `tie_layer` is decoding.
pub(crate) fn packet_done(faces_end: usize, ctl20: u8) {
	PACKETS.with(|p| {
		if let Some(v) = p.borrow_mut().as_mut() {
			v.push((faces_end, ctl20 & 1 != 0));
		}
	});
}

/// The layer of a tie class: the last material's texture (the class entry's remap), its ALPHA (0x58 / 0x68), FIX byte and GS
/// clamp per axis, and the LOD 0 faces it redraws (indices into the class mesh's faces, of `mesh_faces`).
#[derive(Clone, Debug, PartialEq)]
pub struct TieLayer {
	pub texture: u8,
	pub alpha: u32,
	pub fix: u8,
	pub clamp: [bool; 2],
	pub faces: Vec<usize>,
	pub mesh_faces: usize,
	/// [b18 G4] Per class mesh vertex (LOD 0, `mesh_faces`' mesh): the object-space normal of the packet's layer block (`normal`),
	/// zero where the packet has none.
	pub normals: Vec<[f32; 3]>,
	/// [b18 G4] Per entry of `faces`: the packet's reflection generator (`GEN_A`, `GEN_B`; 0 = none / no layer block).
	pub gens: Vec<u8>,
}

/// L22 / L21 layer packets carry 0x0a = A.
pub const GEN_A: u8 = 2;
pub const GEN_B: u8 = 4;

/// [b18 G4] A packed layer-block normal word: x = sext11(bits 0..10) * 4 / 4096, y = sext11(bits 11..21)
/// * 4 / 4096, z = sext10(bits 22..31) * 8 / 4096 (|n| about 1).
pub fn normal(w: u32) -> [f32; 3] {
	let s = |v: u32, bits: u32| ((v << (32 - bits)) as i32 >> (32 - bits)) as f32;
	[s(w & 0x7ff, 11) * 4.0 / 4096.0, s(w >> 11 & 0x7ff, 11) * 4.0 / 4096.0, s(w >> 22, 10) * 8.0 / 4096.0]
}

/// [b18 G4] One LOD 0 packet's layer block: the colour stream base the mesh decode gives its vertices (`tie_mesh_full`
/// `stream_index`), the packet's generator bits (entry +0xe & 6) and its normals by packet vertex (regular then fat).
struct Block {
	base: u32,
	generator: u8,
	normals: Vec<[f32; 3]>,
}

/// None unless the colour is there and the counts add up to the packet's vertex count `verts`.
fn block_normals(data: &[u8], at: usize, verts: usize) -> Option<Vec<[f32; 3]>> {
	let w = |o: usize| u32_at(data, at + o).ok();
	if (w(0x10)?, w(0x14)?, w(0x18)?, w(0x1c)?) != (0xff, 0xff, 0xff, 0x80) || w(0x20)? as usize + w(0x24)? as usize != verts || verts == 0 {
		return None;
	}
	(0..verts).map(|k| u32_at(data, at + 0x30 + k * 4).ok().map(normal)).collect()
}

/// [b18 G4] The layer blocks of a class's LOD 0 packets (`tie_mesh_full`'s walk: same table, same stream bases).
fn blocks(game: Game, data: &[u8]) -> R<Vec<Block>> {
	let header = crate::rc2::gameplay::tie_header(game, span(data, 0, 0x70)?);
	let table_at = u32_at(&header, 0)? as usize;
	let table = span(data, table_at, header[0x20] as usize * 16)?;
	let mut base = 0u32;
	let mut out = Vec::new();
	for entry in table.chunks_exact(16) {
		let start = table_at + u32_at(entry, 0)? as usize;
		let dinky = span(data, start, entry[8] as usize * 16)?.get(0x28).copied().unwrap_or(0) as usize;
		let packed = entry[9] as usize * 16;
		let regular = dinky.saturating_sub(4) * 8;
		let verts = regular / 16 + packed.saturating_sub(regular) / 24;
		let normals = if entry[0xb] == 0 { Vec::new() } else { block_normals(data, start + entry[0xb] as usize * 16, verts).unwrap_or_default() };
		out.push(Block { base, generator: entry[0xe] & (GEN_A | GEN_B), normals });
		base += (entry[10] as u32 + 3) & !3;
	}
	Ok(out)
}

/// [b18 G4] Per mesh vertex its normal and per vertex its packet's generator, from each vertex's colour stream index
/// (`stream`, `tie_mesh_full`) and the packets' blocks.
fn vertex_normals(stream: &[u32], blocks: &[Block]) -> (Vec<[f32; 3]>, Vec<u8>) {
	stream
		.iter()
		.map(|&i| {
			let Some(b) = blocks.iter().rev().find(|b| b.base <= i) else { return ([0.0; 3], 0) };
			match b.normals.get((i - b.base) as usize) {
				Some(&n) => (n, b.generator),
				None => ([0.0; 3], 0),
			}
		})
		.unzip()
}

/// The faces of the flagged packets: `packets` = (face count after the packet, flag) in packet order.
fn flagged(packets: &[(usize, bool)]) -> Vec<usize> {
	let (mut out, mut start) = (Vec::new(), 0);
	for &(end, on) in packets {
		if on && end > start {
			out.extend(start..end);
		}
		start = start.max(end);
	}
	out
}

/// The last material record of a class (80 bytes) when it is a layer: (ALPHA, FIX), else None.
fn layer_mode(record: &[u8]) -> Option<(u32, u8)> {
	let alpha = u32_at(record, 0x40).ok()?;
	(u32_at(record, 0x48).ok()? == 0x42 && matches!(alpha, 0x58 | 0x68)).then(|| (alpha, record[0x44]))
}

/// The layer of the tie class `data` (`remap`: the class entry's texture indices by material), None when its last material is
/// not a gloss / glow one or no packet is flagged.
pub fn tie_layer(game: Game, data: &[u8], remap: &[u8]) -> R<Option<TieLayer>> {
	let header = crate::rc2::gameplay::tie_header(game, span(data, 0, 0x70)?);
	let count = header[0x23] as usize;
	if count == 0 || count > remap.len() {
		return Ok(None);
	}
	let last = span(data, u32_at(&header, 0x2c)? as usize + (count - 1) * 80, 80)?;
	let Some((alpha, fix)) = layer_mode(last) else { return Ok(None) };
	let wrap = if layout(game).tie_clamp_state { super::tie_wrap(last) } else { 0 };
	PACKETS.with(|p| *p.borrow_mut() = Some(Vec::new()));
	let mut stream = Vec::new();
	let mesh = super::tie_mesh_full(game, data, remap, String::new(), 0, &mut stream, &mut 0);
	let packets = PACKETS.with(|p| p.borrow_mut().take()).unwrap_or_default();
	let mesh = mesh?.0;
	let mesh_faces = mesh.faces.len();
	// [b18 G4] The layer packets are the ones the EE renderer sends a layer pass for: generator bits in entry +0xe and a layer
	// block (0x4bb6c4 [C]).
	let blocks = blocks(game, data)?;
	let on: Vec<(usize, bool)> = packets.iter().zip(&blocks).map(|(&(end, _), b)| (end, b.generator != 0 && !b.normals.is_empty())).collect();
	let faces = flagged(&on);
	if faces.is_empty() {
		return Ok(None);
	}
	let (normals, vgen) = vertex_normals(&stream, &blocks);
	// A face's generator: its first vertex's packet (a face never spans packets).
	let gens = faces.iter().map(|&f| mesh.faces.get(f).and_then(|(_, v)| vgen.get(v[0] as usize)).copied().unwrap_or(0)).collect();
	Ok(Some(TieLayer { texture: remap[count - 1], alpha, fix, clamp: [wrap & 1 != 0, wrap & 2 != 0], faces, mesh_faces, normals, gens }))
}

/// [b19 G] The RAW palette alpha of every authored mip of every texture of one group (`Level::mip_chains`' layout: mips 0 and 1
/// in the core pixels, 2 and 3 in the GS RAM section at the entry's +0xc / +0xe; palette CBP +10, CSM1 index swap as
/// `Level::raw_alphas`): per texture index the levels as (width, height, alphas); None for an empty or unreadable slot. The
/// tie gloss layer's weight is the frame alpha the base draw leaves, and the PS2 draws the base at a mip level (the GS LOD of
/// TEX1 K and Q): at level 22's cables / spikes the farther mips carry far lower alphas than level 0.
pub fn raw_alpha_mips(l: &crate::level::Level, group: crate::level::TextureGroup) -> R<Vec<Option<Vec<(usize, usize, Vec<u8>)>>>> {
	let gs = l.sections[3].as_deref().ok_or("no gs_ram section")?;
	let base = u32_at(&l.index, crate::level::TEXTURE_BASE)? as usize;
	let mut out = Vec::new();
	for e in l.table(group as usize, 16)? {
		let (pixels, w, h) = (u32_at(e, 0)? as usize, u16_at(e, 4)? as usize, u16_at(e, 6)? as usize);
		let (mips, cbp) = (mip_levels(i16_at(e, 8)?), u16_at(e, 10)? as usize);
		let Ok(pal) = span(gs, cbp * 256, 1024) else {
			out.push(None);
			continue;
		};
		if w == 0 || h == 0 {
			out.push(None);
			continue;
		}
		let alpha = |i: u8| pal[((i as usize & !0x18) | ((i as usize & 8) << 1) | ((i as usize & 0x10) >> 1)) * 4 + 3];
		let mut chain = Vec::new();
		let mut at = base + pixels;
		for k in 0..mips {
			let (mw, mh) = ((w >> k).max(1), (h >> k).max(1));
			let px = if k < 2 {
				let p = span(&l.core, at, mw * mh);
				at += mw * mh;
				p
			} else {
				u16_at(e, 8 + 2 * k).and_then(|b| span(gs, b as usize * 256, mw * mh))
			};
			let Ok(px) = px else { break };
			chain.push((mw, mh, px.iter().map(|&i| alpha(i)).collect()));
		}
		out.push((!chain.is_empty()).then_some(chain));
	}
	Ok(out)
}

/// [b20 F2, review 19 A n3] A texture entry's mip count as `level.rs` `mip_chains` takes it (`as usize`, then 1..=4: a negative
/// count is 4 levels there), so the weight and layer chains of one texture always agree.
fn mip_levels(n: i16) -> usize {
	(n as usize).clamp(1, 4)
}

#[cfg(test)]
mod tests {
	#[test]
	fn the_mip_count_matches_the_level_chains() {
		assert_eq!([0i16, 1, 3, 4, 9, -1, i16::MIN].map(super::mip_levels), [1, 1, 3, 4, 4, 4, 4]);
	}

	use super::*;

	#[test]
	fn flagged_takes_the_faces_of_flagged_packets() {
		assert_eq!(flagged(&[(4, false), (7, true), (7, true), (9, false), (12, true)]), vec![4, 5, 6, 9, 10, 11]);
		assert!(flagged(&[(3, false)]).is_empty());
	}

	#[test]
	fn packet_done_is_off_outside_tie_layer() {
		packet_done(5, 1);
		assert!(PACKETS.with(|p| p.borrow().is_none()));
		PACKETS.with(|p| *p.borrow_mut() = Some(Vec::new()));
		packet_done(5, 1);
		packet_done(8, 0x40);
		assert_eq!(PACKETS.with(|p| p.borrow_mut().take()), Some(vec![(5, true), (8, false)]));
	}

	fn record(alpha: u32, reg: u32, fix: u8) -> Vec<u8> {
		let mut r = vec![0u8; 80];
		r[0x40..0x44].copy_from_slice(&alpha.to_le_bytes());
		r[0x44] = fix;
		r[0x48..0x4c].copy_from_slice(&reg.to_le_bytes());
		r
	}

	/// [b18 G4] The first normals of the L22 packet in RAM at 0x18ccaa0: unit length, decoded fields.
	#[test]
	fn normal_decodes_the_packed_word() {
		let n = normal(0x30e2_7000);
		assert_eq!(n, [0.0, -946.0 * 4.0 / 4096.0, 195.0 * 8.0 / 4096.0]);
		for w in [0x30e2_7000u32, 0x08e9_72d2, 0x22ab_22d4, 0x5aa9_6000, 0x7673_c800] {
			let n = normal(w);
			let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
			assert!((l - 1.0).abs() < 0.02, "{w:#x}: {l}");
		}
		assert_eq!(normal(0x7ff), [-4.0 / 4096.0, 0.0, 0.0]);
	}

	/// [b18 G4] The block is found after the stream (colour qword, count, normals) and only with the packet's vertex count.
	#[test]
	fn block_normals_need_the_colour_qword_and_the_count() {
		let mut d = vec![0u8; 0x20];
		for w in [0xffu32, 0xff, 0xff, 0x80, 1, 1, 0, 0, 0x30e2_7000, 0x7ff] {
			d.extend(w.to_le_bytes());
		}
		assert_eq!(block_normals(&d, 0x10, 2), Some(vec![normal(0x30e2_7000), normal(0x7ff)]));
		assert_eq!(block_normals(&d, 0x10, 3), None);
		assert_eq!(block_normals(&d, 0, 2), None);
		assert_eq!(block_normals(&vec![0u8; 0x80], 0, 2), None);
	}

	/// [b18 G4] Each vertex takes the normal of its packet's block at its stream index minus the block's base.
	#[test]
	fn vertex_normals_follow_the_stream_bases() {
		let blocks = [Block { base: 0, generator: GEN_A, normals: vec![[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]] }, Block { base: 4, generator: GEN_B, normals: vec![[0.0, 0.0, 1.0]] }];
		let (n, g) = vertex_normals(&[1, 0, 4, 5], &blocks);
		assert_eq!(n, vec![[0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0; 3]]);
		assert_eq!(g, vec![GEN_A, GEN_A, GEN_B, 0]);
	}

	#[test]
	fn layer_mode_reads_the_alpha_register() {
		assert_eq!(layer_mode(&record(0x58, 0x42, 0)), Some((0x58, 0)));
		assert_eq!(layer_mode(&record(0x68, 0x42, 0x30)), Some((0x68, 0x30)));
		assert_eq!(layer_mode(&record(0x44, 0x42, 0)), None);
		assert_eq!(layer_mode(&record(0x58, 0x14, 0)), None);
	}

	#[test]
	fn a_class_without_a_layer_material_has_no_layer() {
		// R&C1 header layout (tie_header keeps it): material count +0x23, records at u32 +0x2c.
		let mut d = vec![0u8; 0x70];
		d[0x23] = 2;
		d[0x2c..0x30].copy_from_slice(&0x70u32.to_le_bytes());
		d.extend(record(0x58, 0x42, 0));
		d.extend(record(0x20, 0x42, 0));
		assert_eq!(tie_layer(Game::Rc1, &d, &[1, 2]).unwrap(), None);
		assert_eq!(tie_layer(Game::Rc1, &d, &[1]).unwrap(), None);
		assert!(PACKETS.with(|p| p.borrow().is_none()));
	}
}
