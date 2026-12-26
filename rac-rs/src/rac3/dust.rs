//! The material below the dive clouds. The nearby haze comes in separately
//! through water.rs. In states_l29_2650 the 0xb37 surface is at z=92 and
//! the player is at z=500. Keep the two layers in this order for blending.
use super::{Gpu, Lake, Mutex, Table, Texture, WorldQuad, u32_at};
use std::sync::Arc;
use crate::addrs_moby as moby;

#[path = "lake_material.rs"]
mod material; // [b159 Q1-1]

pub(super) const BASE: usize = 0xfffc;
pub(super) const DETAIL: usize = 0xfffd;

struct Surface {
	lake: Lake,
	base: Texture,
	detail: Texture,
	layers: material::Layers, // [b159 Q1-1] both passes' colours, the detail's repeat (levels 4 and 17 have their own)
	/// [b73 W] The 0xb37 records this surface is (level 9: two, chunk 0 and chunk 2): shown on the fields the game draws any.
	recs: Vec<u32>,
}

#[derive(Default)]
struct Current {
	active: Option<(u32, Arc<Surface>)>,
	retry: u8,
	/// [b73 W] The game draws the surface this field (`lake::shown`).
	shown: bool,
}

static SURFACE: Mutex<Current> = Mutex::new(Current { active: None, retry: 0, shown: false });

pub(super) fn reset() {
	*SURFACE.lock().unwrap() = Current::default();
}

pub(super) fn clear_textures(g: &mut Gpu) {
	g.fx_tex.remove(&BASE);
	g.fx_tex.remove(&DETAIL);
}

// The location of the global FX pointer relative to the camera changes with
// the executable overlay. Its allocation and the next allocation are adjacent
// entries in the live heap map (e.g. 0x1281b40..0x1325780 on the drop).
#[derive(Clone, Copy)]
struct Bank {
	basis: u32,
	base: usize,
	end: usize,
}

impl Bank {
	fn read(ram: &[u8], basis: u32) -> Option<Self> {
		let core = crate::addrs::Addrs::core_word(ram, basis)?;
		let base = u32_at(ram, core + 0x1c)? as usize;
		let end = u32_at(ram, core + 0x20)? as usize;
		(base >= 0x300000 && base % 64 == 0 && base < end && end <= ram.len()).then_some(Self { basis, base, end })
	}
}

// 0x3119f8 and 0x312934 select level FX slots 100+n. 0x410f08 reads
// 16-byte entries and 0x410ffc expands the two offsets in 64-byte units.
// Read the indexed texels directly from the level's memory before upload.
fn texture(ram: &[u8], Bank { basis, base, end }: Bank, slot: u32, fix_alpha: bool) -> Option<Texture> {
	if slot > 255 { return None; }
	let entry = basis.checked_add(0x480 + 16 * (100 + slot))?;
	if entry as usize + 16 > ram.len() { return None; }
	let offsets = u32_at(ram, entry + 8)?;
	let [x, y, 19, 0] = u32_at(ram, entry + 12)?.to_le_bytes() else { return None };
	if !(4..=9).contains(&x) || !(4..=9).contains(&y) { return None; }
	let (w, h) = (1usize << x, 1usize << y);
	let pixels = base + (offsets as usize & 65535) * 64;
	let palette = base + (offsets as usize >> 16) * 64;
	if palette + 1024 != pixels || pixels + w * h > end { return None; }
	// Translucent palettes need the original surface program. This also keeps
	// an allocated but not yet populated texture bank out of the GPU cache.
	if !ram.get(palette..pixels)?.chunks_exact(4).all(|c| c[3] == 128) {
		if !fix_alpha { return None; }
		// [b73 L] A FIX-mixed detail layer: its texel alpha does not enter the colour, so the palette is taken opaque.
		let mut pal = ram.get(palette..pixels)?.to_vec();
		pal.chunks_exact_mut(4).for_each(|c| c[3] = 128);
		return Texture::new(w, h, ram.get(pixels..pixels + w*h)?, &pal).ok();
	}
	Texture::new(w, h, ram.get(pixels..pixels + w*h)?, ram.get(palette..pixels)?).ok()
}

/// The opaque surface in the level effect bank. Keep the same bounds,
/// indexed format and palette checks for a single-pass sea.
pub(super) fn surface_texture(ram: &[u8], basis: u32, slot: u32) -> Option<Texture> {
	texture(ram, Bank::read(ram, basis)?, slot, false)
}

// [b159 Q1-1] The program is shared by the whole level. Take it over only
// when every live surface agrees and each required texture can be decoded.
fn surface(ram: &[u8], table: Table, basis: u32, level: u32) -> Option<Surface> {
	let mut active = table.records().filter(|&r| moby::class_id(ram, r) == Some(0xb37)
		&& ram.get((r + moby::SLOT) as usize).is_some_and(|s| *s < 0xfd));
	let r = active.next()?;
	let mut recs = vec![r];
	let lake = super::read(ram, r)?;
	let params = |rec| u32_at(ram, rec + 0x68).map(|p| p & 0x01ff_ffff);
	let p = params(r)?;
	let layers = material::read(ram, p, level)?; // [b159 Q1-1]
	for other in active {
		let second = super::read(ram, other)?;
		let q = params(other)?;
		if (second.centre[2] - lake.centre[2]).abs() > 0.01 || second.radius != lake.radius
			|| [0, 4, 0x30, 0x34].iter().any(|i| u32_at(ram, p + i) != u32_at(ram, q + i))
			|| (material::optional(level) && u32_at(ram, p + 0x14) != u32_at(ram, q + 0x14)) { // [b159 Q1-1]
			return None;
		}
		recs.push(other);
	}
	let bank = Bank::read(ram, basis)?;
	// [b73 L] A translucent detail palette (level 19's swamp lake) is taken opaque: its texel alpha does not enter the colour.
	let mix_ok = crate::water_looks::LAKE_WATER.contains(&(level as usize));
	// [b159 Q1-1] No texture (level 17 / 4): the pass is the plain colour, drawn with one opaque white texel.
	let detail = match layers.detail_slot {
		Some(slot) => texture(ram, bank, slot, mix_ok)?,
		None => Texture { w: 1, h: 1, rgba: vec![[255; 4]] },
	};
	let base = texture(ram, bank, u32_at(ram, p + 4)?, false)?;
	Some(Surface { lake, base, detail, layers, recs })
}

/// [b159 Q1-1] Maps 4 and 17 use the renderer's lake (full game speed). `RAC3_LAKE_NATIVE=0`: the PS2's own, in slow motion.
/// [P83] The new one is the default.
fn lake_native() -> bool {
	static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*ON.get_or_init(|| std::env::var("RAC3_LAKE_NATIVE").map_or(true, |v| v != "0"))
}

pub(super) fn observe(level: u32, ram: &[u8], table: Table, basis: u32) {
	// [b159 Q1-1] Classic water keeps the PS2's own lake on levels 4 and 17 (the switch works in play, both ways).
	// The renderer's lake on these two maps is the default; RAC3_LAKE_NATIVE=0 keeps the PS2's.
	let retail = material::optional(level) && !(crate::options::graphics().water && lake_native());
	{
		let mut current = SURFACE.lock().unwrap();
		if retail {
			if current.active.is_some() {
				rac_engine::gsfull::vif_rc2::set_extra_fx(&[crate::water::LAKE_PROG]);
			}
			*current = Current::default();
			return;
		}
		if let Some((_, s)) = current.active.clone() {
			// [b73 W] Per field: the game skips the surface outside its chunk / cuboids (level 9's cave, chunk 1).
			if let Some(v) = super::shown(ram, &s.recs) { current.shown = v; }
			return;
		}
		if current.retry != 0 {
			current.retry -= 1;
			return;
		}
		current.retry = 29;
	}
	if let Some(s) = surface(ram, table, basis, level) {
		eprintln!("rac3: native two-pass surface at {:?}, base {}x{}, detail {}x{}", s.lake.centre, s.base.w, s.base.h, s.detail.w, s.detail.h);
		let shown = super::shown(ram, &s.recs) != Some(false);
		let mut current = SURFACE.lock().unwrap();
		current.shown = shown;
		current.active = Some((level, Arc::new(s)));
		// Native surface first, followed by the separate cloud batches. Avoid
		// an extra full-frame software mesh and blending each cloud over it.
		rac_engine::gsfull::vif_rc2::set_extra_fx(&[]);
	}
}

pub(super) fn draw(g: &mut Gpu, field: u64, out: &mut Vec<WorldQuad>) {
	let Some((level, s)) = ({ let c = SURFACE.lock().unwrap(); c.active.clone().filter(|_| c.shown) }) else { return };
	if level as usize != g.level { return; }
	for (key, t) in [(BASE, &s.base), (DETAIL, &s.detail)] {
		if !g.fx_tex.contains_key(&key) {
			let bind = g.upload_texture(Some(t));
			g.fx_tex.insert(key, bind);
		}
	}
	mesh(&s, field, out);
}

// Approximate the original camera-generated grid with a fixed, fogged
// surface large enough to reach beyond the playable area in all directions.
// The base uses a broad reflection pattern, the fine pattern scrolls over it.

fn mesh(s: &Surface, field: u64, out: &mut Vec<WorldQuad>) {
	let [x, y, z] = s.lake.centre;
	let radius = s.lake.radius * 4.0;
	let phase = (field % 6000) as f32 / 6000.0;

	// [b73 W, R3-WATER-MISSING] The PS2's two passes [C GSPIX runs b73W_d / b73W_e, level 9 sea, and b72W_px2, level 19]: pass A =
	// the base x +0x34 written opaque (ALPHA FIX 0x80), pass B = detail x +0x30 rgb blended by FIX = +0x30 alpha (ALPHA
	// 0x4000000064: (Cs - Cd) x F + Cd, F 0x40 = 0.5), each fogged before the blend. The detail drawn ADDITIVE (build 72) added the
	// fogged detail (= the fog colour far away) to the base: the sea came out lighter than the fog, flat orange with no waves
	// (PS2 140,87,48 vs native 232,155,91 at the same spot). Now the detail is an alpha blend with alpha F (fs_part_fog = the PS2).
	let repeat = s.layers.repeat; // [b159 Q1-1] metres per repeat of the detail texture
	const N: usize = 16;
	let edge = |i: usize| (i as f32 * (2.0 / N as f32) - 1.0) * radius;
	out.reserve(2*N*N);
	for (tex, colour) in [(BASE, s.layers.base), (DETAIL, s.layers.detail)] {
		for j in 0..N {
			for i in 0..N {
				let pos = [(i,j), (i+1,j), (i+1,j+1), (i,j+1)].map(|(u,v)| [x+edge(u), y+edge(v), z]);
				let uv = pos.map(|[a,b,_]| if tex == BASE {
					[0.5 + (a-x)/radius, 0.5 + (b-y)/radius]
				} else {
					[(b-y)/repeat + phase, -(a-x)/repeat - 2.0*phase]
				});
				out.push(WorldQuad { pos, uv, colour: [colour; 4], tex, additive: false });
			}
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn reads_level_texels_and_keeps_detail_attached_to_the_surface() {
		let mut ram = vec![0u8; 0x304000];
		let basis = 0x10000;
		let mut set = |a: usize, n: u32| ram[a..a+4].copy_from_slice(&n.to_le_bytes());
		set(0xaa, 0xb37);
		set(0x68, 0x100);
		set(0x18, 92f32.to_bits());
		set(0x118, 250f32.to_bits());
		set(0x14c, 92f32.to_bits());
		set(0x100, 2);
		set(0x104, 1);
		set(0x134, 0x80808080);
		set(0x130, 0x40070f16);
		// A heap map with two page pairs before the material allocation.
		let core = basis + 0x1ed8;
		for off in [0x10usize, 0x0c] { set(core - off, 0x200000); }
		set(core - 4, 0x201000);
		for off in [0usize, 4] { set(core + off, 0x202000); }
		for off in [0x54usize, 0x58] { set(core + off, 0x303000); }
		set(core + 0x1c, 0x300000);
		set(core + 0x20, 0x302000);
		for (slot, pal) in [(101, 0), (102, 32)] {
			let entry = basis+0x480+16*slot;
			set(entry+8, (pal<<16) | (pal+16));
			set(entry+12, 0x00130404);
			for i in 0..256 { set(0x300000+pal as usize*64+i*4, 0x80405060); }
		}
		let table = Table { start: 0, own_end: 0x100, end: 0x100 };
		let s = surface(&ram, table, basis as u32, 29).unwrap();
		assert_eq!(s.base.rgba[0], [96,80,64,255]);
		let mut q = Vec::new();
		mesh(&s, 30, &mut q);
		let half = q.len()/2;
		assert_eq!(q[0].pos, q[half].pos);
		assert!(!q[half].additive && !q[0].additive && q[half].colour[0][3] == 0.5);
		assert!(q.iter().all(|v| v.pos.iter().all(|p| p[2] == 92.0)));
		let bank = Bank::read(&ram, basis as u32).unwrap();
		assert!(texture(&ram[..0x300000], bank, 1, false).is_none());
		assert!(texture(&ram, bank, u32::MAX, false).is_none());
		assert!(texture(&ram, Bank { end: 0x300400, ..bank }, 1, false).is_none());
		ram[0x300003] = 0;
		assert!(surface(&ram, table, basis as u32, 29).is_none());
		ram[0x300003] = 128;
		ram[0x133] = 0;
		assert!(surface(&ram, table, basis as u32, 29).is_none());
	}
}
