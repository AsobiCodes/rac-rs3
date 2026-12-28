//! The cockpit's monitor is a separate draw target. The ship samples it
//! later in the same field. Preserve this order while the inset is visible.
use crate::addrs_moby::{class_id, drawn, flags, position};

pub(crate) mod slides;

const COCKPIT: u16 = 0x0d54;
const SCREEN: u16 = 0x0946;
const SPEAKER: u16 = 0x0446;

/// Setup of the 256-wide offscreen portrait sampled by the moving screen.
/// The first untextured sprite clears colour and depth, the eight adjacent
/// strips set destination alpha. Preserve both in their original order.
pub(crate) fn portrait_setup(d: &rac_engine::retail_layer::Draw) -> bool {
    if d.frame != 0x0004_01df || d.ty != 6 || !d.uniform { return false; }
    match (d.at, d.colour, d.bounds) {
        (0x106, [0, 0, 0, 0], [0, 0, 256, 255]) => true,
        (0x146, [128, 128, 0, 128], [x, 0, end, 255]) =>
            d.blend == 0x80_0000_004a && (0..256).contains(&x) && x % 32 == 0 && end == x + 32,
        _ => false,
    }
}

/// [b74 BW] The records of a cockpit call on screen: the cockpit whose screen samples the portrait buffer (class id 0x0d54 with the
/// SCREEN bits) and the speaker(s) drawn into that buffer by an origin-relative camera. None = no call. The native picture leaves
/// exactly these to the GS overlay (`hand_over`): their moby runs then run as orphans (engine gsfull/orphan.rs), so the GS draws the
/// portrait into its buffer and the cockpit samples it in the same field, in the game's order, while the native renderer keeps the
/// world. Build 69 gave the whole picture to the software GS during the call instead [C: q12 = level 12 call, 6-31 fields a second].
pub fn call(ram: &[u8]) -> Option<Vec<u32>> {
	if !crate::omni_bind::cutscene(ram) { return None }
	let (_, t) = crate::omni_dyn::table(ram)?;
	let (mut screen, mut actors) = (Vec::new(), Vec::new());
	for p in (t.start..t.end).step_by(0x100) {
		if ram.get(p as usize + 32).copied().unwrap_or(255) >= 253 || drawn(ram, p) != Some(true) {
			continue;
		}
		let Some(bits) = flags(ram,p) else { continue };
		// In the same level both the parked ship (0x0163) and its film
		// counterpart can be present. Only the latter samples the call.
		if bits & SCREEN == SCREEN && class_id(ram, p) == Some(COCKPIT) {
			screen.push(p);
		} else if bits & SPEAKER == SPEAKER && position(ram, p).is_some_and(|v| v.iter().all(|x| x.abs() < 1.0)) {
			// The separate portrait is rendered by an origin-relative camera.
			// Speaker flags include material and animation bits: 0x0446 in
			// the level 12 call, 0x4556 in the level 19 call.
			actors.push(p);
		}
	}
	if screen.is_empty() || actors.is_empty() { return None }
	screen.extend(actors);
	Some(screen)
}

/// A cockpit call is on screen.
pub fn active(ram: &[u8]) -> bool {
	call(ram).is_some()
}

/// Build 69..74 default was the whole PS2 picture while a call is on screen; since build 75 the native path below is the default (RAC3_SHIPCALL=ps2 = old):
/// the call stays native and `hand_over` gives the two models to the overlay. Was NOT ready in b74 [C: b74 BW runs b74BW_new12_b vs gs12_b, q12 fields
/// 60 / 200 / 400; fixed b75 GD / GD2 / GL]: the orphan runs drew only fragments of the cockpit (hull, bezel and the monitor's portrait missing), so the native
/// picture showed the hangar floor where the GS shows the cockpit. Next: which VU1 programs draw class 0x0d54 (not only the moby
/// program `MENU_PROG`, whose runs are the only ones the orphan rule runs) and the portrait's FRAME (side buffer or not).
fn whole_gs() -> bool {
	static V: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	// Native cockpit by default since build 75 (L12 / L19 match the PS2 after GD2 / GL, ~8 f/s faster); RAC3_SHIPCALL=ps2 = whole PS2 picture.
	*V.get_or_init(|| std::env::var("RAC3_SHIPCALL").is_ok_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "ps2" | "gs")))
}

/// game.rs: does this field need the whole PS2 picture for a cockpit call? Only with RAC3_SHIPCALL=ps2 (build 75: native by default).
pub fn gs_picture(ram: &[u8]) -> bool {
	whole_gs() && active(ram)
}

/// scene.rs: under RAC3_SHIPCALL=native leaves the call's cockpit and speaker records out of the native moby list (see `call`).
pub fn hand_over(ram: &[u8], list: &mut Vec<crate::scene::MobyRec>) {
	use std::sync::atomic::{AtomicBool, Ordering};
	static ON: AtomicBool = AtomicBool::new(false);
	let recs = if whole_gs() { None } else { call(ram) };
	if ON.swap(recs.is_some(), Ordering::Relaxed) != recs.is_some() {
		eprintln!("rac3: cockpit call: {}", recs.as_ref().map_or("ended".to_string(), |r| format!("{} records drawn by the GS overlay {:x?}", r.len(), r)));
	}
	if let Some(r) = recs {
		if let Ok(mut t) = TAKEN.lock() {
			*t = list.iter().filter(|m| r.contains(&m.addr)).map(|m| (m.addr, m.class)).collect();
		}
		list.retain(|m| !r.contains(&m.addr));
	}
}

/// [b74 CC] Units (`MobyRec::class`) of the call's records `hand_over` took out of the native list this field (find-out log only).
static TAKEN: std::sync::Mutex<Vec<(u32, u32)>> = std::sync::Mutex::new(Vec::new());

/// [b74 CC] Find-out, RAC3_CCLOG=N: every N-th field, the index-list keys of the call's units and those the native set also holds
/// (a key collision keeps the call's run skipped as a native moby), with the native units that own them.
pub fn check(ram: &[u8], field: u64, list: &[crate::scene::MobyRec], native: &[u64]) {
	static N: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
	let n = *N.get_or_init(|| std::env::var("RAC3_CCLOG").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(0));
	if n == 0 || field % n != 0 {
		return;
	}
	let taken = TAKEN.lock().map(|t| t.clone()).unwrap_or_default();
	for (addr, unit) in taken {
		let keys = crate::scene::index_keys_of(ram, unit);
		let hit: Vec<u64> = keys.iter().copied().filter(|k| native.contains(k)).collect();
		let owners: Vec<(u32, Option<u16>)> = list
			.iter()
			.filter(|m| crate::scene::index_keys_of(ram, m.class).iter().any(|k| hit.contains(k)))
			.map(|m| (m.addr, class_id(ram, m.addr)))
			.collect();
		eprintln!("cc: field {field} rec {addr:#x} id {:?} unit {unit:#x}: {} keys {:x?}; native holds {} {:x?} owners {:x?}", class_id(ram, addr), keys.len(), keys, hit.len(), hit, owners);
	}
}
