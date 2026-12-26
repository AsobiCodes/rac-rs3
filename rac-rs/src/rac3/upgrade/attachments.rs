//! File order is base first, then equipment bits in unlock order. No field memory on the worker.
use super::disc_model::Reader;
use rac_engine::viewer::levelup::{self, Pair, Weapon, clip::Clip};
use rac_formats::mesh::Mesh;

const FLUX: u16 = 0x0c04;
const STORM: u16 = 0x18be;
const IN_HAND: u32 = 0x19_1ed0;

/// Flux V5 still has the V4 attachments. Its V5 file never replays their deployment.
pub(super) fn pick(from: u16, to: u16, level: u8) -> Option<Pair> {
	let final_flux = (FLUX, FLUX, 5);
	if from == FLUX && to == FLUX && level >= 5 && levelup::exists(final_flux) {
		return Some(final_flux);
	}
	levelup::pick(from, to, level)
}

fn bits(class: u16, level: u8) -> &'static [u32] {
	let order: &'static [u32] = match class {
		STORM => &[0, 1],
		0x185b => &[0, 1, 4],
		0x1871 => &[2, 1, 0],
		0x1864 | 0x1861 | 0x184e | 0x1866 | 0x1c67 | 0x1868 | FLUX | 0x1865 | 0x1870 => &[0, 1, 2],
		_ => &[],
	};
	&order[..usize::from(level.saturating_sub(1)).min(order.len())]
}

fn mount_magazine(mesh: &mut Mesh) {
	for p in &mut mesh.positions {
		p[0] += 0.009_f32;
	}
}

pub(super) fn load(r: &mut Reader, pair: Pair, clip: &Clip) -> Option<[Weapon; 2]> {
	let (from, to, level) = pair;
	let additions: [&[u32]; 2] = match (from == to, level) {
		(true, 2..=4) => [bits(from, level - 1), bits(to, level)],
		(true, 5) if from == FLUX => [bits(FLUX, 4); 2],
		(false, 0) => [bits(from, 4), &[]],
		_ => [&[]; 2],
	};
	let mut side = |i: usize, class: u16| -> Option<Weapon> {
		let (mesh, textures) = r.any(class)?;
		let mut body = Weapon { mesh, textures, class: class.into() };
		let order = additions[i];
		// Old clips encode the bare body. Source::new still checks both final signatures.
		if !order.is_empty() && !body.matches_form(&clip.tables[i]) {
			let parts = r.equipment_parts(class, order)?;
			for (&bit, (mut mesh, textures)) in order.iter().zip(parts) {
				if class == STORM && bit == 0 { mount_magazine(&mut mesh); }
				body.append_part(Weapon { mesh, textures, class: class.into() })?;
			}
		}
		Some(body)
	};
	Some([side(0, from)?, side(1, to)?])
}

// The new set ships together. Both lookups use the engine's existing per-pair cache.
fn hand_enabled() -> bool {
	levelup::exists((FLUX, FLUX, 5)) && levelup::exists((STORM, STORM, 2))
}

/// PAL writes no mask for Storm V4. Keep both pieces for the held weapon only.
pub(crate) fn held_mask(ram: &[u8], hdr: u32, class: u16, raw: u16) -> u16 {
	if hdr == IN_HAND && class == STORM && raw & 0x8000 == 0
		&& crate::arsenal::current(ram, 0x2f).is_some_and(|(_, level)| level == 4)
		&& hand_enabled() {
		return raw | 3;
	}
	raw
}

/// The held header is reused by every weapon. Match the HD magazine's source identity too.
pub(crate) fn held_mount(hdr: u32, part: Option<u32>, identity: u64, mesh: &mut Mesh) {
	if hdr == IN_HAND && part == Some(0) && identity == 0x236d_97d3_38f3_def9 && hand_enabled() {
		mount_magazine(mesh);
	}
}
