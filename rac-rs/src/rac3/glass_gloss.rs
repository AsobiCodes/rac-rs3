//! The PS2 lays a second layer on the glass of its moving objects: a small picture mapped by the view (`MobyClass::metal`), soft white spots that
//! stand for the light. Our glass has real reflections and highlights, and there the small picture is a hard green blot (Phoenix, tram door, 0082).
//! Rule by the disc's shape, no list of models: a face of that layer which lies on a see-through face of the same body is left out. All 27 such
//! classes of maps 1 to 27 have their whole layer on the glass [C, census of the disc]. Chrome on solid faces, faces of their own (domes) and
//! everything held or worn (pages of GS memory) stay. Switch: RAC_TUNE glass_gloss=1 draws the layer again.
use rac_formats::level::Texture;
use rac_formats::mobies::{MetalPacket, MobyClass, KEY_MASK};
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

/// No texel above this is solid (the engine's `blend_only`).
const SOLID: u8 = 250;
/// The key group of the level file's own pages (scene_draw.rs: `RAM_GROUP` for the others).
const LEVEL: u32 = 1;

/// Is the layer left out?
pub fn off() -> bool {
	rac_engine::devtune::f32("glass_gloss", 0.0) < 0.5
}

/// A level page with some cover but no solid texel.
pub fn see_through(tex: &rac_engine::viewer::gpu::plan64::Images, key: u32) -> bool {
	let key = key & KEY_MASK;
	key >> 16 == LEVEL && tex.get(&key).is_some_and(|t| known(key, t))
}

/// The answer by page: what the picture was (`mark`) and what came out. One entry a page, overwritten by the next level's.
static KNOWN: Mutex<Option<HashMap<u32, (u64, bool)>>> = Mutex::new(None);

/// A picture's mark: place and size of its points and 64 of them spread over it. Another picture under the same key has another one.
fn mark(t: &Texture) -> u64 {
	let mix = |h: u64, x: u64| (h ^ x).wrapping_mul(0x100_0000_01b3);
	let h = mix(mix(0xcbf2_9ce4_8422_2325, t.rgba.as_ptr() as u64), t.rgba.len() as u64);
	let step = (t.rgba.len() / 64).max(1);
	t.rgba.iter().step_by(step).fold(h, |h, p| mix(h, u32::from_le_bytes(*p) as u64))
}

/// Reads all points of a picture only the first time it is asked for; a solid one ends at its first solid point.
fn known(key: u32, t: &Texture) -> bool {
	let now = mark(t);
	let mut k = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
	let k = k.get_or_insert_with(HashMap::new);
	if let Some(&(_, clear)) = k.get(&key).filter(|x| x.0 == now) {
		return clear;
	}
	let clear = t.rgba.iter().all(|p| p[3] <= SOLID) && t.rgba.iter().any(|p| p[3] > 0);
	k.insert(key, (now, clear));
	clear
}

type Corner = [i32; 3];

/// Three corners in 5 mm steps, in one order.
fn place(p: [[f32; 3]; 3]) -> [Corner; 3] {
	let mut v = p.map(|c| c.map(|x| (x * 200.0).round() as i32));
	v.sort_unstable();
	v
}

/// The metal packets of `c` without the faces on its glass; None when none is left. The corners stay: a pose carries them by number.
pub fn packets(c: &MobyClass, tex: &rac_engine::viewer::gpu::plan64::Images) -> Option<Vec<MetalPacket>> {
	if !off() { return Some(c.metal.clone()); }
	let mut keys: Vec<u32> = c.mesh.faces.iter().map(|f| f.0 & KEY_MASK).collect();
	keys.sort_unstable();
	keys.dedup();
	keys.retain(|&k| see_through(tex, k));
    by_pages(c,&keys)
}

pub(crate) fn by_pages(c:&MobyClass,keys:&[u32])->Option<Vec<MetalPacket>> {
    let mut out=c.metal.clone();
	if keys.is_empty() {
		return Some(out);
	}
	let glass: HashSet<_> = c.mesh.faces.iter().filter(|f| keys.contains(&(f.0 & KEY_MASK))).map(|f| place(f.1.map(|i| c.mesh.positions[i as usize]))).collect();
	for p in &mut out {
		let at = &p.positions;
		p.faces.retain(|f| !glass.contains(&place(f.1.map(|i| at[i as usize]))));
	}
	out.iter().any(|p| !p.faces.is_empty()).then_some(out)
}
