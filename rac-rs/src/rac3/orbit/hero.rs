//! Ratchet in the menus. His idle comes from the player's disc (the 256 sequences every level carries for him), so nothing of it is
//! shipped, and it moves: breathing and a look round now and then. No saved game and no gameplay actor
//! takes part. The art worker reads and dresses him, the window thread bends the mesh that is already on the graphics card.
use crate::ram_anim as ra;
use rac_engine::{
	ui::orbit::live::{Body, Step},
	viewer::{Gpu, studio::Wardrobe},
};
use rac_formats::{
	bytes::{R, u32_at},
	mobies::MobyClass,
};
use std::sync::{Arc, Mutex, OnceLock};

#[path = "hero/eyes.rs"]
mod eyes;
#[path = "hero/idle.rs"]
mod playback;

const LEVEL: usize = 1;
/// Offset of his sequence table in a level's index: 256 core offsets.
const TABLE: usize = 0x78;
const TICKS: f32 = 50.;

/// What he does; the numbers are the retail sequences.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Act {
	Breathe,
	LookLeft,
	LookRight,
	/// Shaken: ears down, arms round himself, then on one knee. The list has no idle that is plainly tired.
	Weary,
}
const ACTS: [(Act, usize); 4] = [(Act::Breathe, 0), (Act::LookLeft, 1), (Act::LookRight, 2), (Act::Weary, 73)];

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Mood {
	#[default]
	Calm,
	/// The title: at ease, whatever the last game's health was.
	Glad,
	/// Less than a quarter of his nanotech.
	Weary,
}
impl Mood {
	fn acts(self) -> &'static [Act] {
		use Act::*;
		match self {
			Mood::Calm => &[Breathe, Breathe, Breathe, LookLeft, Breathe, Breathe, Breathe, Breathe, LookRight, Breathe],
			Mood::Glad => &[Breathe, Breathe, Breathe, LookLeft, Breathe, Breathe, Breathe, LookRight, Breathe, Breathe],
			Mood::Weary => &[Weary],
		}
	}
}

struct Sequence {
	frames: Vec<ra::Frame>,
	/// Seconds from its start to each frame's end.
	ends: Vec<f32>,
}
struct Idle {
	rig: ra::Rig,
	scale: f32,
	acts: Vec<Sequence>,
}

fn sequence(block: &[u8], joints: usize) -> R<Sequence> {
	let n = *block.get(0x10).ok_or("short sequence")? as usize;
	let frames = (0..n).map(|k| ra::frame_from_word(block, 0, u32_at(block, 0x1c + 4 * k)?, joints)).collect::<R<Vec<_>>>()?;
	let mut at = 0.;
	let ends = frames
		.iter()
		.map(|f| {
			at += if f.speed > 0. { 1. / f.speed / TICKS } else { 0.08 };
			at
		})
		.collect();
	(!frames.is_empty()).then_some(Sequence { frames, ends }).ok_or_else(|| "empty sequence".into())
}

fn read(iso: &str) -> R<Idle> {
	let level = rac_formats::rc3::level::load_level(iso, LEVEL)?;
	let entry = level.table(0x18, 32)?.into_iter().find(|e| u32_at(e, 4) == Ok(0)).ok_or("no hero class")?;
	let class = level.block(u32_at(entry, 0)? as usize)?;
	let rig = ra::rig_from_ram(class, 0)?;
	let table = u32_at(&level.index, TABLE)? as usize;
	let acts = ACTS
		.iter()
		.map(|(act, id)| {
			let at = u32_at(&level.index, table + 4 * id)? as usize;
			sequence(level.block(at)?, rig.parents.len()).map_err(|e| format!("{act:?}: {e}"))
		})
		.collect::<R<Vec<_>>>()?;
	Ok(Idle { scale: rig.unit * 1024., rig, acts })
}

fn idle(iso: &str) -> Option<&'static Idle> {
	static IDLE: OnceLock<Option<Idle>> = OnceLock::new();
	IDLE.get_or_init(|| read(iso).map_err(|e| eprintln!("FAULT menu idle: {e}")).ok()).as_ref()
}

impl Idle {
	/// Joint matrices `t` seconds after the page opened, turned to the viewer (his class looks along +X, the stage from -Y).
	fn pose(&self, mood: Mood, t: f32) -> Vec<[f32; 12]> {
		self.sample(mood, t, false).0
	}

	fn sample(&self, mood: Mood, t: f32, natural: bool) -> (Vec<[f32; 12]>, Act, usize, f32) {
		let (act, i, u, a, b) = playback::keys(self, mood, t, natural);
		let mut m = ra::pose_frames(&self.rig, a, b, u, false);
		for v in &mut m {
			let [a, b, c, d, e, f, g, h, ..] = *v;
			v[..8].copy_from_slice(&[e, f, g, h, -a, -b, -c, -d]);
		}
		(m, act, i, u)
	}
}

/// The first picture's pose and his class scale; None: the disc's idle could not be read.
pub fn stand(iso: &str) -> Option<(Vec<[f32; 12]>, f32)> {
	let i = idle(iso)?;
	Some((i.pose(Mood::Calm, 0.), i.scale))
}

/// A dressed Ratchet as he was sent to the card, and what bends him.
struct Live {
	id: u16,
	suit: Arc<Body>,
	coat: Option<Wardrobe>,
	eyes: Option<Box<eyes::Probe>>,
	friend: Option<(Arc<Body>, rac_formats::anim::Animated)>,
	since: std::time::Instant,
	last: f32,
	clock: playback::Clock,
}
// The worker can finish another selected suit while the previous one is
// still on the GPU. Keep the displayed rig until the new subject appears.
struct Stage {
	shown: Option<Live>,
	incoming: Option<Live>,
}
impl Stage {
	fn select(&mut self, id: u16) -> Option<&mut Live> {
		if self.incoming.as_ref().is_some_and(|l| l.id == id) {
			self.shown = self.incoming.take();
		}
		self.shown.as_mut().filter(|l| l.id == id)
	}
}
static LIVE: Mutex<Stage> = Mutex::new(Stage { shown: None, incoming: None });
thread_local! {
	static NOTED: std::cell::RefCell<(Option<(Arc<Body>, Option<Wardrobe>, Option<Box<eyes::Probe>>)>, Option<(Arc<Body>, rac_formats::anim::Animated)>)> = const { std::cell::RefCell::new((None, None)) };
}

fn body(c: &MobyClass, first: usize, scale: f32, shift: [f32; 3]) -> Arc<Body> {
	Arc::new(Body { first, positions: c.mesh.positions.clone(), normals: c.normals.clone(), skin: c.skin.clone(), unit: c.scale / 1024., scale, shift })
}
/// Art worker: the suit's class in its rest pose, right before it is posed.
pub fn note(c: &MobyClass, coat: Option<Wardrobe>) {
	let eyes = if rac_engine::devtune::f32("face_probe", 0.) > 0.5 && coat.is_some() {
		eyes::Probe::read(c)
	} else { None };
	NOTED.with_borrow_mut(|n| n.0 = Some((body(c, 0, 1., [0.; 3]), coat, eyes)));
}
/// Art worker: Clank beside him: his vertices start at `first`, scaled and shifted to his place.
pub fn note_friend(c: &MobyClass, rig: rac_formats::anim::Animated, first: usize, scale: f32, shift: [f32; 3]) {
	NOTED.with_borrow_mut(|n| n.1 = Some((body(c, first, scale, shift), rig)));
}
/// Art worker: the model `id` goes to the window (or not: a list picture needs no life).
pub fn keep(id: u16, shown: bool) {
	let (suit, friend) = NOTED.take();
	use crate::modern2_vendor::armor_shop::{FIRST, SUITS};
	let his = id == super::gear::TITLE || (FIRST..FIRST + SUITS as u16).contains(&id);
	if let Some((suit, coat, eyes)) = suit.filter(|_| shown && his) {
		let live = Live { id, suit, coat, eyes, friend, since: std::time::Instant::now(), last: -1., clock: Default::default() };
		let mut stage = LIVE.lock().unwrap_or_else(|e| e.into_inner());
		if playback::enabled() {
			stage.incoming = Some(live);
		} else {
			stage.shown = Some(live);
		}
	}
}

/// Clank's own idle, turned like Ratchet.
fn friend_pose(rig: &rac_formats::anim::Animated, t: f32) -> Option<Vec<[f32; 12]>> {
	let s = rig.sequences.first()?;
	let n = s.frames.len();
	let at = (t * TICKS * 0.125) % n.max(1) as f32;
	let i = at as usize % n.max(1);
	let mut m = rig.pose_frames(s.frames.get(i)?, s.frames.get((i + 1) % n)?, at.fract());
	for v in &mut m {
		let [a, b, c, d, e, f, g, h, ..] = *v;
		v[..8].copy_from_slice(&[e, f, g, h, -a, -b, -c, -d]);
	}
	Some(m)
}

/// Window thread. The stage can repeat a page while the simulation is paused.
pub fn tick(g: &mut Gpu, iso: &str, mood: Mood) {
	let Some(shown) = g.ui_gpu.orbit.standing() else { return };
	let mut guard = LIVE.lock().unwrap_or_else(|e| e.into_inner());
	let Some(l) = guard.select(shown) else { return };
	let mut natural = false;
	if playback::enabled() {
		g.ui_gpu.orbit.dress(|page| {
			natural = page.model == Some(shown) && (shown == super::gear::TITLE || page.id == 1 && page.grounded);
		});
	}
	let mood = if natural && shown == super::gear::TITLE { Mood::Glad } else { mood };
	let age = l.since.elapsed().as_secs_f32();
	let t = if natural {
		let Some(t) = l.clock.advance(age) else { return };
		t
	} else {
		if l.suit.positions.len() > 120_000 && age - l.last < 0.025 {
			return;
		}
		age
	};
	l.last = age;
	if let Some(steps) = l.steps(iso, mood, t, natural) {
		g.ui_gpu.orbit.move_bodies(shown, steps);
	}
}
impl Live {
	fn steps(&mut self, iso: &str, mood: Mood, t: f32, natural: bool) -> Option<Vec<Step>> {
		let idle = idle(iso)?;
		let (pose, act, frame, blend) = idle.sample(mood, t, natural);
		if rac_engine::devtune::f32("menu_idle_log", 0.) > 0.5 && self.clock.report(t, act) {
			let binding = self.coat.as_ref().and_then(Wardrobe::binding);
			let joint = |j: usize| pose.get(j).map(|v| [v[3], v[7], v[11]]);
			eprintln!("[menu idle] id={:04x} natural={natural} mood={mood:?} t={t:.3} act={act:?} frame={frame} u={blend:.3} vertices={} binding={binding:?} head={:?} lids={:?}",
				self.id, self.suit.positions.len(), joint(8), [joint(22), joint(24)]);
		}
		let mut m = Arc::new(pose);
		if let Some(coat) = &mut self.coat {
			m = coat.pose(0, f64::from(t), [0.; 3], [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]], &m);
		}
		if let Some(probe) = &mut self.eyes {
			probe.observe(&self.suit, &m, self.id, t, (act, frame, blend));
		}
		let mut out = vec![(self.suit.clone(), m)];
		if let Some((b, rig)) = &self.friend {
			out.push((b.clone(), Arc::new(friend_pose(rig, t)?)));
		}
		Some(out)
	}
}
/// For a still picture of any moment (tests, boards).
pub fn moment(iso: &str, id: u16, mood: Mood, t: f32) -> Option<Vec<Step>> {
	LIVE.lock().unwrap_or_else(|e| e.into_inner()).select(id)?.steps(iso, mood, t, playback::enabled())
}

/// The suit the menus show: the same rule as in the game (studio.rs `mark`): the chosen appearance, else the armor he wears.
pub fn suit(worn: Option<u32>) -> Option<u16> {
	let first = crate::modern2_vendor::armor_shop::FIRST;
	let look = std::env::var("RAC3_STUDIO_SUIT").ok().and_then(|v| v.parse::<u16>().ok()).filter(|v| *v < 5);
	look.or(worn.map(|t| t as u16)).map(|t| first + t)
}

#[cfg(test)]
#[test]
fn his_own_idle_stands_upright_on_the_players_disc() {
	let Some(iso) = std::env::var_os("RAC3_ISO") else { return };
	let i = read(iso.to_str().unwrap()).unwrap();
	assert_eq!(i.rig.parents.len(), 111);
	for mood in [Mood::Calm, Mood::Glad] {
		for k in 0..200 {
			let m = i.pose(mood, k as f32 * 0.1);
			assert!(m.iter().flatten().all(|v| v.is_finite()));
			let head = ra::joint_world(&i.rig, &m, 7)[11];
			assert!(head > 0.7, "{mood:?} at {k}: {head}");
		}
	}
}
