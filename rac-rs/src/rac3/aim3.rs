//! Smooth strafe aiming. The held-item loop runs before or after the camera
//! depending on the field. Only use a fresh view from this level.
//! SCES-52456 Florana 0x4c2930, Veldin 0x4ed188. The N60 spawn
//! 0x358500 checks +0x16b0 and calls 0x4a11d0 to converge from the
//! muzzle to +0x1650. The Shock Blaster uses the view axes for spread.
use crate::modcam_pose::{add3, dot3, scale3, sub, unit3, Pose, Probe, V3};
use ee_oracle::{cpu::Cpu, hs_reloc::{Reloc, RelocHand}, mem::Mem};
use std::sync::{Mutex, OnceLock, atomic::{AtomicBool, AtomicU64, Ordering::Relaxed}};

const SPEC: &str = "reloc aim_update entry 0x4c2930 len 0x19c
mhash 0xe7a113514211c5da
mask 0x6c 0x3ffffff
mask 0xb0 0x3ffffff
mask 0xd4 0xffff
mask 0xf0 0xffff
mask 0xf8 0x3ffffff
mask 0x164 0x3ffffff
";
fn reloc() -> &'static Reloc {
	static SPEC_DATA: OnceLock<Reloc> = OnceLock::new();
	SPEC_DATA.get_or_init(|| Reloc::parse(SPEC).unwrap())
}
pub fn register() {
	static HAND: RelocHand = RelocHand { name: "aim3", reloc, est: 48, f: update };
	ee_oracle::rec::register_reloc_hand(&HAND);
}

#[derive(Clone, Copy)]
struct Sight {
	field: u64,
	level: u32,
	item: u8,
	locked: bool,
	key: Option<u32>,
	point: V3,
	forward: V3,
}

static VIEW: Mutex<Option<Sight>> = Mutex::new(None);
static HELD: AtomicU64 = AtomicU64::new(0);
static INSIDE: AtomicBool = AtomicBool::new(false);

pub fn begin(field: u64, buttons: u16, frozen: bool) {
	static OVERRIDE: OnceLock<Option<bool>> = OnceLock::new();
	let on = !frozen && buttons & 3 != 0 && buttons & 0x14 == 0 && crate::opt_rows_cam_mode::pc_follow()
		&& OVERRIDE.get_or_init(|| std::env::var_os("RAC3_AIM").map(|v| v != "0"))
			.unwrap_or_else(|| crate::aim_rows::reticle(&crate::options::get()));
	HELD.store(if on { field + 1 } else { 0 }, Relaxed);
	if !on {
		*VIEW.lock().unwrap() = None;
	}
}

// Start level with Ratchet, so scenery between his back and the camera
// cannot pull the aim behind him. The retail shot still collides normally.
fn target(pose: Pose, hero: V3, walls: &mut dyn Probe) -> V3 {
	let dir = pose.rows[0];
	let depth = dot3(add3(hero, scale3(pose.eye, -1.0)), dir).max(0.0);
	let start = add3(pose.eye, scale3(dir, depth));
	let far = add3(start, scale3(dir, 120.0));
	walls.seg(start, far).unwrap_or(far)
}

pub fn view(ram: &[u8], level: u32, pose: Pose, input: &crate::modcam_pose::PoseIn, aiming: bool, walls: &mut dyn Probe) {
	let Some(field) = HELD.load(Relaxed).checked_sub(1) else { return };
	if !aiming || field as u32 != input.field { return; }
	let mut view = VIEW.lock().unwrap();
	*view = None;
	let Some((family, _)) = crate::arsenal::held(ram) else { return };
	if family.aim == crate::arsenal::Aim::Retail || crate::omni_bind::cutscene(ram)
		|| crate::addrs::u32_at(ram, 0x1a6290) != Some(0) { return; }
	// Inverted walkways reverse the hero's up vector. Cast from the same
	// chest height on every surface, following the actual rolled view.
	let gun = add3(input.hero, input.up);
	let lock = if family.aim == crate::arsenal::Aim::Direct {
		crate::lock3::select(ram, pose, gun, walls)
	} else { None };
	let point = lock.unwrap_or_else(|| target(pose, gun, walls));
	let forward = lock.map_or(pose.rows[0], |p| unit3(sub(p,gun)));
	if !point.into_iter().chain(forward).all(f32::is_finite) { return; }
	let key = lock.filter(|_| rac_engine::viewer::pace::presentation_fixes()).and_then(|p| crate::lock3::key_for(ram, p));
	*view = Some(Sight { field, level, point, forward, item: family.base, locked: lock.is_some(), key });
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mark { Centre, Lock(V3) }

// Input n generates picture n+1. Match the completed field passed to
// Live::route, while keeping the held-item hook in input coordinates.
fn picture_mark(picture: u64, held: u64, sight: Sight) -> Option<Mark> {
	if picture == 0 || picture != held || sight.field != picture - 1 { return None; }
	Some(if sight.locked { Mark::Lock(sight.point) } else { Mark::Centre })
}

pub fn marker(picture: u64) -> Option<(Mark, Option<(u32, u32)>)> {
	let sight = (*VIEW.lock().ok()?)?;
	Some((picture_mark(picture, HELD.load(Relaxed), sight)?, sight.key.map(|k| (sight.level, k))))
}

fn covered(item: u32) -> bool {
	crate::arsenal::record(item).is_some_and(|(family, _)| family.aim != crate::arsenal::Aim::Retail)
}

fn sight(m: &mut Mem) -> Option<Sight> {
	let field = HELD.load(Relaxed).checked_sub(1)?;
	let v = (*VIEW.lock().ok()?)?;
	if field.wrapping_sub(v.field) > 1 || v.level != m.rd32(crate::addrs::CUR_LEVEL)
		|| !crate::camera_mode::follow(&m.ram) || m.rd32(0x1a6290) != 0 || !covered(m.rd32(crate::weapon_keys::IN_HAND as u32))
		|| crate::arsenal::held(&m.ram)?.0.base != v.item
		|| crate::omni_bind::cutscene(&m.ram) || !v.point.into_iter().chain(v.forward).all(f32::is_finite) {
		return None;
	}
	Some(v)
}

fn replace(m: &mut Mem, a: u32, value: u32) -> (u32, u32, u32) {
	let old = m.rd32(a);
	m.wr32(a, value);
	(a, old, value)
}

fn update(c: &mut Cpu) -> bool {
	if INSIDE.load(Relaxed) { return false; }
	let Some(v) = sight(&mut c.mem) else { return false };
	INSIDE.store(true, Relaxed);
	let held = HELD.load(Relaxed);
	let m = &mut c.mem;
	let save = [
		replace(m, 0x1a6290, 1),
		replace(m, 0x1a6010, 0),
		replace(m, 0x1a6230, v.point[0].to_bits()),
		replace(m, 0x1a6234, v.point[1].to_bits()),
		replace(m, 0x1a6238, v.point[2].to_bits()),
		replace(m, 0x1a52d0, v.forward[0].to_bits()),
		replace(m, 0x1a52d4, v.forward[1].to_bits()),
		replace(m, 0x1a52d8, v.forward[2].to_bits()),
	];
	if crate::smooth_cam::log_on() {
		eprintln!("aim3: field {} item {:#x} ray {:.3?} point {:.2?} lock={}", held-1, v.item, v.forward, v.point, v.locked);
	}
	c.call(c.pc);
	for (addr, old, written) in save {
		if c.mem.rd32(addr) == written { c.mem.wr32(addr, old); }
	}
	INSIDE.store(false, Relaxed);
	true
}

#[cfg(test)]
mod tests {
	use super::*;
	struct Wall;
	impl Probe for Wall {
		fn seg(&mut self, a: V3, b: V3) -> Option<V3> {
			assert_eq!(a,[0.,0.,2.]);
			assert_eq!(b,[120.,0.,2.]);
			Some([8.,0.,2.])
		}
	}
	#[test]
	fn picture_follows_input_once_and_clears_on_release() {
		let mut s = Sight { key: None, field: 95, level: 13, item: 0x27, locked: false, point: [4.,3.,5.], forward: [1.,0.,0.] };
		assert_eq!(picture_mark(96,96,s),Some(Mark::Centre));
		s.locked = true;
		assert_eq!(picture_mark(96,96,s),Some(Mark::Lock(s.point)));
		for (picture, held) in [(0,0),(95,96),(96,0),(96,97),(97,97)] {
			assert!(picture_mark(picture,held,s).is_none());
		}
	}
	#[test]
	fn centre_ray_starts_at_hero_depth() {
		for zoom in [2.,7.,14.] {
			let p = Pose { eye: [-zoom,0.,2.], rows: crate::modcam_pose::rows(0.,0.) };
			assert_eq!(target(p,[0.,0.,1.],&mut Wall),[8.,0.,2.]);
		}
	}
	#[test]
	fn upgraded_n60_but_no_melee_or_hydra() {
		assert!(covered(0x2f) && covered(0x36));
		assert!(!covered(9) && !covered(0x47) && !covered(0x7f) && !covered(0x9b) && !covered(0xc2));
		assert!(covered(0x57) && covered(0x67) && covered(0x94) && covered(0xbc));
		assert!(!covered(0x9c) && !covered(0x0c));
	}
}
