//! [PC] [b73 D] Debug mode's free camera and tools, game-neutral (ENGINE FIRST). R&C1's devtools (rac1/retail/devtools.rs) at R&C1's
//! feel for every game: free flight (WASD / Space / C, mouse / arrows / IJKL look, Shift fast, wheel or [ ] speed, a gamepad's
//! sticks, R1 / L1 up / down, R2 fast, L2 slow, L3 + R3 on / off, Start freeze, Select step, Triangle reset), the freeze and one-field
//! step, the planet list (warp), the readout (level, field, hero, free camera) and the notice when Debug mode goes On.
//! A pack hands in: its Debug mode switch (`follow`, every redraw), its keys (`Bind` table), the drawn camera as a `Pose` (eye in
//! metres, world z up), the facts of the readout and its planet names; it applies what comes out: the view it draws (`view`), a
//! warp (`take_warp`), the held field loop (`wait`), a neutral pad for the game while `flying`.
//! The game is never written: the free camera only replaces the view the engine draws. Nothing runs until a pack calls
//! `follow(true)`: R&C1 / R&C2 keep their own copies (rac1 devtools.rs, rac2 debug_route.rs) until they move here.
//! Test hook for hidden runs (no input): `Feed` (the pack names the variable, R&C3 `RAC3_FREECAM`), see `Feed::parse`.
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use winit::keyboard::KeyCode as K;

/// Speeds: metres per second at speed step 0, the fast / slow factors, the step per wheel notch, its limits (R&C1's values).
pub const BASE_SPEED: f32 = 12.0;
pub const FAST: f32 = 4.0;
pub const SLOW: f32 = 0.25;
pub const WHEEL_STEP: f32 = 1.25;
pub const SPEED_MIN: i32 = -12;
pub const SPEED_MAX: i32 = 16;
/// Look: radians per mouse count (a pack may pass its own), per second for the keys and a full right stick.
pub const MOUSE_RATE: f32 = 0.0025;
pub const KEY_TURN: f32 = 1.8;
pub const STICK_TURN: f32 = 2.6;
pub const STICK_DEAD: i32 = 0x18;
pub const PITCH_MAX: f32 = 1.55;
/// How long an event stays up, and the notice of a fresh Debug mode On.
pub const NOTE_FOR: Duration = Duration::from_secs(4);
pub const NOTICE_FOR: Duration = Duration::from_secs(15);

/// PS2 pad bits (pressed = 1).
pub const PAD_L2: u16 = 0x1;
pub const PAD_R2: u16 = 0x2;
pub const PAD_L1: u16 = 0x4;
pub const PAD_R1: u16 = 0x8;
pub const PAD_TRI: u16 = 0x10;
pub const PAD_SELECT: u16 = 0x100;
pub const PAD_L3: u16 = 0x200;
pub const PAD_R3: u16 = 0x400;
pub const PAD_START: u16 = 0x800;

/// A free camera pose: eye (metres), yaw (0 = +x, towards +y), pitch (+ = up), world z up. `hand` = the game's right vector sign.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
	pub eye: [f32; 3],
	pub yaw: f32,
	pub pitch: f32,
	pub hand: f32,
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
	a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

impl Pose {
	/// From a drawn view: eye and its right / forward vectors (world; need not be unit).
	pub fn from_axes(eye: [f32; 3], right: [f32; 3], fwd: [f32; 3]) -> Pose {
		let l = dot(fwd, fwd).sqrt().max(1e-9);
		let f = fwd.map(|x| x / l);
		let yaw = f[1].atan2(f[0]);
		let pitch = f[2].clamp(-1.0, 1.0).asin().clamp(-PITCH_MAX, PITCH_MAX);
		let hand = if dot(right, [yaw.sin(), -yaw.cos(), 0.0]) < 0.0 { -1.0 } else { 1.0 };
		Pose { eye, yaw, pitch, hand }
	}

	/// Right, down, forward (unit, world). No roll: right stays level.
	pub fn axes(&self) -> [[f32; 3]; 3] {
		let (sy, cy) = self.yaw.sin_cos();
		let (sp, cp) = self.pitch.sin_cos();
		[[sy * self.hand, -cy * self.hand, 0.0], [sp * cy, sp * sy, -cp], [cy * cp, sy * cp, sp]]
	}
}

/// A gamepad as the free camera reads it: PS2 buttons and sticks [rx, ry, lx, ly] (0x80 = centre, y grows downward).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pad {
	pub buttons: u16,
	pub sticks: [u8; 4],
}

impl Pad {
	pub const IDLE: Pad = Pad { buttons: 0, sticks: [0x80; 4] };
}

pub fn stick(v: u8) -> f32 {
	let d = v as i32 - 0x80;
	if d.abs() <= STICK_DEAD { 0.0 } else { (d - d.signum() * STICK_DEAD) as f32 / (127 - STICK_DEAD) as f32 }
}

/// One redraw of free flight (R&C1's `step`): keys / mouse counts / pad -> pose. Forward follows the pitch, up / down is world z.
/// `rate` = radians per mouse count [x, y].
pub fn step(p: &mut Pose, dt: f32, held: &impl Fn(K) -> bool, mouse: (f32, f32), rate: [f32; 2], pad: Pad, speed: i32) {
	let key = |k| held(k) as i32 as f32;
	let any = |a: K, b: K| (key(a) + key(b)).min(1.0);
	let dt = dt.clamp(0.0, 0.1);
	let ps = pad.sticks;
	let turn_x = any(K::ArrowRight, K::KeyL) - any(K::ArrowLeft, K::KeyJ);
	let turn_y = any(K::ArrowDown, K::KeyK) - any(K::ArrowUp, K::KeyI);
	p.yaw -= mouse.0 * rate[0] + turn_x * KEY_TURN * dt + stick(ps[0]) * STICK_TURN * dt;
	p.pitch -= mouse.1 * rate[1] + turn_y * KEY_TURN * dt + stick(ps[1]) * STICK_TURN * dt;
	p.pitch = p.pitch.clamp(-PITCH_MAX, PITCH_MAX);
	p.yaw = p.yaw.rem_euclid(std::f32::consts::TAU);
	let pb = pad.buttons;
	let fwd_in = (any(K::KeyW, K::Numpad8) - any(K::KeyS, K::Numpad2) - stick(ps[3])).clamp(-1.0, 1.0);
	let side_in = (any(K::KeyD, K::Numpad6) - any(K::KeyA, K::Numpad4) + stick(ps[2])).clamp(-1.0, 1.0);
	let up_in = (any(K::Space, K::Numpad9) - any(K::KeyC, K::Numpad3) + (pb & PAD_R1 != 0) as i32 as f32 - (pb & PAD_L1 != 0) as i32 as f32).clamp(-1.0, 1.0);
	let mut v = BASE_SPEED * WHEEL_STEP.powi(speed);
	if held(K::ShiftLeft) || held(K::ShiftRight) || pb & PAD_R2 != 0 {
		v *= FAST;
	}
	if pb & PAD_L2 != 0 {
		v *= SLOW;
	}
	let [r, _, f] = Pose { hand: 1.0, ..*p }.axes();
	for i in 0..3 {
		p.eye[i] += (f[i] * fwd_in + r[i] * side_in) * v * dt;
	}
	p.eye[2] += up_in * v * dt;
}

/// What a key does. `Fly` = free camera on / off, `List` = the planet list, `Freeze` / `Step` = the field loop, `Reset` = back to
/// the game's camera pose, `Faster` / `Slower` = speed step, `Exit` = free camera off (only while flying).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
	Fly,
	List,
	Freeze,
	Step,
	Reset,
	Faster,
	Slower,
	Exit,
}

/// One key of a pack's table: `shift` = only with Shift held, `flying` = only while the free camera is on (else the key passes).
#[derive(Clone, Copy, Debug)]
pub struct Bind {
	pub key: K,
	pub shift: bool,
	pub flying: bool,
	pub act: Act,
}

const fn b(key: K, shift: bool, flying: bool, act: Act) -> Bind {
	Bind { key, shift, flying, act }
}

/// R&C1's keys (devtools.rs: F1 list, F2 free camera, P freeze, . step, R reset while flying).
pub const RAC1_BINDS: &[Bind] = &[
	b(K::F1, false, false, Act::List),
	b(K::F2, false, false, Act::Fly),
	b(K::KeyP, false, true, Act::Freeze),
	b(K::Period, false, true, Act::Step),
	b(K::NumpadDecimal, false, true, Act::Step),
	b(K::KeyR, false, true, Act::Reset),
];

struct St {
	/// Debug mode as last followed (None = not yet seen: the first On shows no notice).
	seen: Option<bool>,
	pose: Option<Pose>,
	reset: bool,
	speed: i32,
	mouse: (f32, f32),
	pad_prev: u16,
	pad_mask: u16,
	note: Option<(String, Instant)>,
	notice: Option<Instant>,
	pick: Option<usize>,
	warp: Option<usize>,
	/// The feed placed the camera (hidden runs: nothing is drawn over the picture) and the field of the entry in force.
	scripted: bool,
	/// One-shot manual view, with no tool readout covering the scenery.
	pilot: bool,
	fed: Option<u64>,
}

static ST: Mutex<St> = Mutex::new(St { seen: None, pose: None, reset: false, speed: 0, mouse: (0.0, 0.0), pad_prev: 0, pad_mask: 0, note: None, notice: None, pick: None, warp: None, scripted: false, pilot: false, fed: None });
static ON: AtomicBool = AtomicBool::new(false);
static FLY: AtomicBool = AtomicBool::new(false);
static FROZEN: AtomicBool = AtomicBool::new(false);
static STEPS: AtomicU32 = AtomicU32::new(0);

fn st() -> std::sync::MutexGuard<'static, St> {
	ST.lock().unwrap_or_else(|e| e.into_inner())
}

/// Debug mode is on (as the pack last said).
pub fn on() -> bool {
	ON.load(Relaxed)
}

/// The test server's next order (serve.rs): the feed counts from its start again, the tools are away.
pub fn forget() {
	let mut s = st();
	put_away(&mut s);
	s.fed = None;
}

/// The free camera is on: the pack gives the game a neutral pad and captures the cursor.
pub fn flying() -> bool {
	on() && FLY.load(Relaxed)
}

/// The field loop is held.
pub fn frozen() -> bool {
	on() && FROZEN.load(Relaxed)
}

/// The free camera was placed by the test feed (the pack lets it fly in a hidden window; nothing is drawn over the picture).
pub fn scripted() -> bool {
	flying() && st().scripted
}

/// A line for the readout / title for `NOTE_FOR` (also logged).
pub fn note(s: &str) {
	eprintln!("devcam: {s}");
	st().note = Some((s.to_string(), Instant::now()));
}

/// Every redraw: the pack's Debug mode switch. Off puts every tool away (free camera, freeze, list); a later On (not the first one
/// seen, which is the options file) puts the notice up.
pub fn follow(debug: bool) {
	let mut s = st();
	let was = s.seen.replace(debug);
	ON.store(debug, Relaxed);
	if was == Some(debug) {
		return;
	}
	if debug {
		if was.is_some() {
			s.notice = Some(Instant::now());
		}
	} else {
		put_away(&mut s);
	}
}

fn put_away(s: &mut St) {
	s.pilot = false;
	(s.pose, s.reset, s.pick, s.warp, s.notice, s.scripted, s.pad_mask) = (None, false, None, None, None, false, 0);
	FLY.store(false, Relaxed);
	FROZEN.store(false, Relaxed);
	STEPS.store(0, Relaxed);
}

fn set_fly_in(s: &mut St, fly: bool) {
	if fly == FLY.load(Relaxed) {
		return;
	}
	FLY.store(fly, Relaxed);
	s.pilot = false;
	(s.pose, s.mouse, s.scripted) = (None, (0.0, 0.0), false);
	if !fly {
		FROZEN.store(false, Relaxed);
		STEPS.store(0, Relaxed);
	}
	let t = if fly { "FREE CAMERA ON" } else { "FREE CAMERA OFF" };
	eprintln!("devcam: {t}");
	s.note = Some((t.into(), Instant::now()));
}

/// Free camera on / off (the pose starts at the drawn camera at the next `view`).
pub fn set_fly(fly: bool) {
	if on() {
		set_fly_in(&mut st(), fly);
	}
}

pub fn toggle_fly() {
	set_fly(!FLY.load(Relaxed));
}

/// Freeze / run the field loop.
pub fn toggle_freeze() {
	if !on() {
		return;
	}
	let f = !FROZEN.fetch_xor(true, Relaxed);
	STEPS.store(0, Relaxed);
	note(if f { "GAME FROZEN" } else { "GAME RUNNING" });
}

/// One field more while frozen.
pub fn step_field() {
	if frozen() {
		STEPS.fetch_add(1, Relaxed);
	}
}

/// Game thread, before a field: true = hold (frozen and no step asked). A step is used up here.
pub fn wait() -> bool {
	if !frozen() {
		return false;
	}
	STEPS.try_update(Relaxed, Relaxed, |n| n.checked_sub(1)).is_err()
}

/// The free camera goes back to the drawn (game) camera at the next `view`.
pub fn reset() {
	st().reset = true;
}

pub fn speed_by(n: i32) {
	let mut s = st();
	s.speed = (s.speed + n).clamp(SPEED_MIN, SPEED_MAX);
	let t = format!("FREE CAMERA SPEED {:.1} M/S", BASE_SPEED * WHEEL_STEP.powi(s.speed));
	s.note = Some((t, Instant::now()));
}

/// Raw mouse motion: true = the free camera took it (the game camera must not turn).
pub fn mouse(dx: f32, dy: f32) -> bool {
	if !flying() || !(dx.is_finite() && dy.is_finite()) {
		return false;
	}
	let mut s = st();
	s.mouse.0 += dx;
	s.mouse.1 += dy;
	true
}

/// Wheel notches: true = taken (speed step).
pub fn wheel(lines: f32) -> bool {
	if !flying() || !lines.is_finite() || lines == 0.0 {
		return false;
	}
	speed_by(lines.signum() as i32);
	true
}

/// The gamepad, once per redraw: L3 + R3 toggles the free camera (when `can_fly`), Start freezes, Select steps, Triangle resets
/// while flying. Returns the buttons the game must not see (all while flying, else the chord until released).
pub fn pad(buttons: u16, can_fly: bool) -> u16 {
	if !on() {
		return 0;
	}
	let mut s = st();
	let edge = buttons & !s.pad_prev;
	s.pad_prev = buttons;
	s.pad_mask &= buttons;
	let chord = PAD_L3 | PAD_R3;
	if buttons & chord == chord && edge & chord != 0 && (can_fly || FLY.load(Relaxed)) {
		let fly = !FLY.load(Relaxed);
		set_fly_in(&mut s, fly);
		s.pad_mask = buttons;
	} else if FLY.load(Relaxed) {
		drop(s);
		if edge & PAD_START != 0 {
			toggle_freeze();
		}
		if edge & PAD_SELECT != 0 {
			step_field();
		}
		if edge & PAD_TRI != 0 {
			reset();
		}
		return 0xffff;
	}
	if FLY.load(Relaxed) { 0xffff } else { s.pad_mask }
}

/// A key press through the pack's table. True = taken (the caller drops it). `can_fly` = the free camera may start now (a world is
/// drawn, no menu); `here` / `rows` = the list's current row and length. While the list is open it takes every press.
pub fn key(binds: &[Bind], k: K, shift: bool, repeat: bool, can_fly: bool, here: usize, rows: usize) -> bool {
	if !on() {
		return false;
	}
	if list_open() {
		return list_key(k, repeat, rows);
	}
	let fly = FLY.load(Relaxed);
	let Some(bd) = binds.iter().find(|bd| bd.key == k && (!bd.shift || shift) && (!bd.flying || fly)) else { return false };
	match bd.act {
		Act::Fly if !fly && !can_fly => return false,
		Act::Step if !frozen() => return false,
		Act::Exit if !fly => return false,
		Act::List if rows == 0 => return false,
		_ => {}
	}
	if repeat {
		return true;
	}
	match bd.act {
		Act::Fly => toggle_fly(),
		Act::Exit => set_fly(false),
		Act::List => st().pick = Some(here.min(rows - 1)),
		Act::Freeze => toggle_freeze(),
		Act::Step => step_field(),
		Act::Reset => reset(),
		Act::Faster => speed_by(1),
		Act::Slower => speed_by(-1),
	}
	true
}

/// The planet list is open (it takes every key press; a pack's modern page steps aside).
pub fn list_open() -> bool {
	on() && st().pick.is_some()
}

/// The list's row under the cursor.
pub fn list_row() -> Option<usize> {
	if on() { st().pick } else { None }
}

fn list_key(k: K, repeat: bool, n: usize) -> bool {
	let mut s = st();
	let Some(row) = s.pick else { return false };
	let n = n.max(1);
	match k {
		K::ArrowUp | K::KeyW => s.pick = Some((row + n - 1) % n),
		K::ArrowDown | K::KeyS => s.pick = Some((row + 1) % n),
		K::PageUp => s.pick = Some(row.saturating_sub(5)),
		K::PageDown => s.pick = Some((row + 5).min(n - 1)),
		K::Home => s.pick = Some(0),
		K::End => s.pick = Some(n - 1),
		K::Enter | K::NumpadEnter | K::Space if !repeat => {
			s.pick = None;
			s.warp = Some(row);
		}
		K::Escape | K::Backspace | K::F1 if !repeat => s.pick = None,
		_ => {}
	}
	true
}

/// Opens the list at `row` (test feeds).
pub fn open_list(row: usize) {
	if on() {
		st().pick = Some(row);
	}
}

/// The row picked in the list, once (the pack asks the game for that level and notes the result).
pub fn take_warp() -> Option<usize> {
	if on() { st().warp.take() } else { None }
}

/// A warp asked by row (test feeds; the pack's own keys).
pub fn ask_warp(row: usize) {
	if on() {
		st().warp = Some(row);
	}
}

/// Every redraw, after the drawn (game) camera is final: steps the free camera and returns the view to draw instead, None while
/// it is off or there is no drawn camera. `rate` = radians per mouse count.
pub fn view(drawn: Option<Pose>, dt: f32, held: &impl Fn(K) -> bool, pad: Pad, rate: [f32; 2]) -> Option<Pose> {
	if !flying() {
		return None;
	}
	let drawn = drawn?;
	let mut s = st();
	if s.pose.is_none() || std::mem::take(&mut s.reset) {
		s.pose = Some(drawn);
	}
	let mouse = std::mem::take(&mut s.mouse);
	let speed = s.speed;
	let mut p = s.pose?;
	p.hand = drawn.hand;
	if !s.scripted {
		step(&mut p, dt, held, mouse, rate, pad, speed);
	}
	s.pose = Some(p);
	Some(p)
}

/// The free camera's pose (readout).
pub fn pose() -> Option<Pose> {
	if flying() { st().pose } else { None }
}

/// The pose of a feed entry, None for `Off` (or a relative entry without its anchor).
pub fn spot_pose(spot: Spot, game: Option<Pose>, hero: Option<[f32; 3]>) -> Option<Pose> {
	let (v, base) = match spot {
		Spot::At(v) | Spot::Pilot(v) => (v, [0.0; 3]),
		Spot::Game(v) => (v, game?.eye),
		Spot::Hero(v) => (v, hero?),
		Spot::Off => return None,
	};
	let hand = game.map_or(1.0, |g| g.hand);
	let pitch = v[4].to_radians().clamp(-PITCH_MAX, PITCH_MAX);
	Some(Pose { eye: [base[0] + v[0], base[1] + v[1], base[2] + v[2]], yaw: v[3].to_radians().rem_euclid(std::f32::consts::TAU), pitch, hand })
}

/// One feed entry: a world pose [x, y, z, yaw, pitch] (metres, degrees), the same relative to the game camera's eye or the hero
/// at the field it applies, or back to the game camera.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spot {
	At([f32; 5]),
	Pilot([f32; 5]),
	Game([f32; 5]),
	Hero([f32; 5]),
	Off,
}

/// Prefix a world pose with p to place the camera once, then let the player
/// fly with the usual controls. Only this form accepts movement from the player.
/// The test feed (hidden runs, no input): `FIELD:SPOT;FIELD:SPOT;...`, SPOT = `x,y,z,yaw,pitch` (world, metres / degrees, yaw 0 = +x,
/// pitch -89 = straight down), `gDX,DY,DZ,yaw,pitch` (offset from the game camera's eye), `hDX,DY,DZ,yaw,pitch` (offset from the
/// hero), `off` (the game camera again). An entry holds from its field until the next; fields are the game's field numbers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Feed(pub Vec<(u64, Spot)>);

impl Feed {
	pub fn parse(s: &str) -> Feed {
		let mut v: Vec<(u64, Spot)> = s
			.split(';')
			.filter_map(|p| {
				let (f, a) = p.split_once(':')?;
				let a = a.trim();
				let field = f.trim().parse().ok()?;
				if a.eq_ignore_ascii_case("off") {
					return Some((field, Spot::Off));
				}
				let (kind, nums) = match a.chars().next()? {
					'g' | 'G' => (1, &a[1..]),
					'h' | 'H' => (2, &a[1..]),
					'p' | 'P' => (3, &a[1..]),
					_ => (0, a),
				};
				let n: Vec<f32> = nums.split(',').filter_map(|x| x.trim().parse().ok()).collect();
				let n: [f32; 5] = n.try_into().ok()?;
				n.iter().all(|x| x.is_finite()).then_some((field, [Spot::At(n), Spot::Game(n), Spot::Hero(n), Spot::Pilot(n)][kind]))
			})
			.collect();
		v.sort_by_key(|e| e.0);
		Feed(v)
	}

	/// The entry in force at `field` (the newest with its field <= `field`).
	pub fn at(&self, field: u64) -> Option<(u64, Spot)> {
		self.0.iter().rev().find(|e| e.0 <= field).copied()
	}

	pub fn is_empty(&self) -> bool {
		self.0.is_empty()
	}
}

/// Every redraw of a run with a feed (before `view`): a new entry in force places the free camera (flying, still, nothing drawn
/// over the picture) or turns it off. Logs each placement with the pose it resolved to.
pub fn feed(f: &Feed, field: u64, game: Option<Pose>, hero: Option<[f32; 3]>) {
	if !on() {
		return;
	}
	let Some((at, spot)) = f.at(field) else { return };
	let mut s = st();
	if s.fed == Some(at) {
		return;
	}
	if spot == Spot::Off {
		s.fed = Some(at);
		set_fly_in(&mut s, false);
		eprintln!("devcam: feed field {field} (entry {at}): off");
		return;
	}
	// A relative entry waits for its anchor (the game camera or the hero drawn).
	// A manual bookmark waits for the first drawn world. A scripted
	// recording can still set its camera before loading the room.
	let pilot = matches!(spot, Spot::Pilot(_));
	if pilot && game.is_none() { return; }
	let Some(p) = spot_pose(spot, game, hero) else { return };
	s.fed = Some(at);
	set_fly_in(&mut s, true);
	(s.pose, s.scripted, s.pilot) = (Some(p), !pilot, pilot);
	eprintln!("devcam: feed field {field} (entry {at}): eye {:.2} {:.2} {:.2} yaw {:.1} pitch {:.1}", p.eye[0], p.eye[1], p.eye[2], p.yaw.to_degrees(), p.pitch.to_degrees());
}

/// The facts of the readout (the pack's).
pub struct Facts<'a> {
	pub level: u32,
	pub name: &'a str,
	pub field: u64,
	pub hero: Option<[f32; 3]>,
}

/// The readout: level, field, the hero's position, the free camera's pose and state, the last event.
pub fn readout(f: &Facts) -> String {
	if !on() {
		return String::new();
	}
	let s = st();
	let mut t = format!("L{:02} {} - FIELD {}", f.level, f.name.to_uppercase(), f.field);
	if let Some(h) = f.hero {
		t += &format!(" - HERO {:.1} {:.1} {:.1}", h[0], h[1], h[2]);
	}
	if let (true, Some(p)) = (FLY.load(Relaxed), s.pose) {
		t += &format!(" - FREECAM {:.1} {:.1} {:.1} YAW {:.0} PITCH {:.0} SPEED {:.1}", p.eye[0], p.eye[1], p.eye[2], p.yaw.to_degrees(), p.pitch.to_degrees(), BASE_SPEED * WHEEL_STEP.powi(s.speed));
	}
	if FROZEN.load(Relaxed) {
		t += " FROZEN";
	}
	if let Some((n, at)) = &s.note {
		if at.elapsed() < NOTE_FOR {
			t += " - ";
			t += n;
		}
	}
	t
}

/// What is up on screen: the notice (Some while fresh), the readout (a tool up or a fresh event), the help line (flying).
pub(crate) struct Shown {
	pub notice: bool,
	pub line: bool,
	pub help: bool,
	pub pick: Option<usize>,
}

pub(crate) fn shown() -> Option<Shown> {
	if !on() {
		return None;
	}
	let s = st();
	if (s.scripted || (s.pilot && s.pick.is_none())) && FLY.load(Relaxed)
		&& !(crate::serve::on() && crate::devtune::f32("show_feed_text", 0.) > 0.5) {
		return None;
	}
	let fresh = s.note.as_ref().is_some_and(|(_, at)| at.elapsed() < NOTE_FOR);
	let fly = FLY.load(Relaxed);
	Some(Shown { notice: s.notice.is_some_and(|at| at.elapsed() < NOTICE_FOR), line: fly || s.pick.is_some() || fresh || FROZEN.load(Relaxed), help: fly && s.pick.is_none(), pick: s.pick })
}

#[cfg(test)]
#[path = "devcam_tests.rs"]
mod tests;
