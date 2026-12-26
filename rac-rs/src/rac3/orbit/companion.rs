//! Read-only PAL class preview on the existing art worker. Never modify the gameplay actor.
use rac_formats::{
	anim,
	bytes::u32_at,
	level::{Texture, TextureGroup, texture_key},
	mesh::Mesh,
	mobies::{self, FLAT_SLOT, KEY_MASK},
};
use std::collections::HashMap;
type Asset = (Mesh, HashMap<u32, Texture>);
const CLANK: u32 = 0x57;
/// The level's slot zero is 0xff because this texture lives in the shared outfit
/// directory. The two final PIF2 members are standard and black-tie variants.
fn original_map(iso: &str) -> Option<Texture> {
	let mut disc = rac_formats::iso::Disc::open(std::path::Path::new(iso)).ok()?;
	let header = disc.read_bytes(1001, 0x1eb0 + 0x398).ok()?;
	let bank = &header[0x1eb0..];
	if u32_at(bank, 0).ok()? != 0x398 {
		return None;
	}
	let sector = u32_at(bank, 4).ok()?.checked_add(u32_at(bank, 0x388).ok()?)?;
	let sectors = u32_at(bank, 0x38c).ok()?;
	if !(33..=64).contains(&sectors) {
		return None;
	}
	let raw = disc.read_sectors(sector as u64, sectors as u64).ok()?;
	if &raw[..4] != b"2FIP" || u32_at(&raw, 8).ok()? != 256 || u32_at(&raw, 12).ok()? != 256 || u32_at(&raw, 16).ok()? != 0x13 {
		return None;
	}
	Texture::new(256, 256, raw.get(0x420..0x10420)?, raw.get(32..0x420)?).ok()
}
fn native(iso: &str) -> Option<(Asset, mobies::MobyClass, anim::Animated)> {
	let level = rac_formats::rc3::level::load_level(iso, 19).ok()?;
	let entry = level.table(0x18, 32).ok()?.into_iter().find(|r| u32_at(r, 4) == Ok(CLANK))?;
	let data = level.block(u32_at(entry, 0).ok()? as usize).ok()?;
	let mut remap = [0xff; 16];
	remap[0] = 0;
	let class = mobies::moby_class_for(level.game, data, &remap, CLANK).ok()?;
	let rig = anim::animation(&level, CLANK).ok()??;
	let idle = rig.sequences.first()?.frames.first()?;
	let pose = rig.pose_frames(idle, idle, 0.);
	if class.mesh.faces.is_empty() || class.joints != pose.len() || class.skin.len() != class.mesh.positions.len() {
		return None;
	}
	let (vertices, normals) = anim::skin(&class, &pose);
	let rest = class.clone(); // [P86 UI] he breathes as well (hero.rs)
	let mut m = class.mesh;
	m.positions = vertices;
	m.normals = normals;
	let mut maps = [Some(original_map(iso)?)];
	let mut textures = HashMap::new();
	for (key, _) in &mut m.faces {
		*key &= KEY_MASK;
		if textures.contains_key(key) {
			continue;
		}
		let slot = key.checked_sub(texture_key(TextureGroup::Moby, 0))?;
		let t = if slot == FLAT_SLOT {
			Texture {
				w: 1,
				h: 1,
				rgba: vec![[128, 128, 128, 255]],
			}
		} else {
			maps.get_mut(slot as usize)?.take()?
		};
		textures.insert(*key, t);
	}
	if maps[0].is_some() {
		return None;
	}
	Some(((m, textures), rest, rig))
}
fn bounds(mesh: &Mesh) -> Option<([f32; 3], [f32; 3])> {
	let mut lo = [f32::INFINITY; 3];
	let mut hi = [f32::NEG_INFINITY; 3];
	for p in &mesh.positions {
		for j in 0..3 {
			if !p[j].is_finite() {
				return None;
			}
			lo[j] = lo[j].min(p[j]);
			hi[j] = hi[j].max(p[j]);
		}
	}
	(hi[2] > lo[2]).then_some((lo, hi))
}
/// Empty lookup leaves the completed solo hero untouched.
pub fn attach(iso: &str, (hero, maps): &mut Asset) -> Option<()> {
	let ((mut other, tex), rest, rig) = native(iso)?;
	let (lo, hi) = bounds(hero)?;
	let (a, b) = bounds(&other)?;
	let h = hi[2] - lo[2];
	let s = 0.56 * h / (b[2] - a[2]);
	let offset = hero.positions.len() as u32;
	if tex.keys().any(|key| maps.contains_key(key)) {
		return None;
	}
	let shift = [lo[0] - 0.135 * h - s * (a[1] + b[1]) * 0.5, (lo[1] + hi[1]) * 0.5 + s * (a[0] + b[0]) * 0.5, lo[2] - s * a[2]];
	super::hero::note_friend(&rest, rig, offset as usize, s, shift);
	// Clank's playable class faces local +X. Turn the whole posed mesh toward the camera.
	let rotate = |[x, y, z]: [f32; 3]| [y, -x, z];
	for n in &mut other.normals {
		*n = rotate(*n);
	}
	for p in &mut other.positions {
		*p = [
			lo[0] - 0.135 * h + s * (p[1] - (a[1] + b[1]) * 0.5),
			(lo[1] + hi[1]) * 0.5 - s * (p[0] - (a[0] + b[0]) * 0.5),
			lo[2] + s * (p[2] - a[2]),
		];
	}
	hero.uvs.resize(offset as usize, [0.; 2]);
	hero.uvs.extend(other.uvs);
	hero.colours.resize(offset as usize, [128.; 4]);
	hero.colours.extend(other.colours);
	hero.normals.resize(offset as usize, [0., 0., 1.]);
	hero.normals.extend(other.normals);
	hero.positions.extend(other.positions);
	hero.faces.extend(other.faces.into_iter().map(|(k, f)| (k, f.map(|i| i + offset))));
	maps.extend(tex);
	Some(())
}
