//! One sea round a whole level, by its file `NN.sea` beside the map's response: bodies of water with their own bed, plants and fish standing in
//! the world (backend::ocean). What the game had outside is not drawn while it is on. No level is named here. RAC_TUNE sea_world.
//! Lines of the file (tabs): `set FOLDER  x y z units_per_metre light_side light_low light_high  sums`, then for that set `above Z` (it is
//! round every eye over Z that is in no room of it) or `open x0 y0 z0 x1 y1 z1` (water, only for an eye in it), `ring x y z floor ceiling radius
//! slope`, `tube x y z x y z radius` (dry rooms), `pieces COUNT  numbers` (what of the level goes), `faces pieces  pictures` (of these pieces only
//! the faces with these pictures), `panes FILE sum` (the glass of the rooms, ours: metres of the set) and `mobies classes` (theirs among them). Lengths in level units.
use super::{backend, bay::turning::Turning, passtime, projection};
use backend::aperture::PortalBasis;
use backend::ocean::{Ocean, Pages, View, INPUTS, ROOMS};
use crate::viewer::gpu::{coverage::Packet, p5::LayerSet};
use std::{collections::HashSet, path::{Path, PathBuf}};
use wgpu::{CommandEncoder, Device, Queue};

type Row = [[f32; 4]; 2];
#[derive(Default)]
struct Place {
	origin: [f32; 3], units: f32, light: [f32; 3], above: Option<f32>, open: Vec<[f32; 6]>, rooms: Vec<Row>, data: backend::Data, pages: Option<Pages>, panes: Vec<u8>,
	name: String, water: Option<Ocean>, turn: Option<Turning>,
}
#[derive(Default)]
pub(super) struct SeaWorld {
	places: Vec<Place>, old: HashSet<usize>, faces: Vec<(HashSet<usize>, HashSet<u32>)>, mobies: Vec<u32>, last: Option<usize>, said: bool,
}

pub(super) fn on() -> bool { crate::devtune::f32("sea_world", 1.) > 0.5 }
fn floats<const N: usize>(s: &str) -> Option<[f32; N]> {
	let v = s.split_whitespace().map(|x| x.parse::<f32>().ok().filter(|v| v.is_finite())).collect::<Option<Vec<_>>>()?;
	v.try_into().ok()
}
/// `3 7-9` = 3 7 8 9.
fn numbers(s: &str) -> Option<HashSet<usize>> {
	let mut out = HashSet::new();
	for r in s.split_whitespace() {
		let (a, b) = r.split_once('-').unwrap_or((r, r));
		let (a, b) = (a.parse::<usize>().ok()?, b.parse::<usize>().ok()?);
		if b < a || b > 1 << 20 { return None; }
		out.extend(a..=b);
	}
	Some(out)
}
fn hexes(s: &str) -> Option<Vec<u32>> { s.split_whitespace().map(|x| u32::from_str_radix(x, 16).ok()).collect() }

impl Place {
	fn read(root: &Path, cols: &[&str]) -> Option<Self> {
		let dir = root.join(cols.first()?.replace('\\', "/"));
		let [x, y, z, units, side, low, high] = floats::<7>(cols.get(1)?)?;
		if !(units > 0. && side > 0. && high > low) { return None; }
		let sums = cols.get(2..)?.iter().map(|v| u32::from_str_radix(v.trim(), 16).ok()).collect::<Option<Vec<_>>>()?;
		if sums.len() != INPUTS.len() { return None; }
		let mut data = backend::Data::new();
		for (name, &sum) in INPUTS.into_iter().zip(&sums) {
			let path = dir.join(format!("{name}.bin"));
			if !(1..=256 << 20).contains(&crate::slim::size(&path).ok()?) { return None; }
			let v = crate::slim::read(path).ok()?;
			if crc32fast::hash(&v) != sum { return None; }
			data.insert(name.into(), v);
		}
		if !backend::ocean::sound(&data) { return None; }
		let pages = Self::pages(&dir)?;
		Some(Self { origin: [x, y, z], units, light: [side, low, high - low], data, pages: (pages.count > 0).then_some(pages), name: cols[0].into(), ..Self::default() })
	}
	/// `page_0.png`, `page_1.png` ... and `page_0_r.png` ...: all square and of one size.
	fn pages(dir: &Path) -> Option<Pages> {
		let mut p = Pages { side: 0, count: 0, colour: vec![], relief: vec![] };
		let (mut colour, mut relief) = (Vec::new(), Vec::new());
		while p.count < 32 {
			let Ok(a) = crate::slim::read(dir.join(format!("page_{}.png", p.count))) else { break };
			let b = crate::slim::read(dir.join(format!("page_{}_r.png", p.count))).ok()?;
			for (file, to) in [(a, &mut colour), (b, &mut relief)] {
				let im = crate::texpack::png::load(&file).ok()?;
				let px = im.levels.first()?;
				if im.w != im.h || !im.w.is_power_of_two() || !(4..=4096).contains(&im.w) || p.side != 0 && im.w != p.side || px.len() != (im.w * im.h * 4) as usize { return None; }
				p.side = im.w;
				to.extend_from_slice(px);
			}
			p.count += 1;
		}
		if p.count > 0 {
			let steps = p.side.ilog2() as usize;
			p.colour = backend::ocean::smaller(&colour, p.side as usize, p.count as usize, steps, true);
			p.relief = backend::ocean::smaller(&relief, p.side as usize, p.count as usize, steps, false);
		}
		Some(p)
	}
	fn local(&self, p: [f32; 3]) -> [f32; 3] { std::array::from_fn(|k| (p[k] - self.origin[k]) / self.units) }
	fn ring(&mut self, v: [f32; 7]) {
		let [x, y, z] = self.local([v[0], v[1], v[2]]);
		self.rooms.push([[x, y, z, v[5] / self.units], [v[3] / self.units, v[4] / self.units, v[6], 1.]]);
	}
	fn tube(&mut self, v: [f32; 7]) {
		let ([a, b, c], [x, y, z]) = (self.local([v[0], v[1], v[2]]), self.local([v[3], v[4], v[5]]));
		self.rooms.push([[a, b, c, v[6] / self.units], [x, y, z, 0.]]);
	}
	/// The rooms that count for this eye and whether it stands in a dry one; none = this water is not round it.
	fn round(&self, eye: [f32; 3]) -> Option<(Vec<Row>, bool)> {
		let e = self.local(eye);
		if self.above.is_some_and(|z| eye[2] > z) {
			let near = 42.;
			let mut l: Vec<(f32, Row)> = self.rooms.iter().map(|r| (outside(r, e), *r)).filter(|r| r.0 < near).collect();
			l.sort_by(|a, b| a.0.total_cmp(&b.0));
			if l.first().is_none_or(|r| r.0 > 0.) { return Some((vec![], false)); }
			return Some((l.into_iter().take(ROOMS).map(|r| r.1).collect(), true));
		}
		let inside = |b: &[f32; 6]| (0..3).all(|k| eye[k] >= b[k] && eye[k] <= b[k + 3]);
		if !self.open.iter().any(inside) { return None; }
		let row = |b: &[f32; 6]| {
			let ([a, b_, c], [x, y, z]) = (self.local([b[0], b[1], b[2]]), self.local([b[3], b[4], b[5]]));
			[[a, b_, c, 0.], [x, y, z, 2.]]
		};
		let mut l: Vec<&[f32; 6]> = self.open.iter().collect();
		l.sort_by_key(|b| !inside(b));
		Some((l.into_iter().take(ROOMS).map(row).collect(), false))
	}
}
/// Metres from the room's wall, 0 or less inside.
fn outside(r: &Row, p: [f32; 3]) -> f32 {
	let [a, b] = *r;
	let q: [f32; 3] = std::array::from_fn(|k| p[k] - a[k]);
	if b[3] > 0.5 {
		return (q[0].hypot(q[1]) - (a[3] + b[2] * q[2])).max(b[0] - q[2]).max(q[2] - b[1]);
	}
	let n: [f32; 3] = std::array::from_fn(|k| b[k] - a[k]);
	let dot = |u: [f32; 3], v: [f32; 3]| u[0] * v[0] + u[1] * v[1] + u[2] * v[2];
	let t = (dot(q, n) / dot(n, n).max(1e-6)).clamp(0., 1.);
	let d: [f32; 3] = std::array::from_fn(|k| q[k] - t * n[k]);
	dot(d, d).sqrt() - a[3]
}

impl SeaWorld {
	/// The file of this level with all it names, read and checked before anything of the level is changed for it.
	pub(super) fn read(level: usize, packet: &Packet) -> Option<Self> {
		if !on() || !packet.valid { return None; }
		let path = PathBuf::from(std::env::var_os("RAC_STUDIO_RESPONSE")?).join(format!("{level:02}.sea"));
		let src = std::fs::read_to_string(&path).ok()?;
		let s = crate::refused::check(&path, Self::parse(path.parent()?, &src), "a line of it, or a file it names, is missing or wrong: the game's own sea stays")?;
		eprintln!("winner: a sea round the level: {:?}, {} old pieces go", s.places.iter().map(|p| (&p.name, p.rooms.len(), p.open.len())).collect::<Vec<_>>(), s.old.len());
		Some(s)
	}
	fn parse(root: &Path, src: &str) -> Option<Self> {
		let mut s = Self::default();
		for line in src.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
			let cols: Vec<&str> = line.trim_end().split('\t').collect();
			let first = *cols.get(1)?;
			match cols[0] {
				"set" => s.places.push(Place::read(root, &cols[1..])?),
				"above" => s.places.last_mut()?.above = Some(floats::<1>(first)?[0]),
				"open" => { let b = floats(first)?; s.places.last_mut()?.open.push(b) }
				"ring" => { let b = floats(first)?; s.places.last_mut()?.ring(b) }
				"tube" => { let b = floats(first)?; s.places.last_mut()?.tube(b) }
				"pieces" => s.old.extend(numbers(cols.get(2)?)?),
				"faces" => s.faces.push((numbers(first)?, hexes(cols.get(2)?)?.into_iter().collect())),
				"panes" => {
					let v = crate::slim::read(root.join(first.replace('\\', "/"))).ok()?;
					let floats = v.chunks_exact(4).all(|x| f32::from_le_bytes([x[0], x[1], x[2], x[3]]).is_finite());
					if v.len() as u64 % (backend::ocean::PANE_ROW * 3) != 0 || v.len() > 8 << 20 || !floats || crc32fast::hash(&v) != u32::from_str_radix(cols.get(2)?, 16).ok()? { return None; }
					s.places.last_mut()?.panes = v;
				}
				"mobies" => s.mobies.extend(hexes(first)?),
				_ => return None,
			}
		}
		(!s.places.is_empty()).then_some(s)
	}
	/// Before the level goes to the card: of a piece that is hull and old sea bed in one, the bed's faces are folded to nothing.
	pub(super) fn strip(&self, packet: &Packet, data: &mut backend::Data) {
		let Some(mut ix) = data.remove("indices") else { return };
		let mut n = 0;
		if let Some(v) = data.get("vertices") {
			for (pieces, pictures) in &self.faces {
				let pages: HashSet<usize> = pictures.iter().filter_map(|k| packet.keys.get(k).copied()).collect();
				for id in pieces.iter().filter_map(|p| packet.pal.get(p)) {
					let row = &packet.rows[packet.replaced.get(id).copied().unwrap_or(*id)];
					for k in row[15] as usize..row[15] as usize + (row[22] as usize).max(1) {
						let Some(b) = data["batches"].get(k * 16..k * 16 + 16).map(bytemuck::pod_read_unaligned::<[u32; 4]>) else { continue };
						let from = b[0] as usize * 4;
						for t in ix.get_mut(from..from + (b[1] + b[2]) as usize * 4).unwrap_or(&mut []).chunks_exact_mut(12) {
							let a = [t[0], t[1], t[2], t[3]];
							let at = u32::from_le_bytes(a) as usize * 32 + 12;
							let Some(page) = v.get(at..at + 4).map(bytemuck::pod_read_unaligned::<f32>) else { continue };
							if !pages.contains(&(page as usize)) { continue; }
							t[4..8].copy_from_slice(&a);
							t[8..12].copy_from_slice(&a);
							n += 1;
						}
					}
				}
			}
		}
		data.insert("indices".into(), ix);
		eprintln!("winner: {n} faces of the old sea bed taken out of mixed pieces");
	}
	/// What `build` puts on the card, bytes.
	pub(super) fn size(&self) -> usize {
		self.places.iter().map(|p| p.data.values().map(Vec::len).sum::<usize>() + p.panes.len()
			+ p.pages.iter().flat_map(|g| g.colour.iter().chain(&g.relief)).map(Vec::len).sum::<usize>()).sum()
	}
	pub(super) fn build(mut self, d: &Device, q: &Queue) -> Self {
		for p in &mut self.places {
			let data = std::mem::take(&mut p.data);
			p.turn = Some(Turning::marked(&data["clumps"]));
			p.water = Some(Ocean::new(d, q, &data, p.pages.take().as_ref(), &std::mem::take(&mut p.panes), p.light));
		}
		self
	}
	pub(super) fn resized(&mut self) {
		for w in self.places.iter_mut().filter_map(|p| p.water.as_mut()) { w.resized(); }
	}
	/// What the game had there steps aside, or comes back when the switch is off.
	pub(super) fn clear(&self, packet: &mut Packet, layers: &LayerSet, r: &backend::Renderer, q: &Queue) {
		packet.drown(layers, &self.old, on(), r, q);
		crate::sea_bodies::set(if on() { &self.mobies } else { &[] });
	}
	#[allow(clippy::too_many_arguments)]
	pub(super) fn draw(&mut self, d: &Device, q: &Queue, e: &mut CommandEncoder, r: &backend::Renderer, cam: &backend::Camera, far: f32, response: &[[f32; 4]; 4], scene: &crate::viewer::Scene) {
		if !on() { return; }
		let found = self.places.iter().enumerate().find_map(|(i, p)| p.round(cam.eye).map(|x| (i, x)));
		if found.as_ref().map(|f| f.0) != self.last || !self.said {
			self.said = true;
			self.last = found.as_ref().map(|f| f.0);
			eprintln!("winner: sea {:?} round the eye {:?}, in a dry room {:?}", self.last.map(|i| &self.places[i].name), cam.eye, found.as_ref().map(|f| f.1.1));
		}
		let Some((i, (rooms, dry))) = found else { return };
		let fog = if dry { 1. } else { crate::devtune::f32("sea_clear", 0.2).clamp(0.05, 2.) };
		let p = &mut self.places[i];
		let Some(water) = &mut p.water else { return };
		let stamp = passtime::open(e, "sea world");
		// Machines of ours turn as the game turns its own (bay/turning.rs).
		let basis = PortalBasis { origin: p.origin, local_axes: [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]], units_per_metre: p.units, panes: [0.; 4] };
		if let Some(t) = &mut p.turn { t.follow(q, water.items(), &basis, scene); }
		water.record(d, q, e, r, cam, &View { near: projection::RETAIL_NEAR, far, origin: p.origin, units: p.units, rooms: &rooms, dry, fog, reach: 40. / fog.max(0.2),
			deep: crate::devtune::f32("sea_deep", 0.).clamp(0., 1.), beams: crate::devtune::f32("sea_beams", 1.), response });
		passtime::close(e, stamp);
	}
}
impl Drop for SeaWorld {
	fn drop(&mut self) { crate::sea_bodies::set(&[]); }
}

#[cfg(test)]
mod tests {
	use super::*;
	#[test]
	fn ranges_and_rooms() {
		assert_eq!(numbers("3 7-9").unwrap().len(), 4);
		assert!(numbers("9-7").is_none());
		let tube = [[0., 0., 0., 2.], [10., 0., 0., 0.]];
		assert!(outside(&tube, [5., 1., 0.]) < 0. && outside(&tube, [5., 3., 0.]) > 0.9);
		let ring = [[0., 0., 0., 5.], [-1., 3., 0., 1.]];
		assert!(outside(&ring, [4., 0., 0.]) < 0. && outside(&ring, [0., 0., 4.]) > 0.9);
	}
}
