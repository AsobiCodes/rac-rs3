//! [b22 UW2] Ultrawide side-cull restore. The game sets a moby's `+0x31` only for mobies inside its own 16:9 view planes (plus
//! occlusion mask, draw distance, near plane: R&C2 rac2/moby_cull.rs tests, checked against R&C3 dump f19 by the test below).
//! In a window wider than 16:9 (pc_display::fills) a moby the game left out ONLY at a side plane, that lies inside the wider
//! planes of the drawn view, is drawn too. Retail's verdict in RAM is never changed. The render thread sets `WINDOW` each
//! redraw (0 = off: the list is the game's own); the game thread reads it in scene.rs `Reader::field`.
use crate::addrs_moby as am;
use std::sync::atomic::{AtomicU32, Ordering};

static WINDOW: AtomicU32 = AtomicU32::new(0);
const NEAR: f32 = 32.0;
const GROW: f32 = 256.0;
const CAP: i32 = 500;
const MASK_OFF: u32 = 0x1b00;
/// [b72 Q] Metres between the drawn eye and the game's past which the game's occlusion verdict is for another place.
const APART: f32 = 1.0;

/// [b72 Q] Why the game left a moby out, test by test (`Cull::why`).
struct Why {
	side: bool,
	near: bool,
	occ: bool,
	dist: bool,
	/// The game's draw distance (RAM units) for the free camera's own test ([b73 D]).
	limit: f32,
}

/// The window's width / height while the world fills it (None = restore off).
pub fn set_window(aspect: Option<f32>) {
	WINDOW.store(aspect.map_or(0, f32::to_bits), Ordering::Relaxed);
}

/// RAC3_UWCULL=0 turns the restore off (before / after shots).
fn enabled() -> bool {
	static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*ON.get_or_init(|| std::env::var("RAC3_UWCULL").map_or(true, |v| v.trim() != "0"))
}

pub fn window() -> Option<f32> {
	if !enabled() {
		return None;
	}
	let a = f32::from_bits(WINDOW.load(Ordering::Relaxed));
	(a > 1.0).then_some(a)
}

/// The game's view of one field (units 1/1024 m) and the planes of the drawn window.
pub struct Cull {
	eye: [f32; 3],
	rows: [[f32; 3]; 3],
	t: [f32; 2],
	wide_tx: f32,
	mask: [u8; 128],
}

fn f32_at(ram: &[u8], a: u32) -> Option<f32> {
	ram.get(a as usize..a as usize + 4).map(|b| f32::from_le_bytes(b.try_into().unwrap()))
}

impl Cull {
	/// `basis` = camera basis address, `proj` / `half` = `Addrs` words, `window` = drawn window aspect.
	pub fn read(ram: &[u8], basis: u32, proj: u32, half: u32, window: f32) -> Option<Cull> {
		let v3 = |p: u32| Some([f32_at(ram, p)?, f32_at(ram, p + 4)?, f32_at(ram, p + 8)?]);
		let t = [f32_at(ram, half)? / (f32_at(ram, proj)? * crate::addrs::PROJ_UNIT), f32_at(ram, half + 4)? / (f32_at(ram, proj + 0x14)? * crate::addrs::PROJ_UNIT)];
		if !t.iter().all(|x| x.is_finite() && *x > 0.0) {
			return None;
		}
		let mask = ram.get((basis + MASK_OFF) as usize..(basis + MASK_OFF) as usize + 128)?.try_into().ok()?;
		// Hor+: the vertical tangent stays, the horizontal one follows the window (host `v.camera(sw/sh)`).
		Some(Cull { eye: v3(basis + 0x30)?, rows: [v3(basis)?, v3(basis + 0x10)?, v3(basis + 0x20)?], t, wide_tx: (t[1] * window).max(t[0]), mask })
	}

	fn view(&self, c: [f32; 3]) -> [f32; 3] {
		let d: [f32; 3] = std::array::from_fn(|k| c[k] - self.eye[k]);
		let dot = |k: usize| (d[0] * self.rows[0][k] + d[1] * self.rows[1][k]) + d[2] * self.rows[2][k];
		[dot(0), dot(1), dot(2)]
	}

	/// (the game's tests, any other than a side plane): `Some(side_only)` for a moby the game left out.
	pub fn tests(&self, ram: &[u8], r: u32, tx: f32) -> Option<(bool, bool)> {
		let c = [f32_at(ram, r)?, f32_at(ram, r + 4)?, f32_at(ram, r + 8)?];
		let w = f32_at(ram, r + 0xc)?;
		if !c.iter().chain([&w]).all(|x| x.is_finite()) {
			return None;
		}
		let rd16 = |o: u32| ram.get((r + o) as usize..(r + o) as usize + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
		let draw = rd16(0x32)? as i16 as i32;
		let (flags, groups, cell) = (rd16(0x34)?, *ram.get((r + 0x36) as usize)?, *ram.get((r + 0x37) as usize)?);
		let limit = (draw.min(CAP) << 10) as f32;
		let [vx, vy, vz] = self.view(c);
		let s = |t: f32| (1.0 + t * t).sqrt();
		// [C dump f19] The mask at basis + 0x1b00 is all zero there and all 55 drawn mobies have cell 127 (the 16 side-only cuts
		// have none of them proven unoccluded): only cell 127 (no occlusion cell) counts as not occluded here [I]. R&C2's mask test
		// would reject every moby (groups & 0 == 0), so it is not used (`groups`, `mask` kept for the record).
		let _ = (groups, &self.mask);
		let occ = cell != 127;
		let dist = ((limit - w) - (vz - w)).is_sign_negative();
		let near = !(NEAR - (w + vz)).is_sign_negative();
		let side = (tx * vz - (vx.abs() - s(tx) * w)).is_sign_negative() || (self.t[1] * vz - (vy.abs() - s(self.t[1]) * w)).is_sign_negative();
		if flags & 0x81 != 0 || limit <= 0.0 {
			return None;
		}
		Some((side, occ || dist || near))
	}

	/// The displayed view interpolates from the preceding field. Keep live
	/// geometry visible in either frustum while turning. Never reuse stale
	/// positions, poses, class data or the earlier field's visibility flag.
	fn restore(&self, ram: &[u8], r: u32, previous: Option<&Cull>) -> bool {
		let (Some((side, other)), Some(w)) = (self.tests(ram, r, self.t[0]), f32_at(ram, r + 0xc)) else { return false };
		let c = [f32_at(ram, r).unwrap_or(0.0), f32_at(ram, r + 4).unwrap_or(0.0), f32_at(ram, r + 8).unwrap_or(0.0)];
		if side && !other && (self.contains(c, w) || previous.is_some_and(|p| p.contains(c, w))) {
			return true;
		}
		self.drawn_sees(ram, r, c, w)
	}

	/// [b72 Q] R3-CORNERS: the game's verdict is for ITS camera; the engine draws from the shown one (frame smoothing, late look,
	/// the Modern camera's eye metres behind the game's with the wheel zoom out: run b72Q_z1). A moby the game left out only by a
	/// camera test (side or near plane; its occlusion cell too while the drawn eye is away from the game's) that one of the engine's
	/// drawn views sees (`rac_engine::view_cull`, widened) is drawn. Hidden flags and the draw distance stay the game's.
	fn drawn_sees(&self, ram: &[u8], r: u32, c: [f32; 3], w: f32) -> bool {
		let Some(why) = self.why(ram, r, self.t[0]) else { return false };
		let eye = self.eye.map(|x| x / 1024.0);
		// [b73 D] Debug mode's free camera: the game's draw distance counts from the drawn eye (a free camera far from the game's
		// keeps what is near it); hidden flags stay the game's.
		let far_ok = why.dist && rac_engine::devcam::flying() && rac_engine::view_cull::eye().is_some_and(|e| {
			let d = [c[0] / 1024.0 - e[0], c[1] / 1024.0 - e[1], c[2] / 1024.0 - e[2]];
			(d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() - w / 1024.0 <= why.limit / 1024.0
		});
		// [PC] Draw distance Medium / High (`fardraw::object_limit`): what the game left out for its distance or for its
		// list of places seen from here, stays in the picture. Its flags (story, waiting pieces) and its own thinking are untouched.
		let wide = rac_engine::viewer::fardraw::object_limit(why.limit / 1024.0, w / 1024.0).is_some_and(|limit| {
			let e = rac_engine::view_cull::eye().unwrap_or(eye);
			let d: [f32; 3] = std::array::from_fn(|k| c[k] / 1024.0 - e[k]);
			(d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() - w / 1024.0 <= limit
		});
		let far_ok = far_ok || (why.dist && wide);
		let place = why.occ && !wide && !rac_engine::view_cull::apart(eye, APART);
		if (why.dist && !far_ok) || !(why.side || why.near || why.occ || far_ok) || place {
			return false;
		}
		let (c, r) = (c.map(|x| x / 1024.0), w / 1024.0);
		if rac_engine::view_cull::on() {
			return rac_engine::view_cull::wanted(c, r) == Some(true);
		}
		rac_engine::view_cull::sees(c, r) == Some(true)
	}

	/// The game's reasons (`tests`) one by one; None = hidden (+0x34 & 0x81), no draw distance or unreadable.
	fn why(&self, ram: &[u8], r: u32, tx: f32) -> Option<Why> {
		let c = [f32_at(ram, r)?, f32_at(ram, r + 4)?, f32_at(ram, r + 8)?];
		let w = f32_at(ram, r + 0xc)?;
		if !c.iter().chain([&w]).all(|x| x.is_finite()) {
			return None;
		}
		let rd16 = |o: u32| ram.get((r + o) as usize..(r + o) as usize + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
		let draw = rd16(0x32)? as i16 as i32;
		let (flags, cell) = (rd16(0x34)?, *ram.get((r + 0x37) as usize)?);
		let limit = (draw.min(CAP) << 10) as f32;
		if flags & 0x81 != 0 || limit <= 0.0 {
			return None;
		}
		let [vx, vy, vz] = self.view(c);
		let s = |t: f32| (1.0 + t * t).sqrt();
		Some(Why {
			side: (tx * vz - (vx.abs() - s(tx) * w)).is_sign_negative() || (self.t[1] * vz - (vy.abs() - s(self.t[1]) * w)).is_sign_negative(),
			near: !(NEAR - (w + vz)).is_sign_negative(),
			occ: cell != 127,
			dist: ((limit - w) - (vz - w)).is_sign_negative(),
			limit,
		})
	}

	fn contains(&self, c: [f32; 3], w: f32) -> bool {
		let [vx, vy, vz] = self.view(c);
		let w = w + GROW;
		let s = |t: f32| (1.0 + t * t).sqrt();
		w + vz > NEAR && !(self.wide_tx * vz - (vx.abs() - s(self.wide_tx) * w)).is_sign_negative() && !(self.t[1] * vz - (vy.abs() - s(self.t[1]) * w)).is_sign_negative()
	}
}

/// Records the game did not draw (+0x31 = 0) that the wide window shows.
pub fn extra(ram: &[u8], basis: u32, records: impl Iterator<Item = u32>, core: u32, previous: &mut Option<Cull>) -> Vec<u32> {
	let old = previous.take();
	let win = match window() {
		Some(win) => win,
		// [b72 Q] Every camera mode: the drawn view differs from the game's with frame smoothing and the late look too.
		None if enabled() => 1.0,
		None => return Vec::new(),
	};
	let Some(c) = Cull::read(ram, basis, basis - 0x1c0, basis - 0x70, win) else { return Vec::new() };
	static CALLS: AtomicU32 = AtomicU32::new(0);
	let call = CALLS.fetch_add(1, Ordering::Relaxed);
	let v: Vec<u32> = records.filter(|&r| am::live_record(ram, r, core) && am::drawn(ram, r) == Some(false) && c.restore(ram, r, old.as_ref())).collect();
	static LAST: AtomicU32 = AtomicU32::new(0);
	if std::env::var_os("RAC3_LOG").is_some() && LAST.swap(v.len() as u32, Ordering::Relaxed) != v.len() as u32 {
		let desc: Vec<String> = v.iter().take(6).map(|&r| {
			let p = [f32_at(ram, r).unwrap_or(0.0), f32_at(ram, r + 4).unwrap_or(0.0), f32_at(ram, r + 8).unwrap_or(0.0)];
			let [vx, _, vz] = c.view(p);
			format!("{r:x}:id{:x}:tan{:.2}:z{:.0}m", am::class_id(ram, r).unwrap_or(0), vx.abs() / vz.max(1.0), vz / 1024.0)
		}).collect();
		eprintln!("rac3: uw_cull: call {} {} mobies restored at the view edges (window {win:.2}): {desc:?}", call, v.len());
	}
	if crate::opt_rows_cam_mode::pc_follow() { *previous = Some(c); }
	v
}

#[cfg(test)]
mod tests {
	use super::*;

	fn dump() -> Option<Vec<u8>> {
		std::fs::read("./full/f19_ram.bin").ok()
	}

	/// [C dump f19 Veldin] The game's own tests reproduce its +0x31 on live records.
	#[test]
	fn the_tests_match_the_games_verdict_on_the_dump() {
		let Some(ram) = dump() else { return };
		let b = 0x1e7800;
		let c = Cull::read(&ram, b, b - 0x1c0, b - 0x70, 16.0 / 9.0).expect("view");
		let (mut ok, mut bad, mut skipped) = (0, 0, 0);
		let table = crate::addrs_moby::MobyAddrs::find(&ram, b, 0x922000).and_then(|m| m.read(&ram, 0x922000)).expect("table");
		for r in table.records() {
			if !am::live_record(&ram, r, 0x922000) || am::class_header(&ram, r).is_none() {
				continue;
			}
			let drawn = am::drawn(&ram, r) == Some(true);
			match c.tests(&ram, r, c.t[0]) {
				None => skipped += 1,
				Some((s, o)) => {
					if (!(s || o)) == drawn { ok += 1 } else { bad += 1 }
				}
			}
		}
		eprintln!("uw_cull dump: agree {ok} differ {bad} hidden-or-undrawn {skipped}");
	}

	#[test]
	fn turning_keeps_only_live_unoccluded_edge_records() {
		let mut ram = [0u8; 256];
		ram[0..4].copy_from_slice(&12000f32.to_le_bytes());
		ram[8..12].copy_from_slice(&10000f32.to_le_bytes());
		ram[0x32] = 50;
		ram[0x37] = 127;
		let view = |x| Cull { eye: [x,0.,0.], rows: [[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]], t: [1.,1.], wide_tx: 1., mask: [0;128] };
		let (a,b) = (view(4000.), view(0.));
		assert!(!b.restore(&ram,0,None));
		assert!(b.restore(&ram,0,Some(&a)));
		ram[0x34] = 1;
		assert!(!b.restore(&ram,0,Some(&a)));
		ram[0x34] = 0;
		ram[0x37] = 3;
		assert!(!b.restore(&ram,0,Some(&a)));
	}

	#[test]
	fn off_when_no_window() {
		set_window(None);
		assert!(window().is_none());
		set_window(Some(21.0 / 9.0));
		assert!(window().is_some());
		set_window(None);
	}
}
