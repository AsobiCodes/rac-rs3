//! Thin sheets of mist that the game hangs in the air as bodies (R&C3 map 11: domed cloud sheets, up to 77 m wide). Seen along its face such a
//! sheet shows its fold as a hard cornered line; here it fades out by the angle of view before that (viewer.rs `moby_a`). The pack names the
//! classes by the game's own ids, which stay the same on every map. RAC_TUNE soft_sheet=0 leaves them as the game has them.
use std::sync::RwLock;

/// Bit of `PropInst::k[0]`; the shader hands it on in `VOut::metal`.
pub(in crate::viewer) const FLAG: u32 = 0x200;
static KEYS: RwLock<Vec<u32>> = RwLock::new(Vec::new());

/// The live classes (mesh key, the game's id), and the ids that are such sheets.
pub fn classes(live: impl Iterator<Item = (u32, u16)>, sheets: &[u16]) {
	let mut keys = KEYS.write().unwrap_or_else(|e| e.into_inner());
	keys.clear();
	if crate::devtune::f32("soft_sheet", 1.) < 0.5 {
		return;
	}
	for (key, id) in live {
		if sheets.contains(&id) && !keys.contains(&key) {
			keys.push(key);
		}
	}
}

pub(in crate::viewer) fn flag(key: u32) -> u32 {
	if KEYS.read().unwrap_or_else(|e| e.into_inner()).contains(&key) { FLAG } else { 0 }
}
