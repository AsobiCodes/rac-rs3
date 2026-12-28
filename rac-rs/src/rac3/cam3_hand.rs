//! R&C3 follow-camera bridge. Retail owns its own block throughout.
//! Like R&C2, replace only the class-0 output record inside the update.
use crate::modcam_pose::{self as pose, Cam, Config, Gains, Input, Pose, PoseIn, Probe, V3};
use crate::modcam_late::{self as late, Ring};
use rac_formats::physics::{World, qmask};
use rac_engine::camera_cables::CameraTerrain;
use std::sync::Arc;
use ee_oracle::cpu::Cpu;
use ee_oracle::hs_reloc::{Reloc, RelocHand};
use ee_oracle::mem::Mem;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

/// Level 1's class 0 update (0x3ea6e8, 0x2d0 bytes) with the fields that differ between the 34 level copies masked.
const SPEC: &str = "reloc follow_upd entry 0x3ea6e8 len 0x2d0\nmhash 0xe2f2dbb94257b83\nmask 0x24 0x3ffffff\nmask 0x84 0xffff\nmask 0xd4 0xffff\nmask 0x110 0xffff\nmask 0x15c 0xffff\nmask 0x19c 0xffff\nmask 0x1b0 0xffff\nmask 0x1dc 0x3ffffff\nmask 0x1ec 0x3ffffff\nmask 0x1f4 0x3ffffff\nmask 0x1fc 0x3ffffff\nmask 0x204 0x3ffffff\nmask 0x20c 0x3ffffff\nmask 0x230 0x3ffffff\nmask 0x23c 0xffff\nmask 0x244 0xffff\nmask 0x284 0x3ffffff\nmask 0x294 0x3ffffff\nmask 0x2a0 0x3ffffff\n";
/// Instructions the hand adds (the wrapped update counts its own).
const EST: u64 = 60;
/// Record offsets: rows / eye, the block pointer, the class.
const ROWS: [u32; 4] = [0x00, 0x10, 0x20, 0x30];
const BLOCK: u32 = 0x70;
const CLASS: u32 = 0x8c;
const BLOCK_LEN: usize = 0x240;
/// Fields the hand may have been silent and still count as driving (`live`: the right stick stays the PC's).
const RECENT: u64 = 2;
fn reloc() -> &'static Reloc {
	static R: OnceLock<Reloc> = OnceLock::new();
	R.get_or_init(|| Reloc::parse(SPEC).expect("the follow update spec parses"))
}

/// Registers the hand (game.rs boot, before the recompiled table is built). Always: the Smooth / Classic row is live.
pub fn register() {
	static HAND: RelocHand = RelocHand { name: "cam3_follow", reloc, est: EST, f: follow };
	ee_oracle::rec::register_reloc_hand(&HAND);
}

static IN: AtomicBool = AtomicBool::new(false);
struct Guard;
impl Drop for Guard {
	fn drop(&mut self) {
		IN.store(false, Ordering::SeqCst);
	}
}

/// The game thread's field (`begin`) and the field + 1 of the hand's newest Smooth run (0 = never).
static FIELD: AtomicU64 = AtomicU64::new(0);
static LAST: AtomicU64 = AtomicU64::new(0);
/// [b35 CAM4] The field + 1 and the block of the newest follow update (class 0, mode 1) the hand saw, acting or not.
static SEEN: AtomicU64 = AtomicU64::new(0);
static SEEN_BLOCK: AtomicU64 = AtomicU64::new(0);
pub fn field() -> u64 {
	FIELD.load(Ordering::Relaxed)
}
pub fn begin(field: u64) {
	FIELD.store(field, Ordering::Relaxed);
}

/// Whether the hand drove the follow camera in the last `RECENT` fields (Smooth: the right stick is the PC's; Classic: it turned it).
pub fn live(field: u64) -> bool {
	let l = LAST.load(Ordering::Relaxed);
	l != 0 && field.wrapping_sub(l - 1) <= RECENT
}

/// [b35 CAM4] The follow block when retail's follow update ran in the last `RECENT` fields (Classic's mouse gate: retail's own camera
/// is the follow camera, whatever the picture's distance; the build 20 gate shut while the hero ran and the mouse did nothing).
pub fn seen_block(field: u64) -> Option<usize> {
	let l = SEEN.load(Ordering::Relaxed);
	(l != 0 && field.wrapping_sub(l - 1) <= RECENT).then(|| SEEN_BLOCK.load(Ordering::Relaxed) as usize)
}

// Share the native level collision, including replacements when a chunk changes.
static TERRAIN: Mutex<(usize, Option<Arc<CameraTerrain>>)> = Mutex::new((usize::MAX, None));

pub fn terrain(level: usize, world: Option<Arc<World>>) {
	let camera = world.map(|w| Arc::new(CameraTerrain::new(w)));
	*TERRAIN.lock().unwrap() = (level, camera);
}

pub fn terrain_for(level:usize)->Option<Arc<World>>{
	let t=TERRAIN.lock().ok()?;
	if t.0!=level{return None}
	t.1.as_ref().map(|c|c.world.clone())
}

struct Walls(Option<Arc<CameraTerrain>>);
impl Probe for Walls {
	fn seg(&mut self, a: V3, b: V3) -> Option<V3> {
		self.0.as_ref()?.line(a, b, qmask::TWO_SIDED).map(|h| h.p)
	}
}

#[derive(Default)]
struct Follow {
	drop_pivot: rac_engine::camera_drop::SurfacePivot,
	level: rac_engine::modcam_level::Level,
	cam: Option<Cam>,
	key: Option<(u32, u32, u32)>,
	last: Option<(u64, V3)>,
	ring: Ring,
	turns: late::Turns,
	preview: Option<u64>,
	pad: Option<(u64, Input, [u8; 2])>,
	mobys: crate::cam_mobys::Kept,
}

static STATE: Mutex<Option<Follow>> = Mutex::new(None);

pub fn drop_hold() {
	*STATE.lock().unwrap() = None;
}

pub fn queue(field: u64, look: [i16; 2], stick: [u8; 2], strafe: bool, preview: bool) {
	let mut state = STATE.lock().unwrap();
	let st = state.get_or_insert_with(Follow::default);
	st.preview = preview.then_some(field);
	st.ring.push(field as u32, look);
	st.pad = Some((field, Input { look, strafe, ..Input::default() }, stick));
}

pub fn wheel(field: u64, steps: i32) {
	if let Some((n, input, _)) = STATE.lock().unwrap().as_mut().and_then(|s| s.pad.as_mut()) {
		if *n == field { input.zoom = steps.clamp(-127, 127) as i8; }
	}
}

pub fn preview(v: crate::addrs::View, label: u64, alpha: f32) -> Option<crate::addrs::View> {
	let ring = {
		let guard = STATE.lock().ok()?;
		let st = guard.as_ref()?;
		if st.preview != Some(FIELD.load(Ordering::Relaxed)) { return None; }
		st.ring
	};
	let (x, y) = crate::mouse_look::pending();
	// R3 RAM label n contains the pose of pad field n-1, just like R2.
	late::late_of(&ring, [x, y], v, label, alpha)
}

fn follow_pose(m: &Mem, rec: u32) -> Pose {
	Pose { eye: rd3(m, rec + 0x30), rows: [0, 0x10, 0x20].map(|i| rd3(m, rec + i)) }
}

// The first class-0 call replaces the picture stored in the save with
// the game's older, unturned camera. Keep the saved orbit as the seed if
// it is already looking at this subject. A cut or a stale block is ignored.
fn saved_orbit(m: &Mem, rec: u32, b: usize) -> Option<Pose> {
	std::env::var_os("RAC3_STATE").filter(|p| !p.is_empty())?;
	let p = follow_pose(m, rec);
	let hero = crate::mouse_turn::vec3(&m.ram, b + 0x60)?;
	let up = rd3(m, 0x1a_4c00);
	if up[2] < 0.95 || p.rows.iter().flatten().any(|a| !a.is_finite()) { return None; }
	let axis = p.rows[0];
	let delta = pose::sub(pose::add3(hero, [0., 0., pose::PIVOT]), p.eye);
	let distance = pose::len3(delta);
	if !(1.5..=14.5).contains(&distance) || !(0.98..=1.02).contains(&pose::len3(axis)) { return None; }
	(pose::dot3(axis, delta) > 0.967 * distance).then_some(p)
}

impl Follow {
	fn update(&mut self, c: &mut Cpu, entry: u32, rec: u32, b: usize, field: u64, saved: Option<Pose>) -> Option<()> {
		let level = c.mem.rd32(crate::addrs::CUR_LEVEL);
		let m = &c.mem;
		let key = (level, entry, rec);
		// Follow block +0x60 is the hero's place for the game's own camera: its height stands still while he jumps.
		let held = crate::mouse_turn::vec3(&m.ram, b + 0x60)?;
		let hero = if rac_engine::devtune::f32("cam_feet", 1.) > 0.5 { real_feet(held, rd3(m, FEET), rd3(m, 0x1a_4ec0)) } else { held };
		let retail = saved.unwrap_or_else(|| follow_pose(m, rec));
		if !retail.rows.iter().chain([&retail.eye, &hero]).flatten().all(|v| v.is_finite()) { return None; }
		if self.key != Some(key) {
			self.cam = None;
			self.last = None;
			self.level.cut();
			self.key = Some(key);
			self.ring = Ring::new();
			self.turns = late::Turns::new();
			eprintln!("rac3: PC follow level {level} record {rec:#x}");
		}
		// The game had another camera meanwhile and the hero is somewhere else (a film, a ride): start where its own follow camera
		// stands now. After a pause or a vendor he stands where he was: the player's own direction stays.
		if self.last.is_some_and(|(n, h)| field > n + RECENT && pose::len3(pose::sub(hero, h)) > 0.5) {
			if let Some(cam) = &mut self.cam {
				cam.end();
			}
			self.last = None;
			self.level.cut();
		}
		let (input, stick) = match self.pad.take() {
			Some((n, i, s)) if n == field => (i, s),
			_ => (Input::default(), [128; 2]),
		};
		let (normal, gravity) = (rd3(m, 0x1a_4c00), rd3(m, 0x1a_4ec0));
		let body = local_up(normal, gravity);
		// Under water (hero state 0x33) and in rides the body leans while gravity stays straight down: the horizon stays level.
		let steady = rac_engine::devtune::f32("cam_level", 1.) > 0.5;
		let up = if steady { self.level.up((gravity != [0., 0., -1.]).then_some(body)) } else { body };
		// Above the held height he is in a jump, at its slow top too.
		let airborne = hero[2] - held[2] > 0.1 || self.last.is_some_and(|(n,h)| field == n+1 && vertical_step(hero,h,up).abs() > 0.12);
		let cam = self.cam.get_or_insert_with(|| Cam::new(Config::new(rac_engine::field::field_dt(), 7.0)));
		cam.set_cold(self.last.is_none());
		cam.set_aim_on_walls(true);
		cam.set_shoulder(crate::aim_rows::shoulder(&crate::options::get()));
		let gains = Gains::new(crate::pc_mouse::gain(), crate::pc_mouse::cam_gain(), false, false)
			.with_mouse_signs((crate::pc_mouse::x_sign(), crate::pc_mouse::y_sign()));
		let rstick = pose::camera_sticks(stick, [0; 2], false, false);
		let n = field as u32;
		let mut pin = PoseIn { field: n, hero, airborne, input, rstick, gains, smooth: crate::opt_rows_cam_mode::springs(), retail, retail_drives: false, up };
		let ground = {
			let t = TERRAIN.lock().unwrap();
			if t.0 == level as usize { t.1.clone() } else { None }
		};
		let mut walls = Walls(ground.clone());
		// PAL type 11 is the contact plane above sinking hazards.
		// Keep the aim hook on the actual player coordinates.
		pin.hero = self.drop_pivot.follow(self.last, field, hero, up == [0., 0., 1.], 11, |a, b| {
		    walls.0.as_ref()?.line(a, b, qmask::TWO_SIDED)
		});
		if steady { pin.hero = self.level.feet(pin.hero, body, up); }
		let clock = crate::smooth_cam::log_on().then(std::time::Instant::now);
		let out = cam.step(&pin, &mut crate::cam_mobys::Walls::new(c, &mut self.mobys, level, ground.clone()))?;
		let m = &mut c.mem;
		pin.hero = hero;
		self.last = Some((field, hero));
		crate::aim3::view(&m.ram, level, out, &pin, cam.aiming(), &mut walls);
		for (a, v) in ROWS.into_iter().zip(out.rows.into_iter().chain([out.eye])) {
			wr3(m, rec + a, v);
		}
		let mut d = late::drive_of(n, true, cam.live(), cam.blending(), true, cam.len(), cam.pitch(), &pin.gains, pose::PITCH);
		// The late screen-space yaw and wall planes assume a horizontal floor.
		d.on &= up == [0.,0.,1.];
		if let Some(at) = cam.boom_at().filter(|_| d.on) {
			// A flick can swing the eye through a pillar between the two
			// side planes. Probe intermediate directions on the turning side.
			let turn = late::turn_since(self.turns.see(n, at.1), n, at.1, input.look[0] != 0);
			let mut all = crate::cam_mobys::Walls::new(c, &mut self.mobys, level, ground.clone());
			let (planes, reach) = late::tests_in(&mut |a, b| all.seg(a, b), at, cam.trace()[1], pin.smooth, late::want_of(turn), pose::PITCH);
			d.walls = planes;
			d.frame = late::WallFrame { piv: Some(at.0), smooth: pin.smooth, skipped: false, reach };
		}
		let (yaw, pitch) = pose::angles(&out.rows);
		self.ring.publish(d, Some([yaw,pitch]), cam.seeded() == Some(n));
		if crate::smooth_cam::log_on() || rac_engine::devtune::f32("cam_log", 0.) > 0.5 {
			eprintln!("cam3: field {field} yaw {:.3} pitch {:.3} held {:.3} len {:.2} zoom {} walls {} hero {:.2?} eye {:.2?} retail {:.2?} up {up:.3?} body {body:.3?} side z {:.3} us {}", yaw.to_degrees(), pitch.to_degrees(), cam.pitch().to_degrees(), cam.len(), input.zoom, walls.0.is_some(), hero, out.eye, retail.eye, out.rows[1][2], clock.map_or(0, |t| t.elapsed().as_micros()));
		}
		Some(())
	}
}

/// The hero's feet (boot program data, the same word on every level).
const FEET: u32 = 0x1a_4c60;

/// The follow block's place with the height of his real feet. The block keeps the height of the take-off through a jump and leaps
/// when he comes over higher ground: he left the picture at the top and the camera started inside the ledge. Another subject (a
/// ride, a film) and a surface that turns gravity keep the block's own place. The engine's
/// own rule of a jump (`modcam_pose` `follow`) then works as in R&C1 / R&C2, whose feet it always had.
fn real_feet(held: V3, feet: V3, gravity: V3) -> V3 {
	let his = gravity == [0., 0., -1.] && (feet[0] - held[0]).hypot(feet[1] - held[1]) < 1.5 && (feet[2] - held[2]).abs() < 8.0;
	if his { [held[0], held[1], feet[2]] } else { held }
}

#[test]
fn a_jump_moves_the_camera_and_another_subject_does_not() {
	let (held, down) = ([384., 158., 79.], [0., 0., -1.]);
	assert_eq!(real_feet(held, [384.1, 158., 82.], down), [384., 158., 82.]);
	assert_eq!(real_feet(held, [390., 158., 82.], down), held);
	assert_eq!(real_feet(held, [384., 158., 82.], [1., 0., 0.]), held);
	assert_eq!(real_feet(held, [f32::NAN; 3], down), held);
}

// PAL quick 71 has an inverted follow focus, two metres along the smoothed
// hero normal at 1a4c00. Gravity at 1a4ec0 is opposite and turns first.
fn local_up(normal: V3, gravity: V3) -> V3 {
	let unit = |v: V3| (0.8..1.2).contains(&v.iter().map(|n| n*n).sum::<f32>());
	// PAL's smoothed up wobbles by ~0.001 even on level ground (q85).
	// Keep the exact flat frame while gravity is vertical and the normal
	// agrees. A magnetic transition uses the real local frame immediately.
	if !unit(normal) || !unit(gravity) || (gravity == [0.,0.,-1.] && normal[2] > 0.99
		&& normal[0].abs() < 0.005 && normal[1].abs() < 0.005) {
		return [0.,0.,1.];
	}
	crate::modcam_frame::clean_up(normal)
}

fn vertical_step(p: V3, last: V3, up: V3) -> f32 {
	(0..3).map(|i| (p[i]-last[i])*up[i]).sum()
}

#[test]
fn magnetic_walk_rotates_the_jump_axis() {
	let wall = local_up([1.,0.,0.],[-1.,0.,0.]);
	assert_eq!(vertical_step([0.,0.,1.],[0.;3],wall),0.);
	assert_eq!(vertical_step([1.,0.,0.],[0.;3],wall),1.);
	assert!(local_up([-0.0345,0.01428,-0.9993],[0.03446,-0.01427,0.9993])[2] < -0.99);
	assert_eq!(local_up([f32::NAN;3],[0.;3]),[0.,0.,1.]);
}

pub fn rd3(m: &Mem, a: u32) -> [f32; 3] {
	[0usize, 1, 2].map(|k| {
		let i = a as usize + 4 * k;
		m.ram.get(i..i + 4).map_or(f32::NAN, |b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
	})
}

fn wr3(m: &mut Mem, a: u32, v: [f32; 3]) {
	for (k, x) in v.iter().enumerate() {
		m.wr32(a + 4 * k as u32, x.to_bits());
	}
}

fn follow(c: &mut Cpu) -> bool {
	if IN.swap(true, Ordering::SeqCst) {
		return false;
	}
	let _g = Guard;
	let smooth = crate::camera_mode::pc_orbit(&c.mem.ram);
	if !smooth {
		drop_hold();
	}
	let (entry, rec) = (c.pc, c.g(4) as u32 & 0x01ff_ffff);
	let ram_len = c.mem.ram.len();
	if rec == 0 || rec as usize + 0xa0 > ram_len || c.mem.rd16(rec + CLASS) != 0 || !crate::camera_mode::follow(&c.mem.ram) {
		return false;
	}
	let b = (c.mem.rd32(rec + BLOCK) & 0x01ff_ffff) as usize;
	if b == 0 || b + BLOCK_LEN > ram_len {
		return false;
	}
	let field = FIELD.load(Ordering::Relaxed);
	SEEN_BLOCK.store(b as u64, Ordering::Relaxed);
	SEEN.store(field.wrapping_add(1), Ordering::Relaxed);
	if !smooth {
		// [b35 CAM4] Classic: retail's own camera; the mouse turn and the wheel zoom go on the block here, before retail's code runs.
		let turned = crate::cam4_classic::before(&mut c.mem, b, field);
		let zoomed = crate::c4_zoom::apply(&mut c.mem, b);
		if !(turned || zoomed || rac_engine::devcam::flying() || crate::director::console_only()) {
			return false;
		}
		c.call(entry);
		from_the_air(&mut c.mem, rec);
		LAST.store(field.wrapping_add(1), Ordering::Relaxed);
		return true;
	}
	// Never step the springs or spend an input twice for a second camera.
	if STATE.lock().unwrap().as_ref().is_some_and(|s| s.last.is_some_and(|(n,_)| n == field)) {
		if !rac_engine::devcam::flying() {
			return false;
		}
		c.call(entry);
		from_the_air(&mut c.mem, rec); // the field held_field.rs runs unseen
		return true;
	}
	let saved = if rac_engine::serve::first(field) == 0 { saved_orbit(&c.mem, rec, b) } else { None };
	c.call(entry);
	let mut st = STATE.lock().unwrap();
	if st.get_or_insert_with(Follow::default).update(c, entry, rec, b, field, saved).is_some() {
		LAST.store(field.wrapping_add(1), Ordering::Relaxed);
	}
	from_the_air(&mut c.mem, rec);
	true
}

/// The free camera flies with the PS2 picture beside or alone: the game draws from there (director.rs `hand`).
fn from_the_air(m: &mut Mem, rec: u32) {
	let own = follow_pose(m, rec);
	if let Some((rows, eye)) = crate::director::hand(own.eye, own.rows, crate::ps2_view::on()) {
		for (a, v) in ROWS.into_iter().zip(rows.into_iter().chain([eye])) {
			wr3(m, rec + a, v);
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn strafe_pitch_on_the_road_and_inverted_walkway() {
		let road = [0.00020938473,0.0002193113,1.0];
		assert_eq!(local_up(road, [0.,0.,-1.]), [0.,0.,1.]);
		for (normal,gravity) in [(road,[0.,0.,-1.]), ([-0.034499,0.014278,-0.999303],[0.03446,-0.01427,0.9993])] {
			let mut c = Cpu::new(Mem::new());
			let mut st = Follow::default();
			let rec = 0x1e1aa0;
			wr3(&mut c.mem, 0x1a_4c00, normal);
			wr3(&mut c.mem, 0x1a_4ec0, gravity);
			let mut high = 0.;
			for field in 0..125 {
				for (a,row) in ROWS.into_iter().zip(pose::rows(0.,0.).into_iter().chain([[-7.,0.,1.6]])) {
					wr3(&mut c.mem, rec+a, row);
				}
				let strafe = field < 124;
				let look = if field < 54 { [0,-7] } else { [0,10] };
				st.pad = Some((field, Input {look,strafe,..Default::default()},[128;2]));
				st.update(&mut c, 1, rec, 0x1e3dd0, field).unwrap();
				let cam = st.cam.as_ref().unwrap();
				assert_eq!(cam.aiming(), strafe);
				let forward = rd3(&c.mem, rec);
				let elevation = pose::dot3(forward,local_up(normal,gravity));
				if field == 53 { high = elevation; }
				if field == 122 { assert!(high > 0.1 && elevation < -0.1, "{high} {elevation}"); }
			}
		}
	}

	#[test]
	fn zoom_out_and_back_never_owns_pitch() {
		let mut c = Cpu::new(Mem::new());
		let mut st = Follow::default();
		let (rec,b) = (0x1e1aa0,0x1e3dd0);
		let mut pitch = 0.0;
		for field in 0..330 {
			// Even a retail camera pointing straight down must not pin Smooth.
			let rows = pose::rows(0.0, if field == 0 { 0.1 } else { 1.56 });
			for (a, row) in ROWS.into_iter().zip(rows.into_iter().chain([[-7.,0.,1.6]])) {
				wr3(&mut c.mem, rec+a, row);
			}
			let zoom = match field { 10..=34 => -1, 125..=150 => 1, _ => 0 };
			let look = match field { 40..=59 => [0,40], 81..=110 => [0,-15], _ => [0,0] };
			st.pad = Some((field, Input { look, zoom, ..Default::default() }, [128;2]));
			st.update(&mut c, 1, rec, b, field).unwrap();
			let cam = st.cam.as_ref().unwrap();
			if field == 80 { pitch = cam.pitch(); assert!(cam.len() > 10.0); }
			if field == 81 { assert!(cam.pitch() < pitch); }
			if field == 115 { assert!(cam.pitch() < 0.1); }
			// Let the 0.6s zoom spring settle after the last notch.
			if field == 179 { assert!(cam.len() < 7.0); }
			if field == 329 { assert!((cam.len() - pose::ZOOM.0).abs() < 0.2); }
		}
	}
}
