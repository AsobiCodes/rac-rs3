//! Walls of the Modern camera that are no level geometry: ships, lifts and gates are mobys, so the native level collision does not
//! know them and the camera went out through the hull (Veldin, inside the ship after the flight film). The game's own segment test
//! (`rac_engine::modcam_probe`, undone byte for byte) answers for them; the level itself stays with `cam3_hand` (its cables).
use ee_oracle::cpu::Cpu;
use rac_engine::camera_cables::CameraTerrain;
use rac_engine::modcam_probe::{point_seg_dist, RetailProbe, SEG, SegCache, Spec, Wall};
use crate::modcam_pose::{self as pose, Probe, V3};
use rac_formats::physics::qmask;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// The segment test's code words are R&C2's but for the immediates the hash keeps [C: `crater_coll.rs`]; the moby fields and the
/// result block it uses are the same [C: level 1, 0x3fa5f0].
static SEG3: Spec = Spec { lo: 0x20_0000, hi: 0x60_0000, hash: crate::crater_coll::SEG_HASH, ..SEG };
/// Bounding radius (m) from which a moby can hide the hero.
const BIG: f32 = 3.0;

/// Address of the moby table's words as the scene reader found them (0 = none).
static TABLE: AtomicU32 = AtomicU32::new(0);
pub fn table(at: Option<u32>) {
	TABLE.store(at.unwrap_or(0), Relaxed);
}

/// The table's words {start, own end, end}, 0 = not found yet.
pub fn table_at() -> usize {
	TABLE.load(Relaxed) as usize
}

/// The level's own objects (without what the game made at run time): where they stand and their class.
pub fn things(ram: &[u8]) -> Vec<(u32, V3)> {
	let word = |a: usize| ram.get(a..a + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
	let t = TABLE.load(Relaxed) as usize;
	let (from, to) = (word(t) as usize, word(t + 4) as usize);
	if t == 0 || from < 0x30_0000 || to <= from || to > ram.len() || to - from > 0x10_0000 {
		return Vec::new();
	}
	(from..to).step_by(0x100).filter(|&r| ram[r + 0x20] < 0xfd).map(|r| (word(r + 0xa8) >> 16, [0, 4, 8].map(|k| f32::from_bits(word(r + 0x10 + k)))))
		.filter(|(c, p)| *c != 0 && p.iter().all(|v| v.is_finite() && v.abs() < 5000.)).collect()
}

/// The finder's result and the restore buffers, kept between fields.
pub struct Kept {
	seg: SegCache,
	wall: Wall,
}
impl Default for Kept {
	fn default() -> Kept {
		Kept { seg: SegCache::with_spec(&SEG3), wall: Wall::default() }
	}
}

/// Shortest line that gets the clearance (m): shorter ones are the camera's own feelers.
const LONG: f32 = 2.0;
/// Room (m) an arm of full length keeps to each side inside such an object, and how far up its roof is looked for.
const SIDE: f32 = 0.9;
const ROOF: f32 = 10.0;

pub struct Walls<'a> {
	/// The hero is inside one of these objects (its roof is above him); None = not asked yet.
	inside: Option<bool>,
	pub level: Option<Arc<CameraTerrain>>,
	pub mobys: Option<RetailProbe<'a>>,
	/// Where the big ones are: the game's test runs only for a line that comes near one.
	near: Vec<(V3, f32)>,
}
impl<'a> Walls<'a> {
	pub fn new(c: &'a mut Cpu, kept: &'a mut Kept, key: u32, level: Option<Arc<CameraTerrain>>) -> Walls<'a> {
		let table = TABLE.load(Relaxed);
		let mobys = kept.seg.get(&c.mem.ram, key).filter(|_| table != 0 && rac_engine::devtune::f32("cam_objects", 1.) > 0.5).and_then(|s| RetailProbe::try_new(c, s, &mut kept.wall, table));
		let near = mobys.as_ref().map_or_else(Vec::new, |m| m.big_spheres(BIG));
		Walls { inside: None, level, mobys, near }
	}
}
impl Probe for Walls<'_> {
	fn seg(&mut self, a: V3, b: V3) -> Option<V3> {
		let hit = self.seg_plain(a, b);
		// Inside a ship or a lift the drawn wall (frames, lockers) stands further into the room than the wall of the collision, so an
		// eye that only just clears it is behind the panels. Two lines that open to `SIDE` keep the arm that far away.
		let d = pose::sub(b, a);
		let (len, flat) = (pose::len3(d), d[0].hypot(d[1]));
		if len < LONG || flat < 0.5 * len || self.near.is_empty() || !self.inside(a) {
			return hit;
		}
		let side = [-d[1] / flat * SIDE, d[0] / flat * SIDE, 0.0];
		let mut t = hit.map_or(1.0, |h| pose::len3(pose::sub(h, a)) / len);
		let full = t;
		for s in [1.0, -1.0] {
			let e = pose::add3(b, [side[0] * s, side[1] * s, 0.0]);
			if let Some(h) = self.big(a, e) {
				t = t.min(pose::len3(pose::sub(h, a)) / pose::len3(pose::sub(e, a)));
			}
		}
		if t < full { Some(pose::add3(a, d.map(|x| x * t))) } else { hit }
	}
}
impl Walls<'_> {
	fn big(&mut self, a: V3, b: V3) -> Option<V3> {
		if !self.near.iter().any(|(c, r)| point_seg_dist(a, b, *c) < r + 0.5) {
			return None;
		}
		self.mobys.as_mut().and_then(|m| m.big_mesh(a, b, BIG))
	}
	fn inside(&mut self, a: V3) -> bool {
		if self.inside.is_none() {
			self.inside = Some(self.big(a, [a[0], a[1], a[2] + ROOF]).is_some());
		}
		self.inside == Some(true)
	}
	/// The nearest wall on the line itself, level or object.
	fn seg_plain(&mut self, a: V3, b: V3) -> Option<V3> {
		let level = self.level.as_ref().and_then(|w| w.line(a, b, qmask::TWO_SIDED)).map(|h| h.p);
		let big = self.big(a, level.unwrap_or(b));
		big.or(level)
	}
}
