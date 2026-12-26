//! Single-layer horizons in Daxx, Blackwater and the purple basin.
//! Daxx harbour. PAL saves 64 and 65 have a single 0xb37 at z=19.0.
//! Its opaque animated layer is slot 12. Slot 0 has translucent texels,
//! unlike the two opaque layers used below the dive clouds. Leave the
//! original program running until the identified material is available.
use super::{Gpu, Lake, Mutex, TEX, Table, Texture, WorldQuad, dust, mesh, moby, read, u32_at};
use std::sync::Arc;

#[derive(Default)]
struct State {
	active: Option<(u32, Arc<(Lake, Texture)>)>,
	retry: u8,
}

static SEA: Mutex<State> = Mutex::new(State { active: None, retry: 0 });

pub(super) fn reset() {
	*SEA.lock().unwrap() = State::default();
}

fn identify(level: u32, ram: &[u8], table: Table) -> Option<(Lake, u32)> {
	let mut active = table.records().filter(|&r| moby::class_id(ram, r) == Some(0xb37)
		&& ram.get((r + moby::SLOT) as usize).is_some_and(|s| *s < 0xfd));
	let r = active.next()?;
	if active.next().is_some() { return None; }
	let mut sea = read(ram, r)?;
	let p = u32_at(ram, r + 0x68)? & 0x01ff_ffff;
	// PAL q103-105. Blackwater uses a single opaque texture below the
	// entire freefall. A late software plane masks the mine bursts between
	// platforms. Draw this material at its true height with the world.
	if level == 12 && u32_at(ram, p)? == u32::MAX && u32_at(ram, p + 4)? == 2
		&& u32_at(ram, p + 0x34)? == 0x80bb9564 && (sea.centre[2] - 76.53).abs() < 0.02 {
		sea.radius *= 4.0;
		let [red, green, blue, _] = sea.tint;
		let gain = 255.0 / 128.0;
		sea.tint = [red * gain, green * gain, blue * gain, 1.0];
		return Some((sea, 2));
	}
	// PAL q178–180. A single opaque scrolling purple layer. The first
	// texture slot is the no-detail sentinel. Its camera-relative GS grid
	// stops at the old viewport edge during a turn.
	if level == 18 && u32_at(ram, p)? == u32::MAX && u32_at(ram, p + 4)? == 8
		&& u32_at(ram, p + 0x34)? == 0x80808080 && sea.centre[2] == 92.0 {
		sea.radius *= 2.0;
		sea.tint = [1.0; 4];
		return Some((sea, 8));
	}
	if level != 5 || u32_at(ram, p)? != 12 || u32_at(ram, p + 4)? != 0
		|| u32_at(ram, p + 0x30)? != 0x40808080 || u32_at(ram, p + 0x34)? != 0x80606060 {
		return None;
	}
	// The sea extends past the local wave grid. Decode the neutral GS
	// component as 128 and use the pack's original water texture.
	sea.radius *= 2.0;
	sea.tint = [0.75, 0.75, 0.75, 1.0];
	Some((sea, 12))
}

pub(super) fn observe(level: u32, ram: &[u8], table: Table, basis: u32) {
	let mut state = SEA.lock().unwrap();
	// The native base pass fixes depth and coverage independently of
	// optional reflections. Level 18 is a purple liquid: since build 73 its
	// quads take the sludge look (water_looks::KINDS, lake::water_key). Retain the Daxx graphics toggle.
	if level == 5 && !crate::options::graphics().water {
		if state.active.take().is_some() {
			rac_engine::gsfull::vif_rc2::set_extra_fx(&[crate::water::LAKE_PROG]);
		}
		state.retry = 0;
		return;
	}
	if state.active.is_some() { return; }
	if state.retry > 0 {
		state.retry -= 1;
		return;
	}
	state.retry = 15;
	let Some((sea, slot)) = identify(level, ram, table) else { return };
	let Some(t) = dust::surface_texture(ram, basis, slot).filter(|t| t.w == 128 && t.h == 128) else { return };
	eprintln!("rac3: native harbour at {:?}, {}x{}", sea.centre, t.w, t.h);
	state.active = Some((level, Arc::new((sea, t))));
	rac_engine::gsfull::vif_rc2::set_extra_fx(&[]);
}

pub(super) fn draw(g: &mut Gpu, field: u64, out: &mut Vec<WorldQuad>) {
	let Some((level, s)) = SEA.lock().unwrap().active.clone() else { return };
	if g.level != level as usize { return; }
	if !g.fx_tex.contains_key(&TEX) {
		let bind = g.upload_texture(Some(&s.1));
		g.fx_tex.insert(TEX, bind);
	}
	mesh(s.0, field, 32.0, out);
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn only_the_identified_sea_replaces_the_original_program() {
		let mut ram = vec![0u8; 1024];
		for (address, value) in [(0xaa, 0xb37), (0x68, 0x300), (0x18, 18.71f32.to_bits()), (0x34c, 19.0f32.to_bits()),
			(0x318, 250f32.to_bits()), (0x330, 0x40808080), (0x334, 0x80606060), (0x300, 12)] {
			ram[address..address + 4].copy_from_slice(&value.to_le_bytes());
		}
		let table = Table { start: 0, own_end: 0x100, end: 0x200 };
		let (sea, _) = identify(5, &ram, table).unwrap();
		assert_eq!(sea.centre[2], 19.0);
		let mut q = Vec::new();
		mesh(sea, 42, 32.0, &mut q);
		assert!(q.iter().all(|v| v.tex == TEX && v.pos.iter().all(|p| p[2] == 19.0)));
		assert_eq!(q[0].uv[1], q[1].uv[0]);
		ram[0x1aa..0x1ac].copy_from_slice(&0xb37u16.to_le_bytes());
		assert!(identify(5, &ram, table).is_none());
		ram[0x120] = 0xfd;
		ram[0x300..0x304].copy_from_slice(&u32::MAX.to_le_bytes());
		ram[0x304] = 8;
		ram[0x18..0x1c].copy_from_slice(&94f32.to_le_bytes());
		ram[0x34c..0x350].copy_from_slice(&92f32.to_le_bytes());
		ram[0x334..0x338].fill(0x80);
		let (surface, slot) = identify(18, &ram, table).unwrap();
		assert_eq!((surface.centre[2], slot), (92., 8));
		ram[0x304] = 2;
		ram[0x18..0x1c].copy_from_slice(&76.53f32.to_le_bytes());
		ram[0x34c..0x350].copy_from_slice(&76.53f32.to_le_bytes());
		ram[0x334..0x338].copy_from_slice(&0x80bb9564u32.to_le_bytes());
		let (surface, slot) = identify(12, &ram, table).unwrap();
		assert_eq!(slot, 2);
		assert!((surface.tint[2] - 187.0 / 128.0).abs() < 1e-5);
		ram[0x337] = 0x40;
		assert!(identify(12, &ram, table).is_none());
		ram[0x300] = 0;
		assert!(identify(18, &ram, table).is_none());
		assert!(identify(5, &ram, table).is_none());
	}
}
