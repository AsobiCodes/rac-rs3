//! [b75 FX2, G12] The sky shells as glow sources (engine viewer/retail_glow.rs `Gpu::set_glow_sky`). On the PS2 a sky shell writes its
//! source alpha (raw texel alpha x vertex alpha / 0x80) into the frame alpha like any draw; the world drawn afterwards overwrites it
//! where it stands in front. Level 22's shell (TEX0 0x80068525dd30b42d, ALPHA 0xa8) leaves 0x8b, so the retail glow chain blurs the sky
//! there and adds it back: the white glare at the top of q0252 [C: RAC_GSPIX 160,48 field 30, run b75FXg12px]. The native glow took
//! terrain / ties / mobies only. Here each textured shell's faces go to the engine per (texture, vertex alpha step), the texture holding
//! the frame alpha that shell leaves; the engine marks them where no world is in front. Built with the level's glow runs (glow.rs
//! `runs`), handed over by host.rs at the install. `RC3_SKYGLOW=0` = none.
use rac_engine::viewer::retail_glow::{GlowRun, GlowVert};
use rac_formats::level::Level;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

/// The sky glow runs of the levels built lately, by level id (a prefetched level does not replace the installed one's).
static BUILT: Mutex<Vec<(usize, Arc<Vec<GlowRun>>)>> = Mutex::new(Vec::new());

fn on() -> bool {
	std::env::var("RC3_SKYGLOW").map_or(true, |v| v.trim() != "0")
}

/// The palette index of an 8-bit CSM1 texel (formats sky.rs `texture`: bits 3 and 4 swapped).
fn csm1(i: usize) -> usize {
	(i & !0x18) | ((i & 8) << 1) | ((i & 0x10) >> 1)
}

/// The runs of level `l`'s sky (none without a sky or a shell whose frame alpha can pass 0x80).
fn build(l: &Level) -> Vec<GlowRun> {
	let Ok(Some(block)) = rac_formats::sky::block_of(l) else { return Vec::new() };
	let (Ok(sky), Ok(raw)) = (rac_formats::sky::sky_block_for(l.game, block), rac_formats::sky::raw_textures(block)) else { return Vec::new() };
	// Raw texel alpha per texture key (the palette's own byte: 0x80 = opaque, NOT the doubled alpha the sky draw uses).
	let alpha: HashMap<u32, (usize, usize, Vec<u8>, u8)> = raw
		.iter()
		.filter(|(_, w, h, pal, px)| pal.len() >= 1024 && px.len() == w * h)
		.map(|&(key, w, h, pal, px)| {
			let a: Vec<u8> = px.iter().map(|&p| pal[csm1(p as usize) * 4 + 3]).collect();
			let max = a.iter().copied().max().unwrap_or(0);
			(key, (w, h, a, max))
		})
		.collect();
	let mut runs: BTreeMap<(u32, u8), GlowRun> = BTreeMap::new();
	for (si, m) in sky.meshes.iter().enumerate() {
		if sky.untextured.get(si).copied().unwrap_or(true) {
			continue; // vertex alpha alone is at most 0x80: never a glow
		}
		let Some(cols) = sky.colours.get(si) else { continue };
		for &(key, f) in &m.faces {
			let Some((w, h, a, max)) = alpha.get(&key) else { continue };
			if f.iter().any(|&i| [m.positions.len(), m.uvs.len(), cols.len()].iter().any(|&n| i as usize >= n)) {
				continue;
			}
			// The face's vertex alpha in 1/32 steps of 0x80 (the GS modulates: As = At x Av / 0x80).
			let q = (f.iter().map(|&i| cols[i as usize][3]).fold(0.0f32, f32::max).clamp(0.0, 1.0) * 32.0).round() as u8;
			if (*max as u32 * q as u32) / 32 <= 0x80 {
				continue;
			}
			let run = runs.entry((key, q)).or_insert_with(|| GlowRun {
				w: *w as u32,
				h: *h as u32,
				rgba: a.iter().map(|&t| [0, 0, 0, (t as u32 * q as u32 / 32).min(255) as u8]).collect(),
				clamp: [false; 2],
				verts: Vec::new(),
				layer: None,
				ties: Vec::new(),
			});
			run.verts.extend(f.iter().map(|&i| GlowVert { pos: m.positions[i as usize], uv: m.uvs[i as usize], col: [128; 4] }));
		}
	}
	runs.into_values().collect()
}

/// Builds and keeps level `l`'s sky glow runs (glow.rs `runs`, at the level's world build).
pub fn stash(l: &Level) {
	let runs = Arc::new(if on() { build(l) } else { Vec::new() });
	eprintln!("rac3: level {}: sky glow: {} runs, {} faces", l.id, runs.len(), runs.iter().map(|r| r.verts.len() / 3).sum::<usize>());
	if let Ok(mut b) = BUILT.lock() {
		b.retain(|(id, _)| *id != l.id);
		b.push((l.id, runs));
		let n = b.len();
		if n > 4 {
			b.drain(..n - 4);
		}
	}
}

/// The kept runs of level `level` (empty when none were built for it).
pub fn of(level: usize) -> Arc<Vec<GlowRun>> {
	BUILT.lock().ok().and_then(|b| b.iter().rev().find(|(id, _)| *id == level).map(|(_, r)| r.clone())).unwrap_or_default()
}

#[cfg(test)]
mod tests {
	#[test]
	fn csm1_swaps_bits_3_and_4() {
		assert_eq!(super::csm1(0x08), 0x10);
		assert_eq!(super::csm1(0x10), 0x08);
		assert_eq!(super::csm1(0xe7), 0xe7);
	}
}
