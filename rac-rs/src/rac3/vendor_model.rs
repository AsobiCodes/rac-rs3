//! The selected class supplies the model and textures. Armor also borrows
//! the player's loaded hero rig. The scene owns each native turntable batch.
use rac_formats::bytes::{span, u32_at, R};
use rac_formats::gamelayout::Game;
use rac_formats::iso::{Disc, SECTOR_SIZE};
use rac_formats::level::Texture;
use rac_formats::mesh::Mesh;
use rac_formats::mobies::{moby_class_for, FLAT_SLOT, KEY_MASK};
use rac_formats::rc2::armor::pif2_textures;
use std::collections::HashMap;
use std::path::Path;
use std::sync::OnceLock;
use crate::modern2_vendor::armor_shop;

#[path = "vendor_model/pose.rs"]
mod pose;

static ARMOR_POSE: OnceLock<pose::Pose> = OnceLock::new();

pub(super) fn armor_pose(ram: &[u8]) {
	pose::capture(&ARMOR_POSE, ram);
}

fn armor_tier(class: u16) -> Option<usize> {
	class.checked_sub(armor_shop::FIRST).map(usize::from).filter(|&t| t < armor_shop::SUITS)
}

/// [P86 UI] No suit.
pub(super) fn is_item(class: u16) -> bool {
	armor_tier(class).is_none()
}

pub(super) fn ready(class: u16) -> bool {
	crate::orbit::enabled() || armor_tier(class).is_none() || ARMOR_POSE.get().is_some()
}

// R&C3's disc header table. The equipment directory has 48 rows, each
// containing a class, a (sector, count) pair for its model and one for audio.
const TABLE: u64 = 1001;
const EQUIPMENT: usize = 0x4588;
const SIZE: usize = 0x3c8;
const ROW: usize = 20;
pub(super) type Asset = (Mesh, HashMap<u32, Texture>);

fn directory(disc: &mut Disc) -> R<Vec<u8>> {
	let table = disc.read_bytes(TABLE, EQUIPMENT + SIZE).map_err(|e| e.to_string())?;
	let dir = &table[EQUIPMENT..];
	if u32_at(dir, 0)? as usize != SIZE || u32_at(dir, 4)? == 0 {
		return Err("missing equipment directory".into());
	}
	Ok(dir.to_vec())
}

fn unpack(pack: &[u8], offset: usize, field: usize) -> R<Vec<u8>> {
	// Member offsets are bytes from the equipment WAD, not from this row.
	let start = (u32_at(pack, field)? as usize).checked_sub(offset).ok_or("bad member offset")?;
	let bytes = span(pack, start, u32_at(pack, field + 4)? as usize)?;
	rac_formats::wad::decompress(bytes).map_err(|e| e.to_string())
}

fn decode(disc: &mut Disc, dir: &[u8], class: u16, orbit:bool) -> R<Asset> {
	let (index, model, images) = equipment_block(disc, dir, class)?;
	asset(index, u32::from(class), &model, images, None, orbit)
}

fn equipment_block(disc: &mut Disc, dir: &[u8], class: u16) -> R<(usize, Vec<u8>, Vec<Texture>)> {
	let id = u32::from(class);
	let (index, row) = dir[8..].chunks_exact(ROW).enumerate()
		.find(|(_, r)| u32_at(r, 0) == Ok(id)).ok_or("no model for this class")?;
	let sector = u64::from(u32_at(row, 4)?);
	let count = u64::from(u32_at(row, 8)?);
	if sector == 0 || !(1..=128).contains(&count) { return Err("invalid equipment record".into()); }
	let lba = u64::from(u32_at(dir, 4)?) + sector;
	let pack = disc.read_sectors(lba, count).map_err(|e| e.to_string())?;
	let offset = (sector * SECTOR_SIZE) as usize;
	let model = unpack(&pack, offset, 0)?;
	let images = pif2_textures(&unpack(&pack, offset, 8)?)?;
	Ok((index, model, images))
}

fn suit(disc: &mut Disc, tier: usize, pose: &pose::Pose, orbit:bool) -> R<Asset> {
	const POS: usize = 0x1eb0;
	const BYTES: usize = 0x398;
	let data = disc.read_bytes(TABLE, POS + BYTES).map_err(|e| e.to_string())?;
	let dir = &data[POS..];
	let base = u64::from(u32_at(dir,4)?);
	if base == 0 || u32_at(dir,0)? as usize != BYTES || tier >= armor_shop::SUITS {
		return Err("invalid armor directory".into());
	}
	let mut member = |off: usize| -> R<Vec<u8>> {
		let at = 8 + tier * 16 + off;
		let rel = u64::from(u32_at(dir,at)?);
		let count = u64::from(u32_at(dir,at+4)?);
		if rel == 0 || !(1..=128).contains(&count) { return Err("invalid armor member".into()); }
		disc.read_sectors(base+rel,count).map_err(|e| e.to_string())
	};
	let (model,_,images) = rac_formats::rc2::armor::attach(&pose.header(),&member(0)?,&member(8)?)?;
	asset(48+tier,u32::from(armor_shop::FIRST)+tier as u32,&model,images,Some(pose),orbit)
}

fn asset(index: usize, id: u32, model: &[u8], images: Vec<Texture>, pose: Option<&pose::Pose>, orbit:bool) -> R<Asset> {
	let mut remap = [0xff; 16];
	for (i, v) in remap.iter_mut().take(images.len()).enumerate() { *v = i as u8; }
	let mut decoded = moby_class_for(Game::Rc3, model, &remap, id)?;
	let body = rac_engine::viewer::studio::visual_identity(&decoded); // [P85 BODY-MAT] before the mesh is replaced
	let equipment = rac_engine::viewer::studio::equipment(&mut decoded);
	if orbit && !equipment {
		if let Some(pose) = pose.filter(|_| index < 48 + armor_shop::SUITS) {
			if let Some(result)=pose.costume(&mut decoded,(index-48) as u32){return result;}
		} else {
			rac_engine::viewer::studio::refine(&mut decoded);
		}
	}
	if let Some(pose) = pose { pose.apply(&mut decoded)?; }
	let mut mesh = decoded.mesh;
	// The player may have a different item in hand. Give these immutable
	// textures distinct keys from the live GS uploads, preserving wrap/cull.
	let base = 0x21_0000 | (index as u32 * 32);
	let mut textures: HashMap<_, _> = images.into_iter().enumerate().map(|(i, t)| (base + i as u32, t)).collect();
	for (key, _) in &mut mesh.faces {
		let slot = *key & 0xffff;
		let tex = if slot == FLAT_SLOT {
			textures.entry(base + 16).or_insert_with(|| Texture { w: 8, h: 8, rgba: vec![[128,128,128,255]; 64] });
			base + 16
		} else { base + slot };
		*key = (*key & !KEY_MASK) | tex;
	}
	if equipment {
		rac_engine::viewer::studio::body_page::wear(body, &mut mesh, &mut textures, base + 17); // [P85 BODY-MAT]
		if orbit {
			rac_engine::viewer::liquid::mark(id, &mut mesh, &mut textures); // a liquid behind the weapon's window
		}
	}
	Ok((mesh, textures))
}

/// One disc handle and at most one equipment directory read per page load.
pub(crate) struct Reader { disc: Disc, dir: Option<Vec<u8>>, iso: String }

impl Reader {
	pub(crate) fn open(iso: &str) -> Option<Self> {
		let disc = Disc::open(Path::new(iso)).ok()?;
		Some(Self { disc, dir: None, iso: iso.to_owned() })
	}

	pub(super) fn load(&mut self, class: u16) -> Option<Asset> {
		self.for_page(class,false)
	}

	/// Worker only. Keep the unbound geometry and source faces intact so
	/// the normal form reader can validate the body and its detachable parts.
	#[allow(dead_code)]
	pub(crate) fn warm_equipment(&mut self, class: u16, mut visit: impl FnMut(&rac_formats::mobies::MobyClass) -> bool) -> Option<()> {
		if self.dir.is_none() { self.dir = directory(&mut self.disc).ok(); }
		let (_, block, images) = equipment_block(&mut self.disc, self.dir.as_deref()?, class).ok()?;
		if images.len() > 16 || block.len() > 4 << 20 { return None; }
		let mut remap = [0xff; 16];
		for (i, v) in remap.iter_mut().take(images.len()).enumerate() { *v = i as u8; }
		let decode = |bytes: &[u8]| moby_class_for(Game::Rc3, bytes, &remap, class.into()).ok();
		if !visit(&decode(&block)?) { return None; }
		use rac_formats::rc2::mobies::PartTable;
		if let Some(parts) = PartTable::read(&block, 0) {
			for bit in 0..15 {
				if parts.get(bit).is_none() { continue; }
				let mut local = block.clone();
				if PartTable::select_file_part(&mut local, bit).is_some()
					&& let Some(part) = decode(&local) && !visit(&part) { return None; }
			}
		}
		Some(())
	}
	/// The same, and what the equipment directory does not know (shield launcher, shield charger): their models lie in the levels.
	#[allow(dead_code)]
	pub(crate) fn any(&mut self, class: u16) -> Option<Asset> {
		use crate::orbit::locker;
		self.load(class).or_else(|| {
			let k = locker::get(&self.iso, class)?;
			asset(64 + locker::place(class)?, u32::from(class), &k.block, k.maps(), None, false).map_err(|e| eprintln!("FAULT item {class:x}: {e}")).ok()
		})
	}
	/// A single WAD read for all additions on this side of the clip.
	#[allow(dead_code)]
	pub(crate) fn equipment_parts(&mut self, class: u16, bits: &[u32]) -> Option<Vec<Asset>> {
		if self.dir.is_none() { self.dir = directory(&mut self.disc).ok(); }
		let (_, block, images) = equipment_block(&mut self.disc, self.dir.as_deref()?, class).ok()?;
		bits.iter().map(|&bit| {
			let mut local = block.clone();
			rac_formats::rc2::mobies::PartTable::select_file_part(&mut local, bit)?;
			let maps = images.iter().map(|t| Texture { w: t.w, h: t.h, rgba: t.rgba.clone() }).collect();
			// The body uses 0..47, suits start at 48 and the locker at 64. One 32-key range per bit.
			asset(128 + bit as usize, class.into(), &local, maps, None, false)
				.map_err(|e| eprintln!("levelup: part {bit} of {class:04x}: {e}")).ok()
		}).collect()
	}

	pub(crate) fn for_page(&mut self,class:u16,orbit:bool)->Option<Asset>{
		// [P86 UI] His idle from the player's disc, on every Orbit page.
		let tier = if class == crate::orbit::gear::TITLE { Some(0) } else { armor_tier(class) };
		if orbit && let Some((t, p)) = tier.zip(pose::menu(&self.iso)) {
			return suit(&mut self.disc, t, &p, true).map_err(|e| eprintln!("FAULT menu suit {t}: {e}")).ok();
		}
        if let Some(tier) = armor_tier(class) {
			return suit(&mut self.disc, tier, ARMOR_POSE.get()?,orbit).ok();
		}
		if self.dir.is_none() { self.dir = directory(&mut self.disc).ok(); }
		let listed = decode(&mut self.disc, self.dir.as_deref()?, class,orbit).ok();
		if listed.is_some() || !orbit {
			return listed;
		}
		// [P86 UI] Packs, gadgets and boots are not in the equipment directory.
		use crate::orbit::locker;
		let k = locker::get(&self.iso, class)?;
		let p = (!k.pose.is_empty()).then(|| pose::Pose::of(k.pose.clone()));
		asset(64 + locker::place(class)?, u32::from(class), &k.block, k.maps(), p.as_ref(), true).map_err(|e| eprintln!("FAULT menu item {class:x}: {e}")).ok()
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn armor_models_on_local_disc_when_available() {
		let Some(iso) = std::env::var_os("RAC3_ISO") else { return };
		let Some(ram) = pose::phoenix() else { return };
		let mut disc = Disc::open(Path::new(&iso)).unwrap();
		let pose = pose::Pose::from_ram(&ram).unwrap();
		for tier in 0..armor_shop::TIERS {
			let (mesh, textures) = suit(&mut disc,tier,&pose,false).unwrap();
			assert!(!mesh.faces.is_empty());
			assert_eq!(mesh.positions.len(), mesh.normals.len());
			// Independent Q11 measurements across all five tiers. The bind
			// pose spans 1.81 units across the arms, the idle 0.71 to 0.77.
			let span = |axis: usize| {
				let values = mesh.positions.iter().map(|p| p[axis]);
				values.clone().fold(f32::NEG_INFINITY, f32::max) - values.fold(f32::INFINITY, f32::min)
			};
			assert!((0.69..0.79).contains(&span(1)), "tier {tier} arm span {}", span(1));
			assert!((1.38..1.46).contains(&span(2)), "tier {tier} height {}", span(2));
			assert!(mesh.faces.iter().all(|(k,_)| textures.contains_key(&(k & KEY_MASK))));
			assert!(rac_engine::vendor_page::icon::render(&mesh,&textures).is_some());
		}
	}

	#[test]
	fn skin_directory_uses_the_hero_rig_without_adding_armor_offers() {
		assert_eq!(armor_shop::TIERS,5);
		assert!(armor_tier(armor_shop::FIRST+14).is_none());
		let Some(iso) = std::env::var_os("RAC3_ISO") else { return };
		let Some(ram) = crate::states::player_ram(25).or_else(pose::phoenix) else { return };
		let pose = pose::Pose::from_ram(&ram).expect("hero rig");
		let mut disc = Disc::open(Path::new(&iso)).unwrap();
		for tier in armor_shop::TIERS..armor_shop::SUITS {
			assert_eq!(armor_tier(armor_shop::FIRST+tier as u16),Some(tier));
			let (mesh, textures) = suit(&mut disc,tier,&pose,false).unwrap_or_else(|e| panic!("skin {tier}: {e}"));
			assert!(!mesh.faces.is_empty() && mesh.positions.len()==mesh.normals.len());
			assert!(mesh.positions.iter().chain(&mesh.normals).flatten().all(|n| n.is_finite()));
			assert!(mesh.faces.iter().all(|(k,_)| textures.contains_key(&(k & KEY_MASK))),"skin {tier}");
			assert!(rac_engine::vendor_page::icon::render(&mesh,&textures).is_some());
		}
	}

	#[test]
	fn equipment_models_on_local_disc_when_available() {
		let Some(iso) = std::env::var_os("RAC3_ISO") else { return };
		let mut disc = Disc::open(Path::new(&iso)).unwrap();
		let dir = directory(&mut disc).unwrap();
		let mut seen = std::collections::HashSet::new();
		for row in dir[8..].chunks_exact(ROW) {
			let id = u16::try_from(u32_at(row, 0).unwrap()).unwrap();
			if id == 0 { continue; }
			let (mesh, textures) = decode(&mut disc, &dir, id,false).unwrap_or_else(|e| panic!("class {id:x}: {e}"));
			assert!(!mesh.faces.is_empty() && mesh.positions.len() == mesh.normals.len());
			assert!(mesh.faces.iter().all(|(k, _)| textures.contains_key(&(k & KEY_MASK))));
			assert!(textures.keys().all(|&k| seen.insert(k)));
			assert!(rac_engine::vendor_page::icon::render(&mesh,&textures).is_some(), "no thumbnail for class {id:x}");
		}
		assert!(!seen.is_empty());
	}

	#[test]
	fn malformed_equipment_member_cannot_index_another_entry() {
		assert!(unpack(&[0;16], 2048, 0).is_err());
		assert!(unpack(&[255;16], 2048, 8).is_err());
	}
}
