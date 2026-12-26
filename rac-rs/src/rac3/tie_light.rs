//! The painted light of the disc's own fixtures where they stand instead of our bodies (own_places.rs). The game hands a tie's colours over only
//! when it draws it, so these pieces had the neutral 128: twice as bright as on the PS2 and without the blue of the room. The level file has them:
//! gameplay +0x94, a list by tie record {i16 record, i16 n, then n u16: base r g b (bytes), shift (byte), n - 2 colours of 5 bits} [C: a vertex's own
//! light = base + (colour * 8 >> shift), save 0155, 11 drawn ties of map 3]. The light pair of the instance (record +0x50, gameplay +0x04) comes on
//! top, per vertex by its normal; the mean over a body is a quarter of both colours [C: the same 11 ties, within 4 of 255]. One colour a body: the
//! light's course over it is ours. RAC_TUNE own_tie_light: 0 = neutral as before (seen on S34, saves 0032 0155 0156), else a factor on that light.
use rac_formats::{gameplay::DirLight, ties::LitTie};
/// The maps whose own pieces were seen with it.
const MAPS: [usize; 2] = [3, 6];

/// Record -> mean light (128 = the picture's own brightness).
fn read(g: &[u8], lights: &[DirLight]) -> Vec<Option<[f32; 3]>> {
	let u32_at = |o: usize| g.get(o..o + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize);
	let i16_at = |o: usize| g.get(o..o + 2).map(|b| i16::from_le_bytes(b.try_into().unwrap()));
	let (Some(mut at), Some(records)) = (u32_at(0x94), u32_at(0x34)) else { return Vec::new() };
	let mut out = Vec::new();
	if at == 0 || records == 0 { return out; }
	while let (Some(i), Some(n)) = (i16_at(at), i16_at(at + 2)) {
		if i < 0 || n < 3 { break; }
		let (i, n) = (i as usize, n as usize);
		let Some(b) = g.get(at + 4..at + 4 + 2 * n) else { break };
		let mut sum = [0f32; 3];
		for c in b[4..].chunks_exact(2) {
			let c = u16::from_le_bytes([c[0], c[1]]);
			for (k, s) in sum.iter_mut().enumerate() { *s += f32::from(((c >> (5 * k)) & 31) * 8 >> b[3].min(8)); }
		}
		let pair = u32_at(records + 16 + 0x60 * i + 0x50).and_then(|s| lights.get(s & 15));
		let extra = |k: usize| pair.map_or(0., |l| 32. * (l.colour[0][k] + l.colour[1][k]));
		if out.len() <= i { out.resize(i + 1, None); }
		out[i] = Some(std::array::from_fn(|k| f32::from(b[k]) + sum[k] / (n - 2) as f32 + extra(k)));
		at += 4 + 2 * n;
	}
	out
}

/// `placed` = per record whether the engine has a tie for it, in the order of `ties`.
pub fn fill(level: usize, gameplay: &[u8], lights: &[DirLight], placed: &[bool], ties: &mut [LitTie]) {
	let depth = rac_engine::devtune::f32("own_tie_light", 1.);
	if depth <= 0. || !MAPS.contains(&level) { return; }
	let light = read(gameplay, lights);
	let mut n = 0;
	for (t, i) in ties.iter_mut().zip(placed.iter().enumerate().filter(|p| *p.1).map(|p| p.0)) {
		let Some(c) = light.get(i).copied().flatten() else { continue };
		t.lods[0].colours.fill([c[0] * depth, c[1] * depth, c[2] * depth, 128.]);
		n += 1;
	}
	eprintln!("rac3: level {level}: {n} of {} ties have the disc's painted light", ties.len());
}
