//! How every item stands on the stage and in its list picture: one table for all pages. Size and middle are taken from the model that
//! arrives (stage3/reshape.rs `fill`), never from numbers here, so another set of models needs no change.
use rac_formats::mesh::Mesh;

/// Degrees. The class space has the front along -Y, at the player. `turn`: about the upright axis when the page opens (minus = the front
/// to the left). `lean`: the front up, as a hand holds it. `roll`: about the front axis, for things that lie across (whip, PDA).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Show {
	pub turn: f32,
	pub lean: f32,
	pub roll: f32,
}
const fn show(turn: f32, lean: f32, roll: f32) -> Show {
	Show { turn, lean, roll }
}
const GUN: Show = show(-60., 9., 0.);
const GLOVE: Show = show(-50., 10., 0.);
const TOOL: Show = show(-33., 0., 0.);
const PACK: Show = show(22., 0., 0.);

/// Every class a menu can show. A class that is not here is a fault (the check below), not a quiet default.
pub const TABLE: &[(u16, Show)] = &[
	(0x1863, GUN), (0x1882, GUN), (0x18be, GUN), (0x184f, GUN), (0x1861, GUN), (0x1886, GUN), (0x1864, GUN), (0x1887, GUN),
	(0x184e, GUN), (0x1b4f, GUN), (0x1866, GUN), (0x1c44, GUN), (0x1c67, GUN), (0x186a, GUN), (0xc04, show(-62., 14., 0.)), (0x1865, GUN),
	(0x1885, GUN), (0x185b, GUN), (0x1892, GUN), (0x1870, GUN), (0x1c63, GUN), (0x1871, GUN), (0x1de1, GUN), (0xc4a, GUN),
	(0x5c9, GUN), (0x5ca, GUN), (0xe14, GUN), (0xe9e, GUN), (0xc59, GUN), (0xa5d, GUN), (0x825, GUN), (0xead, GUN),
	(0x1c65, GUN), (0xa5c, GLOVE), (0x1852, GLOVE), (0x1868, GLOVE), (0xc5a, GLOVE), (0xa65, GLOVE), (0x1843, show(-20., 0., 52.)),
	(0x185e, show(-45., 6., 0.)), (0x1676, TOOL), (0x1de4, show(-24., 0., 58.)), (0x1adf, TOOL), (0xd0, TOOL),
	(0x25f, PACK), (0x260, PACK), (0x261, PACK), (0x1235, show(-60., 0., 0.)), (0x1e3a, show(120., 0., 0.)), (0x1ddb, show(-65., 0., 0.)), (0x1d7e, show(-70., 0., 0.)),
	(0xad, PACK), (0xa73, PACK), (0xe70, PACK),
];

pub fn of(class: u16) -> Option<Show> {
	TABLE.iter().find(|(c, _)| *c == class).map(|(_, s)| *s)
}

/// The page's first angle for a model: items from the table, the hero and our own exhibits a little from the side.
pub fn heading(class: Option<u16>) -> f32 {
	class.and_then(of).map_or(if class.is_some() { 0.3 } else { 0. }, |s| s.turn.to_radians())
}

/// The shared mesh has already been posed by stand. Unlean it, change
/// only the roll around the barrel, then put the same lean back. This
/// also handles the whip, whose shared roll is already nonzero.
pub fn weapon_basis(class: u16) -> Option<[[f32; 3]; 3]> {
	let pose = of(class)?;
	let delta = super::weapon_axes::roll(class)? - pose.roll;
	if delta == 0. { return None; }
	let (s, c) = pose.lean.to_radians().sin_cos();
	let (sr, cr) = delta.to_radians().sin_cos();
	// Rows of lean * roll(delta) * transpose(lean), for vertices and normals.
	let yz = s * c * (cr - 1.);
	Some([
		[cr, sr * s, sr * c],
		[-s * sr, c * c + s * s * cr, yz],
		[-c * sr, yz, s * s + c * c * cr],
	])
}

/// Leans and rolls the mesh itself, so stage and list picture agree. The front of an item looks along -Y.
pub fn stand(class: u16, m: &mut Mesh) {
	let Some(s) = of(class).filter(|s| s.lean != 0. || s.roll != 0.) else { return };
	let (sr, cr) = s.roll.to_radians().sin_cos();
	let (sl, cl) = s.lean.to_radians().sin_cos();
	let turn = |[x, y, z]: [f32; 3]| {
		let (x, z) = (cr * x + sr * z, cr * z - sr * x);
		[x, cl * y + sl * z, cl * z - sl * y]
	};
	m.positions.iter_mut().chain(&mut m.normals).for_each(|p| *p = turn(*p));
}

/// A suit from the chest up, seen from the front: 128 x 128, four samples a pixel.
pub fn portrait(mesh: &Mesh, maps: &std::collections::HashMap<u32, rac_formats::level::Texture>) -> Option<crate::icons::Img> {
	const N: usize = 256;
	let (faces, maps) = rac_engine::ui::stage3::finish::plain(mesh, maps);
	let span = |axis: usize| faces.iter().flat_map(|f| f.1).filter_map(|i| mesh.positions.get(i as usize)).fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p[axis]), b.max(p[axis])));
	let ((left, right), (low, high)) = (span(0), span(2));
	let size = (high - low) * 0.60;
	if !(size > 0.) {
		return None;
	}
	let k = (N as f32 - 12.) / size;
	let at = |i: u32| mesh.positions.get(i as usize).map(|p| [(p[0] - (left + right) * 0.5) * k + N as f32 * 0.5, (high - p[2]) * k + 6., -p[1]]);
	let mut deep = vec![f32::MIN; N * N];
	let mut px = vec![[0_f32; 4]; N * N];
	for (key, f) in &faces {
		let [Some(a), Some(b), Some(c)] = f.map(at) else { continue };
		let edge = |p: [f32; 3], q: [f32; 3], x: f32, y: f32| (q[0] - p[0]) * (y - p[1]) - (q[1] - p[1]) * (x - p[0]);
		let area = edge(a, b, c[0], c[1]);
		let Some(t) = maps.get(&(key & rac_formats::mobies::KEY_MASK)).filter(|t| t.w > 0 && area.abs() > 1e-6) else { continue };
		let range = |j: usize| (a[j].min(b[j]).min(c[j]).floor().max(0.) as usize)..(a[j].max(b[j]).max(c[j]).ceil().max(0.) as usize).min(N);
		let uv = f.map(|i| mesh.uvs.get(i as usize).copied().unwrap_or_default());
		let n = f.map(|i| mesh.normals.get(i as usize).copied().unwrap_or([0., -1., 0.]));
		for y in range(1) {
			for x in range(0) {
				let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
				let w = [edge(b, c, fx, fy) / area, edge(c, a, fx, fy) / area];
				let w = [w[0], w[1], 1. - w[0] - w[1]];
				let z = w[0] * a[2] + w[1] * b[2] + w[2] * c[2];
				if w.iter().any(|v| *v < -1e-4) || z <= deep[y * N + x] {
					continue;
				}
				let place = |j: usize, n: usize| ((0..3).map(|i| w[i] * uv[i][j]).sum::<f32>().rem_euclid(1.) * n as f32).min(n as f32 - 1.) as usize;
				let texel = t.rgba[place(1, t.h) * t.w + place(0, t.w)];
				if texel[3] < 90 {
					continue;
				}
				let m = [0, 1, 2].map(|j| (0..3).map(|i| w[i] * n[i][j]).sum::<f32>());
				let light = 0.62 + 0.75 * (-0.4 * m[0] - 0.72 * m[1] + 0.55 * m[2]).max(0.);
				deep[y * N + x] = z;
				px[y * N + x] = [texel[0] as f32 * light, texel[1] as f32 * light, texel[2] as f32 * light, 255.];
			}
		}
	}
	let mut out = Vec::with_capacity(N * N);
	for y in (0..N).step_by(2) {
		for x in (0..N).step_by(2) {
			let four = [px[y * N + x], px[y * N + x + 1], px[(y + 1) * N + x], px[(y + 1) * N + x + 1]];
			let n = four.iter().filter(|p| p[3] > 0.).count().max(1) as f32;
			// The cut at the bottom fades out.
			let fade = ((N - y) as f32 / 44.).min(1.);
			let sum = |j: usize| four.iter().map(|p| p[j]).sum::<f32>();
			out.extend([(sum(0) / n).min(255.) as u8, (sum(1) / n).min(255.) as u8, (sum(2) / n).min(255.) as u8, (sum(3) / 4. * fade) as u8]);
		}
	}
	Some((N as u32 / 2, N as u32 / 2, out))
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn the_table_names_every_class_once() {
		for (i, (c, _)) in TABLE.iter().enumerate() {
			assert!(TABLE[..i].iter().all(|(d, _)| d != c), "{c:x} twice");
		}
		for c in crate::orbit::locker::CLASSES {
			assert!(of(c).is_some(), "{c:x} has no pose");
		}
	}

	/// The whole class: every item record of a level's own table that a menu can list has a model on the disc, a pose here, a list
	/// picture of its own and a big one. RAC3_ISO and RAC3_ITEM_RAM (a RAM picture of any level) must be set.
	#[test]
	fn every_item_has_its_own_picture_and_pose() {
		let (Some(iso), Some(ram)) = (std::env::var_os("RAC3_ISO"), std::env::var_os("RAC3_ITEM_RAM").and_then(|p| std::fs::read(p).ok())) else { return };
		let bad = missing(iso.to_str().unwrap(), &ram);
		assert!(bad.is_empty(), "{bad:#?}");
	}
}

/// Items of `ram`'s record table without a model, a pose or a picture of their own (empty = good).
pub fn missing(iso: &str, ram: &[u8]) -> Vec<String> {
	use crate::{modern2_grid as mg, modern2_vendor_page::preview::Reader, pause_root::rd};
	use rac_engine::vendor_page::icon;
	/// Records of the first two games that no level of this disc carries a model for; nothing can give them to the player.
	const DEAD: [u16; 4] = [0x26a, 0x96c, 0xc3, 0x905];
	let Some(t) = mg::find_table(ram) else { return vec!["no item table".into()] };
	let Some(mut reader) = Reader::open(iso) else { return vec!["no disc".into()] };
	let (mut bad, mut seen) = (Vec::new(), std::collections::HashMap::new());
	for i in 1..0xccu32 {
		let rec = t + 0xf0 * i;
		let Some(class) = mg::model_class(ram, rec).filter(|c| rd(ram, rec + 4).is_some_and(|n| n != 0 && n < 0x3000) && !DEAD.contains(c)) else { continue };
		if seen.contains_key(&class) || matches!(class, 0x259 | 0x47) {
			// The pack on Clank's back has no name. The wrench: the class block on the disc is a skeleton without a mesh, and the pages list a
			// record only when it is owned; record 9 is not in any of the four RAM pictures looked at, even with a wrench upgrade (0xc6) [I].
			continue;
		}
		let Some((mut mesh, maps)) = reader.for_page(class, true) else {
			bad.push(format!("item {i:x} class {class:x}: no model"));
			seen.insert(class, Vec::new());
			continue;
		};
		stand(class, &mut mesh);
		if of(class).is_none() {
			bad.push(format!("item {i:x} class {class:x}: no pose"));
		}
		let list = icon::silhouette(&mesh).map(|p| p.2).unwrap_or_default();
		if list.is_empty() || icon::render(&mesh, &maps).is_none() {
			bad.push(format!("item {i:x} class {class:x}: no picture"));
		}
		if let Some((c, _)) = seen.iter().find(|(_, p)| !list.is_empty() && **p == list) {
			bad.push(format!("item {i:x} class {class:x}: the same picture as {c:x}"));
		}
		seen.insert(class, list);
	}
	bad
}
