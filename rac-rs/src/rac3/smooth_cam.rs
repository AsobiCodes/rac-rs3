//! Route Smooth raw counts and stick bytes into the follow update.
//! Classic and first person retain their separate input paths.
use crate::mouse_turn::{CURRENT, FOCUS, rd32, vec3};
use ee_oracle::mem::Mem;
use std::sync::OnceLock;

pub(crate) const LAGGED: usize = 0xc0;

/// [b23 C2] The follow camera's own eye after a field: x / y of the lagged +0xc0 + current, z of the focus + current (+0xc0 stands
/// 1.9..3.9 m below the focus: dumps l2_100, c23_l18_2600, d160, whose record eyes are focus z + current z).
pub(crate) fn eye(ram: &[u8], b: usize) -> Option<[f32; 3]> {
	let (l, f, c) = (vec3(ram, b + LAGGED)?, vec3(ram, b + FOCUS)?, vec3(ram, b + CURRENT)?);
	let e = [l[0] + c[0], l[1] + c[1], f[2] + c[2]];
	e.iter().all(|x| x.is_finite()).then_some(e)
}

pub(crate) fn log_on() -> bool {
	static L: OnceLock<bool> = OnceLock::new();
	*L.get_or_init(|| std::env::var_os("RAC3_SMOOTH_LOG").is_some())
}

/// Keep the diagnostics for cameras owned by the game (rides, scripted views).
fn follow_mode(ram: &[u8]) -> bool {
	use std::sync::atomic::{AtomicU32, Ordering};
	static SEEN: AtomicU32 = AtomicU32::new(1);
	if crate::camera_mode::follow(ram) { return true; }
	match rd32(ram, crate::camera_mode::FLAGS) {
		None => false,
		Some(m) => {
			if SEEN.swap(m, Ordering::Relaxed) != m {
				eprintln!("rac3: camera: Smooth leaves the game's camera mode {m:#x} alone (not the follow camera)");
			}
			false
		}
	}
}

/// game.rs, before each field: the sticks the game gets and what the mouse / stick did to the camera for the late look. `s` = the
/// pad's sticks [rx, ry, lx, ly], `fed` = a scripted pad's sticks for this field (test runs).
#[allow(clippy::too_many_arguments)]
pub fn sticks(look: &mut crate::mouse_look::Look, turn: &mut crate::mouse_turn::Turn, mem: &mut Mem, s: [u8; 4], buttons: u16, fed: Option<[u8; 4]>, frozen: bool, field: u64) -> ([u8; 4], Option<crate::late_look::Field>) {
	let smooth = crate::camera_mode::pc_orbit(&mem.ram);
	if !smooth {
		// Classic (build 20): a scripted stick replaces the mouse path.
		if let Some(f) = fed {
			return (f, None);
		}
	}
	let s = fed.unwrap_or(s);
	crate::cam3_hand::begin(field);
	let cam = turn.ready(&mem.ram);
	// [b34 CAM3] Smooth = the hand inside retail's follow update (cam3_hand.rs) turns the camera: here only the input is taken (nothing
	// is written to RAM). The follow camera counts while the gate holds or the hand ran in the last fields.
	let mode = smooth && follow_mode(&mem.ram);
	let follow = mode && !frozen && cam != Some(crate::mouse_fp::LOOK) && (cam.is_some() || crate::cam3_hand::live(field));
	if follow {
		// Smooth: the right stick is the PC's (the game gets it centred), the mouse is never blocked by it.
		let free = [0x80, 0x80, s[2], s[3]];
		look.context(&mem.ram, buttons, frozen);
		let (st, counts) = look.smooth(free, field);
		let stick = if look.qs_took { [128; 2] } else { [s[0], s[1]] };
		crate::cam3_hand::queue(field, counts, stick, buttons & 3 != 0 && !look.qs_took, !look.qs_took && crate::mouse_look::may_hold(free));
		return (st, None);
	}
	if !frozen && (!mode || cam == Some(crate::mouse_fp::LOOK)) {
		crate::cam3_hand::drop_hold();
	}
	if !crate::mouse_look::may_hold(s) {
		turn.release();
	}
	// [b35 CAM4] Classic: the follow camera's turn is queued for the hand inside retail's follow update (`cam4_classic.rs`); the block
	// counts while the gate holds or retail's follow update ran in the last fields (`cam3_hand::seen_block`: the gate shuts while the hero
	// runs [I]; not exercised by a test run: a scripted pad stick replaces the Classic mouse path, above).
	let blk = if smooth || !crate::camera_mode::follow(&mem.ram) { None } else { cam.filter(|&c| c != crate::mouse_fp::LOOK).or_else(|| crate::cam3_hand::seen_block(field)) };
	crate::cam4_classic::strafe(buttons & 3 != 0 && !frozen);
	if blk.is_none() {
		crate::cam4_classic::release();
	}
	// [K2] Quick Select by mouse needs the ring state (Triangle held, not frozen, follow camera): mouse_qs.rs.
	look.context(&mem.ram, buttons, frozen);
	// Only consume direct deltas if a turn below can actually receive them.
	let first = cam == Some(crate::mouse_fp::LOOK);
	let gun = crate::mouse_turret::gun(&mem.ram);
	let (st, [yaw, pitch]) = look.field(s, first || gun.is_some() || blk.is_some(), field);
	// [RV13 m5] Mouse motion behind the pause menu / a vendor is taken (so it is not paid after) but turns nothing.
	if frozen {
		return (st, None);
	}
	let keep = |f: Option<crate::late_look::Field>| f.filter(|_| !look.qs_took && crate::mouse_look::may_hold(s));
	// The first-person look's own turn (`mouse_fp.rs`, still written before the field: left for a look hand).
	if first {
		let late = turn.turn(mem, crate::mouse_fp::LOOK, yaw, pitch);
		// [061 XH2] The lock-strafe camera stands behind him: the late look's turn about the eye is not its own.
		return (st, keep(late.filter(|_| !crate::camera_mode::behind(&mem.ram))));
	}
	if let Some(g) = gun {
		return (st, keep(crate::mouse_turret::turn(mem, g, yaw, pitch)));
	}
	let late = blk.and_then(|b| {
		crate::cam4_classic::queue(&mem.ram, b, yaw, pitch, field)
	});
	(st, keep(late))
}

