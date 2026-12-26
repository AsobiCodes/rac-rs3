//! The items the disc's equipment table does not know: packs, gadgets, boots, the shield launcher. Their models lie in the class table
//! every level carries; one level is read once, on the menu art worker, and only these classes are kept.
use crate::ram_anim as ra;
use rac_formats::{
	bytes::{R, u32_at},
	level::{Level, Texture, TextureGroup},
};
use std::sync::OnceLock;

/// The first story level holds every one of them.
const LEVEL: usize = 1;
/// Class ids; their order is also the order of their texture keys.
pub const CLASSES: [u16; 14] = [0x25f, 0x260, 0x261, 0x1235, 0x1e3a, 0x1adf, 0xd0, 0xad, 0xa73, 0xe70, 0x1d7e, 0x1ddb, 0xa5c, 0x1c65];

pub struct Kept {
	/// The class block as the level holds it.
	pub block: Vec<u8>,
	maps: Vec<Texture>,
	/// Joint matrices of the frame `moment` names; empty: the class has none, the rest pose stands.
	pub pose: Vec<[f32; 12]>,
}

fn copy(t: &Texture) -> Texture {
	Texture { w: t.w, h: t.h, rgba: t.rgba.clone() }
}
impl Kept {
	pub fn maps(&self) -> Vec<Texture> {
		self.maps.iter().map(copy).collect()
	}
}

pub fn place(class: u16) -> Option<usize> {
	CLASSES.iter().position(|c| *c == class)
}

pub fn get(iso: &str, class: u16) -> Option<&'static Kept> {
	static LOCKER: OnceLock<Vec<Option<Kept>>> = OnceLock::new();
	let all = LOCKER.get_or_init(|| {
		let read = rac_formats::rc3::level::load_level(iso, LEVEL).and_then(|l| {
			let maps = l.textures(TextureGroup::Moby)?;
			Ok(CLASSES.map(|c| keep(&l, &maps, c)))
		});
		match read {
			Ok(v) => {
				for (c, r) in CLASSES.iter().zip(&v) {
					if let Err(e) = r {
						eprintln!("FAULT menu item {c:x}: {e}");
					}
				}
				v.into_iter().map(Result::ok).collect()
			}
			Err(e) => {
				eprintln!("FAULT menu items: {e}");
				Vec::new()
			}
		}
	});
	all.get(place(class)?)?.as_ref()
}

fn keep(l: &Level, maps: &[Option<Texture>], class: u16) -> R<Kept> {
	let entry = l.table(0x18, 32)?.into_iter().find(|e| u32_at(e, 4) == Ok(u32::from(class)) && u32_at(e, 0) != Ok(0)).ok_or("not in the level")?;
	let block = l.block(u32_at(entry, 0)? as usize)?.to_vec();
	let maps = entry[16..32].iter().take_while(|i| **i != 0xff).map(|i| maps.get(*i as usize).and_then(|t| t.as_ref()).map(copy).ok_or("a texture is missing")).collect::<Result<_, _>>()?;
	let pose = open_frame(class, &block).unwrap_or_default();
	Ok(Kept { block, maps, pose })
}

/// The frame that shows the item ready for use: (sequence, frame). The packs' first ones are folded away.
fn moment(class: u16) -> (usize, usize) {
	match class {
		0x261 => (1, 0),
		_ => (0, 0),
	}
}

fn open_frame(class: u16, block: &[u8]) -> R<Vec<[f32; 12]>> {
	let rig = ra::rig_from_ram(block, 0)?;
	if class == 0x25f {
		return Ok(Vec::new()); // both rotors out, joined by gear.rs `mount`
	}
	let (sequence, frame) = moment(class);
	if usize::from(*block.get(0xc).unwrap_or(&0)) <= sequence || rig.parents.is_empty() {
		return Ok(Vec::new());
	}
	let at = u32_at(block, 0x48 + 4 * sequence)? as usize;
	if at == 0 {
		return Ok(Vec::new());
	}
	let frame = ra::frame_from_word(block, at, u32_at(block, at + 0x1c + 4 * frame)?, rig.parents.len())?;
	let pose = ra::pose_frames(&rig, &frame, &frame, 0., false);
	Ok(if pose.iter().flatten().all(|v| v.is_finite()) { pose } else { Vec::new() })
}
