//! The baked clip of a weapon change (`FROM-TO.clip`) and the shared mechanism (`levelup.mech`): checked readers. Written by
//! `our own tool`; every count, index and number is looked at here, so that the drawing never has to. A file that does not
//! hold is an error and the plain scene plays.
use crate::texpack::inflate::inflate;

/// 3 rows of a place: x, y, z, move.
pub type Row = [[f32; 4]; 3];
pub const LOOK_LEFT_OUT: u8 = 255;
const RAW_MAX: usize = 32 << 20;

struct In<'a>(&'a [u8]);
type R<T> = Result<T, String>;

fn short<T>() -> R<T> {
	Err("the data ends early".into())
}

impl<'a> In<'a> {
	fn take(&mut self, n: usize) -> R<&'a [u8]> {
		let Some((a, b)) = self.0.split_at_checked(n) else { return short() };
		self.0 = b;
		Ok(a)
	}
	fn arr<const N: usize>(&mut self) -> R<[u8; N]> {
		let a = self.take(N)?;
		Ok(std::array::from_fn(|i| a[i]))
	}
	fn u8(&mut self) -> R<u8> {
		Ok(self.arr::<1>()?[0])
	}
	fn u16(&mut self) -> R<u16> {
		Ok(u16::from_le_bytes(self.arr()?))
	}
	fn u32(&mut self) -> R<u32> {
		Ok(u32::from_le_bytes(self.arr()?))
	}
	fn u64(&mut self) -> R<u64> {
		Ok(u64::from_le_bytes(self.arr()?))
	}
	fn f32(&mut self) -> R<f32> {
		let v = f32::from_le_bytes(self.arr()?);
		if v.is_finite() && v.abs() < 1e6 { Ok(v) } else { Err("a number out of range".into()) }
	}
	fn f<const N: usize>(&mut self) -> R<[f32; N]> {
		let mut a = [0.; N];
		for v in &mut a {
			*v = self.f32()?;
		}
		Ok(a)
	}
	fn row(&mut self) -> R<Row> {
		let v = self.f::<12>()?;
		Ok(std::array::from_fn(|i| std::array::from_fn(|k| v[i * 4 + k])))
	}
	/// `n` whole numbers: differences, low bytes first, then the high bytes.
	fn planes(&mut self, rows: usize, n: usize) -> R<Vec<Vec<u16>>> {
		let (lo, hi) = (self.take(rows * n)?, self.take(rows * n)?);
		Ok((0..rows).map(|r| {
			let mut v = 0u16;
			(0..n).map(|i| {
				let d = u16::from_le_bytes([lo[r * n + i], hi[r * n + i]]).wrapping_sub(0x8000);
				v = v.wrapping_add(d);
				v
			}).collect()
		}).collect())
	}
	fn scalar(&mut self, n: usize) -> R<Scalar> {
		let [lo, hi] = self.f::<2>()?;
		if hi <= lo {
			return Ok(Scalar(vec![lo]));
		}
		let k = (hi - lo) / 65535.;
		Ok(Scalar(self.planes(1, n)?.remove(0).into_iter().map(|v| lo + k * f32::from(v)).collect()))
	}
	fn track(&mut self, n: usize) -> R<Track> {
		let place = [self.scalar(n)?, self.scalar(n)?, self.scalar(n)?];
		let q = self.planes(4, n)?;
		let mut turn = Vec::with_capacity(n);
		for i in 0..n {
			let v: [f32; 4] = std::array::from_fn(|k| f32::from(q[k][i]) / 32767. - 1.);
			let l = v.iter().map(|x| x * x).sum::<f32>().sqrt();
			if !(0.9..1.1).contains(&l) {
				return Err("a turn that is none".into());
			}
			turn.push(v.map(|x| x / l));
		}
		Ok(Track { place, turn, dive: self.scalar(n)?, open: self.scalar(n)? })
	}
}

/// One number over the time; a single value = it never changes.
#[derive(Clone, Debug)]
pub struct Scalar(Vec<f32>);

impl Scalar {
	pub fn new(v: Vec<f32>) -> Self {
		Self(v)
	}
	/// One more number per frame on top.
	pub fn add(&mut self, more: &[f32]) {
		self.0 = more.iter().enumerate().map(|(f, m)| self.at(f as f32) + m).collect();
	}
	/// `at` in frames, between two of them mixed.
	pub fn at(&self, at: f32) -> f32 {
		let (i, k) = split(at, self.0.len());
		self.0[i] + (self.0[(i + 1).min(self.0.len() - 1)] - self.0[i]) * k
	}
}

fn split(at: f32, n: usize) -> (usize, f32) {
	let at = at.clamp(0., (n - 1) as f32);
	(at as usize, at.fract())
}

#[derive(Clone, Debug)]
pub struct Track {
	pub place: [Scalar; 3],
	turn: Vec<[f32; 4]>,
	pub dive: Scalar,
	pub open: Scalar,
}

impl Track {
	/// The weapon's first jolt (the latch springs) begins from standstill within one picture, which looks like a missing picture. It is
	/// eased in and out over some pictures; the later ones are blows and stay hard.
	pub fn soften_first(&mut self) {
		const JOLT: f32 = 0.0012;
		const ROOM: usize = 10;
		let n = self.turn.len();
		let places: Vec<[f32; 3]> = (0..n).map(|f| std::array::from_fn(|k| self.place[k].at(f as f32))).collect();
		let step = |f: usize| (0..3).map(|k| (places[f][k] - places[f - 1][k]).powi(2)).sum::<f32>().sqrt();
		let Some(first) = (2..n).find(|&f| step(f) - step(f - 1) > JOLT) else { return };
		let share = |f: usize| 1. - ((f as f32 - (first + ROOM) as f32) / ROOM as f32).clamp(0., 1.);
		let mut all: Vec<[f32; 7]> = places.iter().zip(&self.turn).map(|(p, q)| [p[0], p[1], p[2], q[0], q[1], q[2], q[3]]).collect();
		for f in 1..n {
			if (3..7).map(|k| all[f][k] * all[f - 1][k]).sum::<f32>() < 0. {
				(3..7).for_each(|k| all[f][k] = -all[f][k]);
			}
		}
		let hard = all.clone();
		for _ in 0..2 {
			let was = all.clone();
			for (f, v) in all.iter_mut().enumerate() {
				let of = |d: isize| was[(f as isize + d).clamp(0, n as isize - 1) as usize];
				let near = [(of(-2), 0.0625), (of(-1), 0.25), (of(0), 0.375), (of(1), 0.25), (of(2), 0.0625)];
				*v = std::array::from_fn(|k| near.iter().map(|(a, w)| a[k] * w).sum());
			}
		}
		for f in 0..n {
			let v: [f32; 7] = std::array::from_fn(|k| hard[f][k] + (all[f][k] - hard[f][k]) * share(f));
			let l = v[3..].iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-6);
			self.turn[f] = std::array::from_fn(|k| v[3 + k] / l);
			all[f] = v;
		}
		self.place = std::array::from_fn(|k| Scalar(all.iter().map(|v| v[k]).collect()));
	}
	pub fn at(&self, at: f32) -> Row {
		let (i, k) = split(at, self.turn.len());
		let (a, b) = (self.turn[i], self.turn[(i + 1).min(self.turn.len() - 1)]);
		let s = if (0..4).map(|j| a[j] * b[j]).sum::<f32>() < 0. { -1. } else { 1. };
		let mut q: [f32; 4] = std::array::from_fn(|j| a[j] + (b[j] * s - a[j]) * k);
		let l = q.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-6);
		q = q.map(|x| x / l);
		let [x, y, z, w] = q;
		let p = [self.place[0].at(at), self.place[1].at(at), self.place[2].at(at)];
		[
			[1. - 2. * (y * y + z * z), 2. * (x * y - z * w), 2. * (x * z + y * w), p[0]],
			[2. * (x * y + z * w), 1. - 2. * (x * x + z * z), 2. * (y * z - x * w), p[1]],
			[2. * (x * z - y * w), 2. * (y * z + x * w), 1. - 2. * (x * x + y * y), p[2]],
		]
	}
}

/// Which piece name every triangle of one installed form of the weapon has.
#[derive(Clone, Debug)]
pub struct Table {
	pub triangles: usize,
	pub stamp: u64,
	/// Name number (255 = left out) and how many triangles in a row.
	pub runs: Vec<(u8, u32)>,
}

impl Table {
	pub fn names(&self) -> Vec<u8> {
		self.runs.iter().flat_map(|&(g, n)| std::iter::repeat_n(g, n as usize)).collect()
	}
}

/// A cut: the side the normal points AWAY from stays. kind 0 = across the barrel, 1 and 2 = the two sides of a sector.
#[derive(Clone, Copy, Debug)]
pub struct Plane {
	pub at: [f32; 3],
	pub n: [f32; 3],
	pub kind: u8,
}

#[derive(Clone, Debug)]
pub struct Piece {
	/// 0 = the weapon before, 1 = after.
	pub side: usize,
	pub dives: bool,
	pub track: usize,
	/// Frames in which it is there (from, to: to is not in it).
	pub span: [u16; 2],
	pub rest: Row,
	pub names: Vec<u8>,
	pub planes: Vec<Plane>,
}

#[derive(Clone, Debug)]
pub struct Rod {
	pub track: usize,
	pub parent: Option<usize>,
	pub until: u16,
	pub turned: bool,
	pub long: f32,
	pub arm: f32,
	pub sleeve: f32,
	pub thin: f32,
	pub lo: f32,
	pub hi: f32,
	pub rail: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Instance {
	pub part: usize,
	pub place: Row,
	pub speed: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
	/// The last one: everything is locked.
	Final,
	Slam,
	Lock,
	ArmStop,
	Start,
}

/// A small wheel of the mechanism whose pin drives rods: place along and round the axis, its turn at rest, its speed.
#[derive(Clone, Copy, Debug)]
pub struct Crank {
	pub x: f32,
	pub a: f32,
	pub turn: f32,
	pub speed: f32,
}

/// The wheels that stand on the circle the rods start from.
fn cranks(instances: &[Instance], rail: f32) -> Vec<Crank> {
	let mut out: Vec<Crank> = Vec::new();
	for i in instances {
		let m = &i.place;
		if (m[1][3].hypot(m[2][3]) - rail).abs() > 2e-4 || i.speed == 0. {
			continue;
		}
		let k = Crank { x: m[0][3], a: m[2][3].atan2(m[1][3]), turn: m[2][1].atan2(m[1][1]), speed: i.speed };
		// Wheel and pin are two parts: the wheel's face counts.
		match out.iter_mut().find(|o| (o.x - k.x).abs() < 0.02 && (o.a - k.a).abs() < 0.01) {
			Some(o) => o.x = o.x.max(k.x),
			None => out.push(k),
		}
	}
	out
}

/// A rigid part of the mechanism that rides on a track of its own: folding arms, guides, latches.
#[derive(Clone, Copy, Debug)]
pub struct Arm {
	pub part: usize,
	pub track: usize,
	pub span: [u16; 2],
	pub rest: Row,
}

/// Something that happens (for sparks, light and shaking): seconds, place in the weapon frame, how strong (0 to 1).
#[derive(Clone, Copy, Debug)]
pub struct Event {
	pub t: f32,
	pub kind: Kind,
	pub at: [f32; 3],
	pub weight: f32,
}

#[derive(Clone, Debug)]
pub struct Clip {
	/// The pack selected a level-specific scene. Attached parts can change the shape.
	pub same_weapon: bool,
	pub fps: f32,
	pub frames: usize,
	/// Seconds: the last slam; from when the finished weapon stands.
	pub lock: f32,
	pub hold: f32,
	pub axis_z: f32,
	/// Half the picture's width at distance 1 and the shift of the picture (in widths).
	pub tan: f32,
	pub shift: [f32; 2],
	/// How the picture gives way for the weapon (fit.rs), once the pieces are known.
	pub fit: Option<super::fit::Fit>,
	/// Per place: the pictures in which it is there (thin.rs); empty = all.
	pub show: Vec<[u16; 2]>,
	pub cores: [[f32; 3]; 3],
	/// Seconds in which the mechanism is there.
	pub mech: [f32; 2],
	pub heat: Scalar,
	pub core: Scalar,
	pub drive: Scalar,
	pub root: Track,
	pub camera: Track,
	pub tracks: Vec<Track>,
	/// Per weapon (before, after) its known forms.
	pub tables: [Vec<Table>; 2],
	pub pieces: Vec<Piece>,
	pub rods: Vec<Rod>,
	/// Mechanism parts of a pin, a rod and a sleeve.
	pub hardware: [usize; 3],
	pub instances: Vec<Instance>,
	pub cranks: Vec<Crank>,
	/// Version 2 of the file; none in version 1.
	pub arms: Vec<Arm>,
	pub events: Vec<Event>,
	/// Steam: place and direction, in the weapon frame.
	pub vents: Vec<[f32; 6]>,
	/// Seconds and strength.
	pub slams: Vec<[f32; 2]>,
	pub rate: u32,
	pub sound: [Vec<u8>; 2],
}

impl Clip {
	pub fn seconds(&self) -> f32 {
		self.frames as f32 / self.fps
	}
	/// Both sides are the same installed shape.
	pub fn one_body(&self) -> bool {
		self.tables[0].iter().any(|a| self.tables[1].iter().any(|b| b.stamp == a.stamp))
	}
	/// The two class numbers are the file's name, and the new level of a small scene.
	pub fn name((from, to, level): super::Pair) -> String {
		if level == 0 { format!("{from:04x}-{to:04x}.clip") } else { format!("{from:04x}-{to:04x}.v{level}.clip") }
	}
}

fn crc32(data: &[u8]) -> u32 {
	let mut table = [0u32; 256];
	for (i, t) in table.iter_mut().enumerate() {
		*t = (0..8).fold(i as u32, |c, _| if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 });
	}
	!data.iter().fold(!0u32, |c, &b| table[((c ^ u32::from(b)) & 255) as usize] ^ (c >> 8))
}

/// The packed block and what follows it, both with their sums.
fn open<'a>(file: &'a [u8], magic: &[u8; 7]) -> R<(Vec<u8>, &'a [u8], u8)> {
	let mut d = In(file);
	let version = match d.arr::<8>()? {
		[name @ .., v @ b'1'..=b'2'] if &name == magic => v - b'0',
		_ => return Err("another kind of file".into()),
	};
	let (raw, sum, packed, tail, tail_sum) = (d.u32()? as usize, d.u32()?, d.u32()? as usize, d.u32()? as usize, d.u32()?);
	if raw > RAW_MAX || d.0.len() != packed.saturating_add(tail) {
		return Err("another length than it says".into());
	}
	let (z, t) = (d.take(packed)?, d.take(tail)?);
	let out = inflate(z, raw)?;
	if out.len() != raw || crc32(&out) != sum || crc32(t) != tail_sum {
		return Err("damaged: the sum is wrong".into());
	}
	Ok((out, t, version))
}

fn check(ok: bool, what: &str) -> R<()> {
	if ok { Ok(()) } else { Err(format!("does not fit: {what}")) }
}

pub fn read(file: &[u8]) -> R<Clip> {
	let (raw, tail, version) = open(file, b"RACCLIP")?;
	let mut d = In(&raw);
	let (fps, n) = (d.u16()?, d.u16()? as usize);
	check((10..=240).contains(&fps) && (2..=60 * usize::from(fps)).contains(&n), "length")?;
	let [lock, hold, axis_z, tan, sx, sy] = d.f::<6>()?;
	check(tan > 0.01, "camera")?;
	let cores = [d.f::<3>()?, d.f::<3>()?, d.f::<3>()?];
	let mech = d.f::<2>()?;
	let jumps = d.u16()?;
	d.take(2 * usize::from(jumps))?;
	let (heat, core, drive) = (d.scalar(n)?, d.scalar(n)?, d.scalar(n)?);
	let (root, camera) = (d.track(n)?, d.track(n)?);
	let tracks = (0..d.u16()?).map(|_| d.track(n)).collect::<R<Vec<_>>>()?;
	let tables = [tables(&mut d)?, tables(&mut d)?];
	let pieces = pieces(&mut d, tracks.len())?;
	let rods = rods(&mut d, tracks.len())?;
	let hardware = [usize::from(d.u8()?), usize::from(d.u8()?), usize::from(d.u8()?)];
	let instances = (0..d.u16()?).map(|_| Ok(Instance { part: usize::from(d.u8()?), place: d.row()?, speed: d.f32()? })).collect::<R<Vec<_>>>()?;
	let mut events = Vec::new();
	for _ in 0..d.u16()? {
		let t = d.f32()?;
		let kind = match d.u8()? {
			0 => Kind::Final,
			1 => Kind::Slam,
			2 => Kind::Lock,
			3 => Kind::ArmStop,
			4 => Kind::Start,
			_ => return Err("does not fit: an event".into()),
		};
		events.push(Event { t, kind, at: d.f()?, weight: d.f32()? });
	}
	let vents = (0..d.u8()?).map(|_| d.f::<6>()).collect::<R<Vec<_>>>()?;
	let slams = (0..d.u8()?).map(|_| d.f::<2>()).collect::<R<Vec<_>>>()?;
	let arms = if version < 2 { Vec::new() } else {
		(0..d.u16()?).map(|_| {
			let a = Arm { part: usize::from(d.u8()?), track: usize::from(d.u16()?), span: [d.u16()?, d.u16()?], rest: d.row()? };
			check(a.track < tracks.len() && a.span[0] <= a.span[1], "an arm")?;
			Ok(a)
		}).collect::<R<Vec<_>>>()?
	};
	check(d.0.is_empty(), "something follows the last list")?;
	let mut s = In(tail);
	let (rate, l, r) = (s.u32()?, s.u32()? as usize, s.u32()? as usize);
	check((8000..=96000).contains(&rate) && l % 16 == 0 && r % 16 == 0 && l.saturating_add(r) == s.0.len(), "sound")?;
	let sound = [s.take(l)?.to_vec(), s.take(r)?.to_vec()];
	let cranks = cranks(&instances, rods.first().map_or(0., |r| r.rail));
	Ok(Clip { same_weapon: false, cranks, fps: f32::from(fps), frames: n, lock, hold, axis_z, tan, shift: [sx, sy], fit: None, show: Vec::new(), cores, mech, heat, core, drive, root, camera, tracks, tables, pieces, rods, hardware, instances, arms, events, vents, slams, rate, sound })
}

fn tables(d: &mut In) -> R<Vec<Table>> {
	(0..d.u8()?).map(|_| {
		let (triangles, stamp, n) = (d.u32()? as usize, d.u64()?, d.u32()? as usize);
		check(n <= triangles, "a table")?;
		let runs = (0..n).map(|_| Ok((d.u8()?, d.u32()?))).collect::<R<Vec<_>>>()?;
		check(runs.iter().map(|r| r.1 as usize).sum::<usize>() == triangles, "a table's length")?;
		Ok(Table { triangles, stamp, runs })
	}).collect()
}

fn pieces(d: &mut In, tracks: usize) -> R<Vec<Piece>> {
	(0..d.u16()?).map(|_| {
		let (side, dives, track, from, to) = (usize::from(d.u8()?), d.u8()? != 0, usize::from(d.u16()?), d.u16()?, d.u16()?);
		let rest = d.row()?;
		let n = usize::from(d.u8()?);
		let names = d.take(n)?.to_vec();
		let planes = (0..d.u8()?).map(|_| {
			let (at, n, kind) = (d.f::<3>()?, d.f::<3>()?, d.u8()?);
			check((0.99..1.01).contains(&n.iter().map(|x| x * x).sum::<f32>()) && kind < 3, "a cut")?;
			Ok(Plane { at, n, kind })
		}).collect::<R<Vec<_>>>()?;
		check(side < 2 && track < tracks && from <= to && planes.len() <= 8, "a piece")?;
		Ok(Piece { side, dives, track, span: [from, to], rest, names, planes })
	}).collect()
}

fn rods(d: &mut In, tracks: usize) -> R<Vec<Rod>> {
	(0..usize::from(d.u16()?)).map(|i| {
		let (track, parent, until, turned) = (usize::from(d.u16()?), d.u16()? as i16, d.u16()?, d.u8()? != 0);
		let [long, arm, sleeve, thin, lo, hi, rail] = d.f::<7>()?;
		check(track < tracks && i32::from(parent) < i as i32 && parent >= -1 && lo <= hi, "a rod")?;
		Ok(Rod { track, parent: usize::try_from(parent).ok(), until, turned, long, arm, sleeve, thin, lo, hi, rail })
	}).collect()
}

/// One part of the mechanism: steel, dark, brass, glow, rubber, chrome, bright steel, orange, signal lamp.
#[derive(Clone, Debug)]
pub struct Part {
	pub material: u8,
	pub points: Vec<[f32; 3]>,
	pub normals: Vec<[f32; 3]>,
	pub faces: Vec<[u32; 3]>,
}

/// The two hanging cables (rubber, dark metal): a ribbed bow of length 1 along x, as thick as 1, that hangs down 24 x (1 - x).
pub fn cables() -> [Part; 2] {
	const LONG: usize = 24;
	const ROUND: usize = 8;
	[4u8, 1].map(|material| {
		let (mut points, mut normals, mut faces) = (Vec::new(), Vec::new(), Vec::new());
		for i in 0..LONG {
			let x = i as f32 / (LONG - 1) as f32;
			let r = 1. + 0.18 * (i % 2) as f32;
			for k in 0..ROUND {
				let (s, c) = (k as f32 / ROUND as f32 * std::f32::consts::TAU).sin_cos();
				points.push([x, r * c, r * s - 24. * x * (1. - x)]);
				normals.push([0., c, s]);
				let (a, b) = ((i * ROUND + k) as u32, (i * ROUND + (k + 1) % ROUND) as u32);
				if i + 1 < LONG {
					let n = ROUND as u32;
					faces.extend([[a, b, b + n], [a, b + n, a + n]]);
				}
			}
		}
		Part { material, points, normals, faces }
	})
}

pub fn read_mechanism(file: &[u8]) -> R<Vec<Part>> {
	let (raw, ..) = open(file, b"RACMECH")?;
	let mut d = In(&raw);
	let parts = (0..d.u16()?).map(|_| {
		let (material, n, m) = (d.u8()?, d.u32()? as usize, d.u32()? as usize);
		check(material < 9 && n < 1 << 20 && m < 1 << 20, "a part")?;
		let (lo, hi) = (d.f::<3>()?, d.f::<3>()?);
		let (p, q, f) = (d.take(n * 6)?, d.take(n * 3)?, d.take(m * 9)?);
		let points = (0..n).map(|i| std::array::from_fn(|k| {
			let o = (k * n + i) * 2;
			lo[k] + (hi[k] - lo[k]) * f32::from(u16::from_le_bytes([p[o], p[o + 1]])) / 65535.
		})).collect();
		let normals = (0..n).map(|i| std::array::from_fn(|k| f32::from(q[k * n + i] as i8) / 127.)).collect();
		let mut at = 0u32;
		let corners: Vec<u32> = (0..m * 3).map(|i| {
			at = (at + (u32::from(f[i]) | u32::from(f[m * 3 + i]) << 8 | u32::from(f[m * 6 + i]) << 16)) & 0xff_ffff;
			at
		}).collect();
		check(corners.iter().all(|&c| (c as usize) < n), "a part's corner")?;
		Ok(Part { material, points, normals, faces: corners.as_chunks::<3>().0.to_vec() })
	}).collect::<R<Vec<_>>>()?;
	check(d.0.is_empty(), "something follows the last part")?;
	Ok(parts)
}

/// The mechanism must have every part the clip names.
pub fn fits(clip: &Clip, parts: &[Part]) -> bool {
	clip.hardware.iter().all(|&p| p < parts.len()) && clip.instances.iter().all(|i| i.part < parts.len()) && clip.arms.iter().all(|a| a.part < parts.len())
}

/// FNV-1a over the bits of all places, then all corners: tells an installed form of the weapon from another one.
pub fn stamp(points: &[[f32; 3]], faces: impl Iterator<Item = [u32; 3]>) -> u64 {
	let step = |h: u64, v: u32| (h ^ u64::from(v)).wrapping_mul(0x100_0000_01b3);
	let h = points.iter().flatten().fold(0xcbf2_9ce4_8422_2325, |h, v| step(h, v.to_bits()));
	faces.flatten().fold(h, step)
}
