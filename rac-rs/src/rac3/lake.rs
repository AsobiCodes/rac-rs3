//! Florana's class 0xb37 is a surface, not a screen effect. Read it before
//! visibility filtering (it has no normal model) and keep the grid world-fixed.
//! Both camera interpolation and Instant mouse look then use the terrain projection.
use crate::{addrs::u32_at, addrs_moby::{self as moby, Table}};
use rac_engine::{prims::WorldQuad, viewer::Gpu};
use rac_formats::level::Texture;
use std::sync::Mutex;

#[path = "dust.rs"]
mod dust;
#[path = "harbour.rs"]
mod harbour;

pub(crate) const TWO_PASS_BASE: usize = dust::BASE;
pub(crate) const OFFSHORE_LAYERS: [usize;2] = [dust::BASE,dust::DETAIL];

/// Both planets also send other effects through the fogged pass.
pub fn water_key(level: usize) -> Option<usize> {
	// [b73 L] R3-WATER-LEVEL: level 19's 0xb37 swamp lake is dust.rs's native two-pass surface; its base pass is the water.
	if crate::water_looks::LAKE_WATER.contains(&level) {
		return Some(dust::BASE);
	}
	if crate::water_looks::fogged_not_water(level) {
		return Some(NO_FOGGED); // [b70 L] only the level's terrain is water: no fogged quad goes to the water pass
	}
	// [b73 Z2] 18: the purple harbour sea (harbour.rs) to the water pass, shaded as its liquid kind (water_looks KINDS: sludge).
	matches!(level, 2 | 5 | 12 | 18).then_some(TEX)
}

/// [b72 W3, R3-LAVA-WATER] The levels whose water quads are the 0xb37 lake (`mesh`: one flat square, tint alpha 1): the PS2 draws it
/// opaque, so the fogged quads under it (level 2: the lava pools ~270 m below the swamp, runs b72W3_*) never show from above
/// (engine water_cover.rs). [?] The harbour levels (5, 12, 18) are another drawer and not proven opaque: not listed.
pub fn covers_below(level: usize) -> bool {
	// [b73 L] level 19: the PS2 writes the lake's base opaque (pass A ALPHA FIX 0x80, AFAIL FB_ONLY) and mixes the detail over it
	// (pass B FIX 0x40, Z write) [C GSPIX b72W_px2]: nothing under it shows.
	(level == 2 && water_key(level) == Some(TEX)) || crate::water_looks::LAKE_WATER.contains(&level)
}

/// A fx_tex key no fogged quad carries (`water_key` of a level whose fogged quads are not water).
const NO_FOGGED: usize = usize::MAX;

const TEX: usize = 0xfffe;
static LAKE: Mutex<Option<Lake>> = Mutex::new(None);

#[derive(Clone, Copy)]
struct Lake {
	centre: [f32; 3],
	radius: f32,
	tint: [f32; 4],
}

fn read(ram: &[u8], r: u32) -> Option<Lake> {
	if moby::class_id(ram, r)? != 0xb37 || *ram.get((r + moby::SLOT) as usize)? >= 0xfd {
		return None;
	}
	let mut centre = moby::position(ram, r)?;
	let p = u32_at(ram, r + 0x68)? & 0x01ff_ffff;
	if p == 0 { return None; }
	let height = f32::from_bits(u32_at(ram, p + 0x4c)?);
	let radius = f32::from_bits(u32_at(ram, p + 0x18)?);
	if !centre.iter().all(|v| v.is_finite()) || !height.is_finite() || (height - centre[2]).abs() > 2.0 || !(10.0..=1024.0).contains(&radius) {
		return None;
	}
	centre[2] = height;
	// Draw callback 0x310838 reads the second colour at +0x34.
	let [red, green, blue, _] = u32_at(ram, p + 0x34)?.to_le_bytes();
	let tint = [red as f32 / 255.0, green as f32 / 255.0, blue as f32 / 255.0, 1.0];
	Some(Lake { centre, radius, tint })
}

fn f32x3(ram: &[u8], a: u32) -> Option<[f32; 3]> {
	let f = |o: u32| u32_at(ram, a + o).map(f32::from_bits);
	Some([f(0)?, f(4)?, f(8)?])
}

/// `lui hi` + a sign-extended low half.
fn lui_lo(hi: u32, lo: u32) -> u32 {
	(hi << 16).wrapping_add(lo as u16 as i16 as i32 as u32)
}

/// [b73 W] The addresses the class 0xb37 update reads, found in its code (twins per level, relocated): the resident terrain chunk
/// word, the game camera's position and the cuboid table pointer.
struct Gate {
	chunk: u32,
	eye: u32,
	table: Option<u32>,
}

impl Gate {
	fn read(ram: &[u8], upd: u32) -> Option<Gate> {
		let w: Vec<u32> = (0..48).map(|i| u32_at(ram, upd + 4 * i)).collect::<Option<_>>()?;
		let at = w.iter().position(|&x| x == 0x8e04_0050)?;
		let chunk = (at.saturating_sub(3)..(at + 3).min(w.len())).find_map(|j| {
			let y = w[j];
			if y >> 26 != 0x23 || (y >> 16) & 31 == 4 { return None; }
			let base = (y >> 21) & 31;
			w[..j].iter().rev().take(8).find(|&&z| z >> 26 == 0x0f && (z >> 16) & 31 == base).map(|&z| lui_lo(z & 0xffff, y & 0xffff))
		})?;
		// `lui a0, hi` .. `addiu a0, a0, lo`: the point the cuboid tests take (level 9: 0x1e2b00 = the game camera's position).
		let eye = w.iter().enumerate().find_map(|(i, &x)| {
			if x >> 16 != 0x2484 { return None; }
			w[..i].iter().rev().find(|&&z| z >> 16 == 0x3c04).map(|&z| lui_lo(z & 0xffff, x & 0xffff))
		})?;
		let table = w.iter().find(|&&x| x >> 26 == 3).and_then(|&x| {
			let f = (x & 0x03ff_ffff) << 2;
			let v: Vec<u32> = (0..12).map(|i| u32_at(ram, f + 4 * i)).collect::<Option<_>>()?;
			let i = v.iter().position(|&z| z >> 16 == 0x3c06)?;
			v[i + 1..].iter().find(|&&y| y >> 16 == 0x8cc6).map(|&y| lui_lo(v[i] & 0xffff, y & 0xffff))
		});
		Some(Gate { chunk, eye, table })
	}

	/// Level fn 0x45cff8 [C]: entry = table + 128 x `i`, d = `p` - entry +0x30, local = rows +0x40 / +0x50 / +0x60 x d (VU0
	/// 0x427c50: row0 x d.x + row1 x d.y + row2 x d.z), inside = every local coordinate in -1..=1.
	fn inside(&self, ram: &[u8], i: i32, p: [f32; 3]) -> Option<bool> {
		let t = u32_at(ram, self.table?)? & 0x01ff_ffff;
		let e = t.checked_add(u32::try_from(i).ok()?.checked_mul(128)?)?;
		let c = f32x3(ram, e + 0x30)?;
		let d = [p[0] - c[0], p[1] - c[1], p[2] - c[2]];
		let rows = [f32x3(ram, e + 0x40)?, f32x3(ram, e + 0x50)?, f32x3(ram, e + 0x60)?];
		Some((0..3).all(|k| (-1.0..=1.0).contains(&(rows[0][k] * d[0] + rows[1][k] * d[1] + rows[2][k] * d[2]))))
	}
}

/// [b73 W, R3-WATER-MISSING] Whether the game draws class 0xb37 record `r` this field [C level 9 update 0x312658, twins on every
/// level]: it registers its draw callback only when (a) the resident terrain chunk word equals pVars +0x50, (b) pVars +0x5c is -1 or
/// the game camera lies inside that cuboid, (c) the camera lies inside neither cuboid +0x54 nor +0x58 (-1 = none). Level 9 has two
/// sea records: chunk 0, and chunk 2 outside cuboids 16 / 261; level 19's lake: chunk 0 outside cuboids 0 / 1.
/// The native surface drawn on every field covered level 9's cave (chunk 1) with a flat sand layer. None: not the known shape.
pub(crate) fn game_draws(ram: &[u8], r: u32) -> Option<bool> {
	let p = u32_at(ram, r + 0x68)? & 0x01ff_ffff;
	let g = Gate::read(ram, u32_at(ram, r + 0x64)? & 0x01ff_ffff)?;
	let word = |o: u32| u32_at(ram, p + o).map(|v| v as i32);
	let [c50, c54, c58, c5c] = [word(0x50)?, word(0x54)?, word(0x58)?, word(0x5c)?];
	if u32_at(ram, g.chunk)? as i32 != c50 {
		return Some(false);
	}
	let eye = f32x3(ram, g.eye)?;
	if c5c != -1 && !g.inside(ram, c5c, eye)? {
		return Some(false);
	}
	for c in [c54, c58] {
		if c != -1 && g.inside(ram, c, eye)? {
			return Some(false);
		}
	}
	Some(true)
}

/// A surface made of `recs` is shown this field: any live record the game draws (or whose update is not the known shape); None =
/// no record live (a table rebuild): keep the last answer.
pub(crate) fn shown(ram: &[u8], recs: &[u32]) -> Option<bool> {
	let live = recs.iter().filter(|&&r| moby::class_id(ram, r) == Some(0xb37) && ram.get((r + moby::SLOT) as usize).is_some_and(|s| *s < 0xfd));
	let mut any = None;
	for &r in live {
		if game_draws(ram, r) != Some(false) {
			return Some(true);
		}
		any = Some(false);
	}
	any
}

pub fn reset() {
	*LAKE.lock().unwrap() = None;
	dust::reset();
	harbour::reset();
}

pub fn observe(level: u32, ram: &[u8], table: Table, basis: u32) {
	if matches!(level, 5 | 12 | 18) {
		harbour::observe(level, ram, table, basis);
		return;
	}
	if level != 2 {
		dust::observe(level, ram, table, basis);
		return;
	}
	// [b73 W] One rule for every 0xb37 surface: drawn only on the fields the game draws it (`game_draws`).
	if let Some((r, l)) = table.records().find_map(|r| read(ram, r).map(|l| (r, l))) {
		*LAKE.lock().unwrap() = (shown(ram, &[r]) != Some(false)).then_some(l);
	}
}

pub fn clear_textures(g: &mut Gpu) {
	g.fx_tex.remove(&TEX);
	dust::clear_textures(g);
}

// A periodic ripple pattern for the base pass. Enhanced water adds the engine's
// moving normals and reflections. The exact retail wave program is not reproduced.
fn ripples() -> Texture {
	const N: usize = 128;
	let step = std::f32::consts::TAU / N as f32;
	let rgba = (0..N*N).map(|i| {
		let (x, y) = ((i % N) as f32 * step, (i / N) as f32 * step);
		let a = (x + 3.0*y + (2.0*x-y).sin()).sin();
		let b = (5.0*y - 2.0*x + 1.7*(x+y).cos()).cos();
		let c = (3.0*x + 9.0*y + a + b).sin();
		let v = (131.0 + 7.0*a + 5.0*b + 3.0*c) as u8;
		[v, v, v, 255]
	}).collect();
	Texture { w: N, h: N, rgba }
}

pub fn draw(g: &mut Gpu, field: u64, out: &mut Vec<WorldQuad>) {
	if matches!(g.level, 5 | 12 | 18) {
		harbour::draw(g, field, out);
		return;
	}
	if g.level != 2 {
		dust::draw(g, field, out);
		return;
	}
	let Some(lake) = *LAKE.lock().unwrap() else { return };
	if !g.fx_tex.contains_key(&TEX) {
		let bind = g.upload_texture(Some(&ripples()));
		g.fx_tex.insert(TEX, bind);
	}
	mesh(lake, field, 12.0, out);
}

fn mesh(l: Lake, field: u64, scale: f32, out: &mut Vec<WorldQuad>) {
	let [x, y, z] = l.centre;
	let phase = (field % 6000) as f32 / 6000.0;
	const N: usize = 32;
	let edge = |i: usize| (i as f32 * (2.0 / N as f32) - 1.0) * l.radius;
	out.reserve(N*N);
	for j in 0..N {
		for i in 0..N {
			let pos = [(i,j), (i+1,j), (i+1,j+1), (i,j+1)].map(|(u,v)| [x+edge(u), y+edge(v), z]);
			let uv = pos.map(|[a,b,_]| [(a-x)/scale + phase, (b-y)/scale - 2.0*phase]);
			out.push(WorldQuad { pos, uv, colour: [l.tint; 4], tex: TEX, additive: false });
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn lake_uses_live_height_and_has_shared_edges() {
		let mut ram = vec![0u8; 512];
		ram[0xaa..0xac].copy_from_slice(&0xb37u16.to_le_bytes());
		ram[0x68..0x6c].copy_from_slice(&256u32.to_le_bytes());
		ram[0x18..0x1c].copy_from_slice(&314.0003f32.to_le_bytes());
		ram[0x118..0x11c].copy_from_slice(&250f32.to_le_bytes());
		assert!(read(&ram, 0).is_none());
		ram[0x14c..0x150].copy_from_slice(&314f32.to_le_bytes());
		let mut q = Vec::new();
		mesh(read(&ram, 0).unwrap(), 25, 12.0, &mut q);
		assert_eq!(q[0].pos[1], q[1].pos[0]);
		assert_eq!(q[0].uv[2], q[1].uv[3]);
		assert!(q.iter().all(|v| v.pos.iter().all(|p| p[2] == 314.0)));
	}
}
