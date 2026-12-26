//! [PC] Maps (or boxes of a map) where the disc's own scenery stands instead of the new bodies: their shape hides ways the game leaves open
//! (`Looks::original_shape`). The scene layers leave such bodies out (gpu/p5/own.rs), the packet gets the disc's pieces as rows of its own
//! (studio/winner/own.rs) and the ray tracing room holds them too (`room`), so light, shadows and mirrors belong to what is seen.
//! The pack asks its own switches (R&C3: RAC_TUNE original_shape, film_hull).
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Condvar, Mutex};
pub(crate) mod volume;
pub mod whose;
pub mod cells;
pub(crate) mod travel;
mod shelf;
type V3 = [f32; 3];
pub type Box3 = [V3; 2];

/// One terrain block or fixture of the disc, in the world. `free`: a face no new body ever stood for (water, effects); who drew it goes on.
pub struct Part { pub piece: usize, pub at: Vec<V3>, pub uv: Vec<[f32; 2]>, pub ink: Vec<[f32; 4]>, pub faces: Vec<(u32, [u32; 3])>, pub free: Vec<bool>, pub closed: Vec<u32> }
pub struct Picture { pub w: usize, pub h: usize, pub rgba: Vec<[u8; 4]> }
/// What the scene layers of a map decided.
pub struct Own {
	pub level: usize,
	pub chunk: usize,
	pub parts: Vec<Part>,
	pub pictures: HashMap<u32, Picture>,
	/// (layer, placement) of the bodies left out.
	pub out: HashSet<(String, usize)>,
	pub area: &'static [Box3],
	/// As in `Offer`. Not in the kept file of a shape (shelf.rs): no small one has any.
	pub tint: HashMap<usize, V3>,
	room: Arc<Room>,
}
impl Part {
	pub fn bounds(&self) -> Box3 {
		let mut b = [[f32::INFINITY; 3], [f32::NEG_INFINITY; 3]];
		for v in &self.at { for k in 0..3 { b[0][k] = b[0][k].min(v[k]); b[1][k] = b[1][k].max(v[k]); } }
		b
	}
}
impl Own {
	/// Does an added body here belong to ours that went?
	pub fn on(&self, p: V3) -> bool { self.room.cut.as_ref().map_or_else(|| holds(self.area, p), |c| c.on(p)) }
}
/// The change of the ray tracing room: what of the old one stays (inside these boxes, or outside the area) and what comes in.
struct Room { level: usize, area: &'static [Box3], stay: Grid, cut: Option<cells::Cells>, soup: Vec<[V3; 3]>, hit: Vec<[u32; 4]> }
impl Room {
	/// Does this face of the old room go? `cut`: single pieces, by the surface of our bodies; else the whole map but what stays.
	fn gone(&self, t: &[V3; 3]) -> bool { self.cut.as_ref().map_or_else(|| holds(self.area, t[0]) && !self.stay.holds(t), |c| c.holds(t)) }
}

/// `fresh`, `ahead`, `kept`: the light data made while the game still travels (travel.rs).
/// `said`: the scene layers of this map have decided, be it that they give nothing (`Decision`).
/// `used`: what the packet on the card was made with, until the next map: the packet is made again when the card runs short (`shrink_level`).
#[derive(Default)]
struct State { said: bool, own: Option<Arc<Own>>, room: Option<Arc<Room>>, turn: u64, fresh: Option<Arc<Own>>, ahead: Option<travel::Ahead>, kept: Vec<(u32, Arc<Own>)>, used: Option<Arc<Own>> }
static STATE: std::sync::LazyLock<Mutex<State>> = std::sync::LazyLock::new(Mutex::default);
static CAME: Condvar = Condvar::new();
fn state() -> std::sync::MutexGuard<'static, State> { STATE.lock().unwrap_or_else(|e| e.into_inner()) }

/// The boxes of the map with the disc's own scenery; empty = the whole map.
pub fn area(level: usize) -> Option<&'static [Box3]> {
	(crate::looks::get().original_shape)(level)
}
/// The factor on a picture's linear colour (`Looks::original_tone`).
pub fn tone(level: usize, key: u32) -> V3 { (crate::looks::get().original_tone)(level).iter().find(|t| t.0 == key).map_or([1.; 3], |t| t.1) }
pub fn holds(area: &[Box3], p: V3) -> bool {
	area.is_empty() || area.iter().any(|b| (0..3).all(|k| p[k] >= b[0][k] && p[k] <= b[1][k]))
}

/// A piece as large as a ship: it stands alone, what lies in its box belongs to it.
pub fn vast(b: &Box3) -> bool { let e = sub(b[1], b[0]); dot(e, e) > 40. * 40. }
pub fn within(b: &Box3, p: V3) -> bool { (0..3).all(|k| p[k] >= b[0][k] && p[k] <= b[1][k]) }

pub fn sub(a: V3, b: V3) -> V3 { std::array::from_fn(|k| a[k] - b[k]) }
pub fn dot(a: V3, b: V3) -> f32 { a[0] * b[0] + a[1] * b[1] + a[2] * b[2] }
pub fn cross(a: V3, b: V3) -> V3 { [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]] }

/// How a picture is drawn: closed, cut out, or see-through (the old road blends it).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind { Closed, Cut, Veil }
impl Picture {
	pub fn kind(&self) -> Kind {
		let n = self.rgba.len().max(1);
		let (mut open, mut veil) = (0, 0);
		for p in &self.rgba { if p[3] < 92 { open += 1 } else if p[3] < 235 { veil += 1 } }
		if veil * 4 > n { Kind::Veil } else if open * 200 > n { Kind::Cut } else { Kind::Closed }
	}
	/// Mean colour as the ray hits take it (the square root of the linear light).
	fn mean(&self) -> V3 {
		let mut s = [0f64; 3];
		for p in &self.rgba { for k in 0..3 { s[k] += (f64::from(p[k]) / 255.).powf(2.2); } }
		s.map(|v| (v / self.rgba.len().max(1) as f64).sqrt() as f32)
	}
}

/// Boxes by cells of 4 m.
struct Grid { boxes: Vec<Box3>, cells: HashMap<[i32; 3], Vec<u32>> }
fn cell(p: V3) -> [i32; 3] { p.map(|v| (v * 0.25).floor() as i32) }
impl Grid {
	fn new(boxes: Vec<Box3>) -> Self {
		let mut cells: HashMap<[i32; 3], Vec<u32>> = HashMap::new();
		for (i, b) in boxes.iter().enumerate() {
			let (a, z) = (cell(b[0]), cell(b[1]));
			for x in a[0]..=z[0] { for y in a[1]..=z[1] { for w in a[2]..=z[2] { cells.entry([x, y, w]).or_default().push(i as u32); } } }
		}
		Self { boxes, cells }
	}
	fn holds(&self, t: &[V3; 3]) -> bool {
		let mid: V3 = std::array::from_fn(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.);
		self.cells.get(&cell(mid)).is_some_and(|l| l.iter().any(|&i| {
			let b = &self.boxes[i as usize];
			t.iter().all(|p| (0..3).all(|k| p[k] >= b[0][k] && p[k] <= b[1][k]))
		}))
	}
}

/// A row number no material table reaches: the ray hit's colour stands in its first word.
const PAINTED: u32 = 2047;
fn octant(n: V3) -> u32 {
	let s = n.iter().map(|v| v.abs()).sum::<f32>().max(1e-9);
	let (x, y) = (n[0] / s, n[1] / s);
	let q = if n[2] < 0. { [(1. - y.abs()) * x.signum(), (1. - x.abs()) * y.signum()] } else { [x, y] };
	let c = q.map(|v| (((v + 1.) * 511.5).round() as i32).clamp(0, 1023) as u32);
	c[0] << 12 | c[1] << 22
}

/// The scene layers of a map are made: with the map's own shape, or `None` = this map has nothing of the kind.
pub fn offer(level: usize, chunk: usize, own: Option<Offer>) {
	let made = own.map(|o| {
		let kinds: HashMap<u32, (Kind, V3)> = o.pictures.iter().map(|(&k, p)| {
			let f = tone(level, k);
			let m = p.mean();
			(k, (p.kind(), std::array::from_fn(|i| (m[i] * f[i].sqrt()).min(1.))))
		}).collect();
		let (mut soup, mut hit) = (Vec::new(), Vec::new());
		for part in o.parts.iter().chain(&o.others) {
			for (i, &(key, f)) in part.faces.iter().enumerate() {
				let page = page_key(key);
				let (kind, mean) = kinds.get(&page).copied().unwrap_or((Kind::Closed, [0.45; 3]));
				if part.free.get(i) == Some(&true) || kind != Kind::Closed && !part.closed.contains(&page) { continue; }
				let Some(t) = corners(part, f) else { continue };
				let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
				let l = dot(n, n).sqrt();
				if l < 1e-7 { continue; }
				let shade: V3 = std::array::from_fn(|k| f.iter().map(|&j| part.ink.get(j as usize).map_or(1., |c| c[k] / 128.)).sum::<f32>() / 3.);
				let c: [u32; 3] = std::array::from_fn(|k| (mean[k] * (0.43 + 0.57 * shade[k]).sqrt() * 255.).clamp(0., 255.) as u32);
				soup.push(t);
				hit.push([c[0] | c[1] << 8 | c[2] << 16, 0, 0, PAINTED | octant(n.map(|v| v / l))]);
			}
		}
		let room = Arc::new(Room { level, area: o.area, stay: Grid::new(o.stay), cut: o.cut, soup, hit });
		eprintln!("original shape: map {level}: {} pieces of the disc come back, {} bodies of ours go out, {} stay; ray tracing {} faces, {} cells of ours", o.parts.len(), o.out.len(), room.stay.boxes.len(), room.soup.len(), room.cut.as_ref().map_or(0, cells::Cells::len));
		Arc::new(Own { level, chunk, parts: o.parts, pictures: o.pictures, out: o.out, area: o.area, tint: o.tint, room })
	});
	let mut s = state();
	s.turn += 1;
	travel::came(&mut s, level, chunk, made);
	CAME.notify_all();
}
pub struct Offer {
	pub parts: Vec<Part>,
	/// Pieces of the disc that were always drawn, for the rays only.
	pub others: Vec<Part>,
	/// Small pieces that keep our body, with the colour the disc gives this one (128 = plain).
	pub tint: HashMap<usize, V3>,
	pub pictures: HashMap<u32, Picture>,
	pub out: HashSet<(String, usize)>,
	pub stay: Vec<Box3>,
	/// Only for single pieces: the surface of our bodies that go.
	pub cut: Option<cells::Cells>,
	pub area: &'static [Box3],
}
pub fn corners(p: &Part, f: [u32; 3]) -> Option<[V3; 3]> { Some([*p.at.get(f[0] as usize)?, *p.at.get(f[1] as usize)?, *p.at.get(f[2] as usize)?]) }
pub fn page_key(key: u32) -> u32 {
	let page = key & crate::mobies::KEY_MASK;
	if crate::shrubs::key_k(key).is_some() { page & !crate::shrubs::MATERIAL_BITS } else { page }
}

/// The scene layers of a map are being made. However that ends (nothing there, damaged, a panic), those who wait for the shape hear of it:
/// without an `offer` meanwhile this one says that there is none.
pub struct Decision { level: usize, chunk: usize }
impl Decision {
	pub fn begin(level: usize, chunk: usize) -> Self {
		begin(level);
		Self { level, chunk }
	}
}
impl Drop for Decision {
	fn drop(&mut self) {
		let said = state().said;
		if !said {
			if area(self.level).is_some() { eprintln!("original shape: map {}: the scene layers give none, the packet keeps ours", self.level); }
			offer(self.level, self.chunk, None);
		}
		super::studio::shape_said(self.level);
	}
}

/// A new map is being built: what the last one had goes.
fn begin(level: usize) {
	let mut s = state();
	s.turn += 1;
	s.said = false;
	// The one of the last visit is in use on the way here already.
	if s.ahead.as_ref().is_some_and(|a| a.level == level) { return; }
	(s.own, s.room, s.fresh, s.ahead, s.used) = (None, None, None, None, None);
}
/// For the packet of this map. `wait`: read beside the loader, whose layers come a little later; not longer than `still` says so:
/// the layers have decided without one, or the map is left (studio/early.rs).
pub fn get(level: usize, chunk: usize, wait: bool, ahead: bool, still: impl Fn() -> bool) -> Option<Arc<Own>> {
	area(level)?;
	let mut s = state();
	let t = std::time::Instant::now();
	// Another map's or terrain's, never taken, is not what is waited for.
	let none = |s: &State| s.own.as_ref().is_none_or(|o| o.level != level || o.chunk != chunk);
	while wait && none(&s) && (ahead || t.elapsed().as_secs() < 60) && still() {
		s = CAME.wait_timeout(s, std::time::Duration::from_millis(100)).unwrap_or_else(|e| e.into_inner()).0;
	}
	// (`still` = nobody has said anything: a decision for "none" ends it.)
	if wait && none(&s) && still() { eprintln!("original shape: map {level}: the scene layers did not come in time, the packet keeps ours: BOTH shapes are drawn"); }
	let again = if wait { None } else { s.used.clone() };
	s.own.clone().or(again).filter(|o| o.level == level && o.chunk == chunk)
}
/// The packet is on the card: the pictures and corners are not needed any more. `ahead`: made on the way, it may still be refused.
pub fn spent(level: usize, ahead: bool) {
	let mut s = state();
	if s.own.as_ref().is_some_and(|o| o.level == level) { s.used = s.own.take(); }
	if !ahead { (s.fresh, s.said) = (None, false); }
}

/// The room file of a map (header, corners, one record a face) as it has to be for the rays. The faces keep their order.
pub fn room(level: usize, bytes: &mut Vec<u8>) {
	if area(level).is_none() { return; }
	let Some(r) = state().room.clone().filter(|r| r.level == level) else { return };
	let n = (bytes.len() - 16) / 52;
	let (p, h) = bytes[16..].split_at(36 * n);
	let mut points = Vec::with_capacity(36 * (n + r.soup.len()));
	let mut hits: Vec<u8> = Vec::with_capacity(16 * (n + r.soup.len()));
	for (tri, rec) in p.chunks_exact(36).zip(h.chunks_exact(16)) {
		let t: [V3; 3] = std::array::from_fn(|v| std::array::from_fn(|k| f32::from_le_bytes(tri[12 * v + 4 * k..12 * v + 4 * k + 4].try_into().unwrap())));
		if r.gone(&t) { continue; }
		points.extend_from_slice(tri);
		hits.extend_from_slice(rec);
	}
	let kept = hits.len() / 16;
	points.extend_from_slice(bytemuck::cast_slice(&r.soup));
	hits.extend_from_slice(bytemuck::cast_slice(&r.hit));
	let all = hits.len() / 16;
	if all == 0 { return; }
	bytes.truncate(16);
	bytes[8..12].copy_from_slice(&(all as u32).to_le_bytes());
	bytes.append(&mut points);
	bytes.append(&mut hits);
	eprintln!("original shape: map {level}: ray tracing room {n} faces, {kept} stay, {} of the disc", all - kept);
}
