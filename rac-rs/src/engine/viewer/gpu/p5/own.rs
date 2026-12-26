//! Where the disc's own scenery stands instead of the layers' (`viewer/own_shape.rs`): which placements are left out and which pieces of the
//! disc keep their faces. Small things (lamps, valves, boxes) stay ours, they stand in no way; some take the colour of the disc's
//! instance (`Looks::original_tint`).
use super::{Matrix, Mesh, Piece, Texture, get, shrubs, ties};
use crate::viewer::own_shape::{self as shape, Box3, Offer, Part, Picture, cells::Cells};
use std::collections::{HashMap, HashSet};
/// A fixture of the disc whose half diagonal is under this keeps its new body (metres).
const SMALL: f32 = 0.9;
pub(super) const NOWHERE: Matrix = [0.; 12];

/// `holes`: the boxes of the listed pieces, `cells`: the surface of our bodies there. Both only when the list names single pieces.
pub(super) struct Rule { area: &'static [Box3], back: Vec<bool>, holes: Vec<Box3>, cells: std::sync::Mutex<Cells> }
#[derive(Default)]
pub(super) struct Done { pub out: Vec<usize>, pub stay: Vec<Box3> }

fn box_of(m: &Mesh) -> Option<Box3> {
	let mut b = [[f32::INFINITY; 3], [f32::NEG_INFINITY; 3]];
	for p in &m.positions { for k in 0..3 { b[0][k] = b[0][k].min(p[k]); b[1][k] = b[1][k].max(p[k]); } }
	(b[0][0] <= b[1][0]).then_some(b)
}
/// Window panes of the disc: a shrub all of whose pictures are half-transparent everywhere. The layers put a closed plate in its place; the
/// disc's own pane is drawn instead, blended over what stands behind it. RAC_TUNE clear_panes=1, read when the map loads; 0 = the plates.
pub(super) fn panes(pieces: &[Piece], s: &[shrubs::ShrubInstance], textures: &HashMap<u32, Texture>, sheets: &Sheets) -> HashSet<usize> {
	let mut out = if sheets.things { HashSet::new() } else { sheets.all.clone() };
	if crate::devtune::f32("clear_panes", 1.) < 0.5 { return out; }
	let mut known: HashMap<u32, bool> = HashMap::new();
	let mut soft = |key: u32| *known.entry(shape::page_key(key)).or_insert_with_key(|k| textures.get(k).is_some_and(|t| {
		let n = t.rgba.len().max(1);
		t.rgba.iter().all(|p| p[3] <= 250) && t.rgba.iter().filter(|p| p[3] >= 8).count() * 10 > n * 9
	}));
	let list: Vec<(usize, u32, Box3)> = pieces.iter().enumerate().filter_map(|(i, p)| {
		let shrub = s.get(p.at.filter(|a| a.0 == 2)?.1)?;
		let m = &shrub.mesh;
		(!m.faces.is_empty() && m.faces.iter().all(|f| soft(f.0))).then_some((i, shrub.class_id as u32, box_of(m)?))
	}).collect();
	for (i, class, b) in list.iter().take(60) { eprintln!("clear pane: piece {i} class {class} from {:.1?} to {:.1?}", b[0], b[1]); }
	out.extend(list.into_iter().map(|p| p.0));
	out
}
/// `all`: the pieces that are thin soft sheets, `pictures`: the soft ones, `things`: our body stays without its plate (`Looks::soft_plates`).
#[derive(Default)]
pub(super) struct Sheets { pub all: HashSet<usize>, pictures: HashSet<u32>, pub things: bool }
impl Sheets {
	/// The disc keeps the faces of its soft sheet; what lies on it is ours.
	pub(super) fn keep(&self, pieces: &[Piece], s: &[shrubs::ShrubInstance], local: &mut [u8]) {
		if !self.things { return; }
		for p in self.all.iter().filter_map(|&i| pieces.get(i)) {
			let Some(shrub) = p.at.and_then(|a| s.get(a.1)) else { continue };
			for (v, f) in local[p.first..p.first + p.count].iter_mut().zip(&shrub.mesh.faces) {
				if self.pictures.contains(&shape::page_key(f.0)) { *v = 0; }
			}
		}
	}
}
/// Thin coverings of the disc: a shrub that is mostly one flat sheet with a soft picture (blown sand with stones on it, scorch marks, snow). The
/// layers put a closed plate in its place, a square with sharp edges; the disc's own sheet is drawn instead, blended over the floor.
/// RAC_TUNE soft_sheets=1, read when the map loads; 0 = the plates.
pub(super) fn sheets(level: usize, pieces: &[Piece], s: &[shrubs::ShrubInstance], textures: &HashMap<u32, Texture>) -> Sheets {
	if crate::devtune::f32("soft_sheets", 1.) < 0.5 { return Sheets::default(); }
	let mut known: HashMap<u32, bool> = HashMap::new();
	// Clear round the edge, and a good part of it neither clear nor closed.
	let mut soft = |key: u32| *known.entry(shape::page_key(key)).or_insert_with_key(|k| textures.get(k).is_some_and(|t| {
		let n = t.rgba.len().max(1);
		let clear = t.rgba.iter().filter(|p| p[3] < 8).count();
		let half = t.rgba.iter().filter(|p| (8..235).contains(&p[3])).count();
		clear * 10 > n && half * 4 > n
	}));
	// Per class: its pieces, how many of them lie flat, the first one's box. Those on a slope go with the others of their class.
	let mut found: HashMap<u32, (Vec<usize>, usize, Box3)> = HashMap::new();
	for (i, p) in pieces.iter().enumerate() {
		let Some(shrub) = p.at.filter(|a| a.0 == 2).and_then(|a| s.get(a.1)) else { continue };
		let m = &shrub.mesh;
		// Twice the area: of everything, of the soft sheets, and of those seen from above.
		let (mut all, mut sheet, mut flat) = (0f32, 0f32, 0f32);
		for &(key, f) in &m.faces {
			let [Some(a), Some(b), Some(c)] = f.map(|v| m.positions.get(v as usize).copied()) else { continue };
			let n = shape::cross(shape::sub(b, a), shape::sub(c, a));
			let l = shape::dot(n, n).sqrt();
			all += l;
			if soft(key) { sheet += l; flat += n[2].abs(); }
		}
		let Some(b) = box_of(m).filter(|_| sheet > 0.5 * all) else { continue };
		let e = found.entry(shrub.class_id as u32).or_insert((Vec::new(), 0, b));
		e.0.push(i);
		e.1 += usize::from(flat > 0.9 * sheet && b[1][2] - b[0][2] < 1.);
	}
	found.retain(|_, e| 2 * e.1 > e.0.len());
	for (class, (all, n, b)) in &found { eprintln!("soft sheet: class {class}, {} of them, {n} level, the first from {:.1?} to {:.1?}", all.len(), b[0], b[1]); }
	let pictures = known.into_iter().filter_map(|(k, soft)| soft.then_some(k)).collect();
	Sheets { all: found.into_values().flat_map(|e| e.0).collect(), pictures, things: !(crate::looks::get().soft_plates)(level).is_empty() }
}
fn meets(a: &Box3, b: &Box3, air: f32) -> bool { (0..3).all(|k| a[0][k] <= b[1][k] + air && b[0][k] <= a[1][k] + air) }
fn put(t: &Matrix, p: [f32; 3]) -> [f32; 3] { std::array::from_fn(|j| t[4 * j + 3] + (0..3).map(|k| p[k] * t[4 * j + k]).sum::<f32>()) }
impl Rule {
	fn cells(&self) -> std::sync::MutexGuard<'_, Cells> { self.cells.lock().unwrap_or_else(|e| e.into_inner()) }
	/// Single pieces: the faces of our bodies that go, and of those beside them, before anything is left out.
	pub(super) fn survey(&self, d: &super::Draft, mut c: super::Cursor<'_>, n: usize) {
		if self.area.is_empty() { return; }
		let mut cells = self.cells();
		for _ in 0..n {
			let (Some(id), Some(_), Some(_), Some(source), Some(t)) = (c.u(), c.u(), c.u(), c.u(), c.f::<12>()) else { return };
			let Some(part) = d.parts.get(id) else { return };
			let goes = self.back.get(source) == Some(&true);
			let (x, r) = part.bounds.transform(t);
			let b = [std::array::from_fn(|k| x[k] - r[k]), std::array::from_fn(|k| x[k] + r[k])];
			// An ornament (no piece of the disc) is asked by its place afterwards.
			if !goes && (source == u32::MAX as usize || !self.holes.iter().any(|h| meets(h, &b, 0.5))) { continue; }
			for tri in part.spans.iter().filter_map(|s| d.indices.get(s.1.start as usize..s.1.end as usize)).flat_map(|i| i.chunks_exact(3)) {
				let p = [0, 1, 2].map(|k| d.vertices.get(tri[k] as usize).map_or([f32::NAN; 3], |v| put(&t, v.pos)));
				if goes { cells.leaves(&p) } else if self.holes.iter().any(|h| (0..3).all(|k| p.iter().any(|q| q[k] <= h[1][k] + 0.5) && p.iter().any(|q| q[k] >= h[0][k] - 0.5))) { cells.stays(&p) }
			}
		}
	}
	pub(super) fn of(level: usize, pieces: &[Piece], t: &mut [Mesh], s: &mut [shrubs::ShrubInstance], b: &mut [ties::LitTie]) -> Option<Self> {
		let area = shape::area(level)?;
		let mut holes = Vec::new();
		let back = pieces.iter().map(|p| {
			let Some(at) = p.at.filter(|a| a.0 < 2) else { return false };
			let Some(b) = get(at, t, s, b).and_then(|m| box_of(m)) else { return false };
			let mid = std::array::from_fn(|k| 0.5 * (b[0][k] + b[1][k]));
			let half = shape::sub(b[1], b[0]);
			let back = shape::holds(area, mid) && (at.0 == 0 || !area.is_empty() || 0.5 * shape::dot(half, half).sqrt() > SMALL);
			if back && !area.is_empty() { holes.push(b); }
			back
		}).collect();
		let cells = std::sync::Mutex::new(Cells::of(holes.iter().any(shape::vast)));
		Some(Self { area, back, holes, cells })
	}
	/// Is this body of ours left out? `source` None = an ornament without a piece of the disc.
	pub(super) fn drops(&self, source: Option<usize>, mid: [f32; 3], half: [f32; 3]) -> bool {
		let loose = || if self.area.is_empty() { true } else {
			// Fixed to a body that goes: small enough to hang on it, in its box, on its surface.
			let b = [mid, mid];
			self.holes.iter().any(|h| shape::vast(h) && shape::within(h, mid) && (0..3).all(|k| 2. * half[k] < h[1][k] - h[0][k])) ||
			half.iter().all(|h| *h < 3.) && self.holes.iter().any(|h| meets(h, &b, 0.3)) && self.cells().on(mid)
		};
		source.map_or_else(loose, |i| self.back.get(i) == Some(&true))
	}
	/// The faces a layer took away stay with the disc's piece.
	pub(super) fn release(&self, pieces: &[Piece], local: &mut [u8], was: &mut [u8]) {
		for (w, l) in was.iter_mut().zip(&*local) { if *l != 0 { *w = *l } }
		for (p, _) in pieces.iter().zip(&self.back).filter(|p| *p.1) { local[p.first..p.first + p.count].fill(0) }
	}
	#[allow(clippy::too_many_arguments)]
	pub(super) fn offer(self, level: usize, chunk: usize, pieces: &[Piece], was: &[u8], done: Vec<(String, Done)>,
		t: &mut [Mesh], s: &mut [shrubs::ShrubInstance], b: &mut [ties::LitTie], textures: &HashMap<u32, Texture>) {
		let (mut parts, mut others) = (Vec::new(), Vec::new());
		let mut keys = HashSet::new();
		let named = (crate::looks::get().original_tint)(level);
		let tint = pieces.iter().enumerate().filter_map(|(i, p)| {
			let s = s.get(p.at.filter(|a| a.0 == 2)?.1).filter(|s| named.contains(&s.class_id) && !s.mesh.colours.is_empty())?;
			let n = s.mesh.colours.len() as f32;
			Some((i, std::array::from_fn(|k| s.mesh.colours.iter().map(|c| c[k]).sum::<f32>() / n)))
		}).collect();
		for (i, p) in pieces.iter().enumerate() {
			let Some(at) = p.at.filter(|a| a.0 < 2) else { continue };
			let taken = &was[p.first..p.first + p.count];
			let ours = taken.iter().any(|&v| v != 0);
			let closed = if at.0 == 1 { b.get(at.1).map(|l| l.closed.clone()).unwrap_or_default() } else { Vec::new() };
			let Some(m) = get(at, t, s, b).filter(|m| m.faces.len() == p.count) else { continue };
			let Some(mid) = box_of(m).map(|b| std::array::from_fn(|k| 0.5 * (b[0][k] + b[1][k]))) else { continue };
			if !self.area.is_empty() && !self.back[i] {
				// The disc's own piece, drawn all along beside one of ours that goes: its faces stay in the rays.
				let b = box_of(m).unwrap_or([mid; 2]);
				if !ours && self.holes.iter().any(|h| meets(h, &b, 0.)) {
					let mut cells = self.cells();
					for f in &m.faces { if let [Some(a), Some(b), Some(c)] = f.1.map(|v| m.positions.get(v as usize).copied()) {
						if self.holes.iter().any(|h| [a, b, c].iter().any(|p| meets(h, &[*p; 2], 0.5))) { cells.stays(&[a, b, c]) }
					} }
				}
				continue;
			}
			if ours && !self.back[i] || !shape::holds(self.area, mid) { continue; }
			let part = Part { piece: i, at: m.positions.clone(), uv: m.uvs.clone(), ink: m.colours.clone(), faces: m.faces.clone(), closed,
				free: if ours { taken.iter().map(|&v| v == 0).collect() } else { Vec::new() } };
			keys.extend(part.faces.iter().map(|f| shape::page_key(f.0)));
			if ours { parts.push(part) } else { others.push(part) }
		}
		let pictures = keys.into_iter().filter_map(|k| { let t = textures.get(&k)?; Some((k, Picture { w: t.w, h: t.h, rgba: t.rgba.clone() })) }).collect();
		let mut out = HashSet::new();
		let mut stay = Vec::new();
		for (name, d) in done { out.extend(d.out.into_iter().map(|i| (name.clone(), i))); stay.extend(d.stay); }
		let cut = (!self.area.is_empty()).then(|| { let mut c = std::mem::take(&mut *self.cells()); c.close(); c });
		shape::offer(level, chunk, Some(Offer { parts, others, tint, pictures, out, stay, cut, area: self.area }));
	}
}
/// The disc's pieces in the numbers the layers use: (0 terrain, 1 fixture, 2 shrub; number in its list). None = of another terrain block.
pub fn table(level: usize, chunk: usize) -> Vec<Option<(usize, usize)>> {
	let Some(root) = std::env::var_os("RAC_P5_SCENES") else { return Vec::new() };
	let p = std::path::PathBuf::from(root).join(format!("data/catalog/{level:02}/mesh.tsv"));
	super::catalog(&p, chunk).map_or_else(Vec::new, |c| c.0.iter().map(|p| p.at.map(|a| (a.0, a.1))).collect())
}
