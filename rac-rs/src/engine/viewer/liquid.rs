//! One material for every weapon: a liquid behind glass, calculated in the shader (`liquid/liquid.wgsl`): streams in three depths, bubbles,
//! mist, frost from the frame inwards, clean glass on top. A pack names the weapon classes and which lit window of the body it is (`Dress`);
//! the faces are found on the installed body itself: they glow on its page and lie in that part of the weapon. No picture is read for the look.
//! Used by the big weapon change (`levelup`) and by the weapon in the hand (`studio/winner/crowd.rs`, style `body_page::LIQUID`).
use super::studio::body_page;
use rac_formats::level::Texture;
use rac_formats::mobies::KEY_MASK;
use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

/// Colours are linear light; `deep` far inside, `body` the streams, `pale` their crests, bubbles and the rim.
pub struct Look {
	pub deep: [f32; 3],
	pub body: [f32; 3],
	pub pale: [f32; 3],
	/// How fast it flows, and how fine the streams are (1 = about four across the window's long side).
	pub speed: f32,
	pub fine: f32,
	/// Share of the places with a bubble; frost and cold mist: 0 = none.
	pub bubbles: f32,
	pub frost: f32,
	pub mist: f32,
	/// How far one sees into it, in lengths of the window.
	pub depth: f32,
	pub light: f32,
	/// How much of the lamps' white mirror picture lies on the glass: 1 = clean glass, less where it would wash the colour out.
	pub shine: f32,
	/// What else it is, 0 to 1 each (liquid.wgsl `lq_own`): crusted melt, space with stars, thick slime, plasma. Melt and plasma together: white in the thin middle of the cracks.
	pub own: [f32; 4],
}

/// Which window of which weapon. `part`: from, to in shares of the weapon's box: x to the muzzle, y to the left, z up.
#[derive(Clone, Copy)]
pub struct Dress {
	/// The model's number (the big weapon change); in play the drawn class can be an address, there `body`, the shape's own name, tells.
	pub class: u32,
	pub body: u64,
	pub look: &'static Look,
	pub part: [[f32; 2]; 3],
	/// A window that is painted on the page and not lit: its colour there. None = only lit places are the window.
	pub paint: Option<[u8; 3]>,
}

pub const ANYWHERE: [f32; 2] = [-0.01, 1.01];
/// A page's glow from here on is a lit window (of 255).
const LIT: u8 = 50;

static WORN: RwLock<&'static [Dress]> = RwLock::new(&[]);
/// The looks that are worn, by address: their place + 1 is the number in the shader.
static LOOKS: OnceLock<Vec<&'static Look>> = OnceLock::new();

/// Once, before the first shader is made. Never called = no such surface anywhere.
pub fn wear(list: &'static [Dress]) {
	*WORN.write().unwrap_or_else(|e| e.into_inner()) = list;
	LOOKS.get_or_init(|| {
		let mut v: Vec<&'static Look> = Vec::new();
		for d in list {
			if !v.iter().any(|l| std::ptr::eq(*l, d.look)) {
				v.push(d.look);
			}
		}
		v
	});
}

fn looks() -> &'static [&'static Look] {
	LOOKS.get().map_or(&[], |v| v.as_slice())
}

impl Dress {
	fn fits(&self, class: u32, body: u64) -> bool {
		self.class == class || self.body == body
	}
}

/// `body` 0 = not known.
pub fn worn(class: u32, body: u64) -> bool {
	WORN.read().is_ok_and(|w| w.iter().any(|d| d.fits(class, body)))
}

/// The mesh's own axes to the weapon's (x to the muzzle, y left, z up).
pub fn frame([x, y, z]: [f32; 3]) -> [f32; 3] {
	[-y, -z, x]
}

/// The lit window of one body.
#[derive(Clone, Copy, Debug)]
pub struct Fill {
	/// 1 = the first look.
	pub look: u32,
	/// The liquid's corner and its longest side, in the weapon's axes: places in it are (p - at) / size.
	pub at: [f32; 3],
	pub size: f32,
	part: [[f32; 2]; 3],
	paint: Option<[u8; 3]>,
}

/// Is this place of the page painted in the window's colour, whatever its brightness?
fn painted(c: [u8; 4], paint: Option<[u8; 3]>) -> bool {
	paint.is_some_and(|p| {
		let (a, b): ([f32; 3], [f32; 3]) = (std::array::from_fn(|k| c[k].into()), p.map(f32::from));
		let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
		dot(a, a) > 1600. && dot(a, b) > 0.95 * (dot(a, a) * dot(b, b)).sqrt()
	})
}

/// How much this place of the page is window, of 255.
fn glow(page: &Texture, uv: [f32; 2], paint: Option<[u8; 3]>) -> u8 {
	let x = (uv[0] - (uv[0] - 0.0005).floor()).clamp(0., 1.);
	let at = |v: f32, n: usize| ((v * n as f32) as usize).min(n.max(1) - 1);
	if page.rgba.get(at(uv[1], page.h) * page.w + at(x, page.w)).is_some_and(|&c| painted(c, paint)) {
		return 255;
	}
	page.rgba.get(at(uv[1] + 0.5, page.h) * page.w + at(x, page.w)).map_or(0, |c| c[2])
}

/// Does this face show some of a lit window?
fn lit(page: &Texture, uv: [[f32; 2]; 3], paint: Option<[u8; 3]>) -> bool {
	const AT: [[f32; 3]; 7] = [[0.34, 0.33, 0.33], [0.8, 0.1, 0.1], [0.1, 0.8, 0.1], [0.1, 0.1, 0.8], [0.45, 0.45, 0.1], [0.1, 0.45, 0.45], [0.45, 0.1, 0.45]];
	uv.iter().all(|&p| body_page::on_page(p)) && AT.iter().filter(|w| glow(page, std::array::from_fn(|k| (0..3).map(|i| w[i] * uv[i][k]).sum()), paint) > LIT).count() >= 2
}

/// How far from the border the page still tells (`Fill::rim`), in lengths of the window.
const RIM: f32 = 0.2;

#[cfg(feature = "scene-winner")]
mod patch;
mod prime;
#[cfg(feature = "scene-winner")]
pub(in crate::viewer) use prime::selection::marked;

fn rim_value(q: [f32; 3], border: &[[[f32; 3]; 2]]) -> u8 {
	rim_byte(border.iter().map(|&e| Edge::new(e).distance(q)))
}

fn rim_byte(distances: impl Iterator<Item = f32>) -> u8 {
	let far = distances.fold(f32::MAX, f32::min).sqrt();
	(255. * (1. - far / RIM).clamp(0., 1.)) as u8
}

// Keep the original denominator and division. Multiplying by the reciprocal
// can change the final byte near the border.
struct Edge {
	a: [f32; 3],
	d: [f32; 3],
	denominator: f32,
}

impl Edge {
	#[inline]
	fn dot(a: [f32; 3], b: [f32; 3]) -> f32 { a[0] * b[0] + a[1] * b[1] + a[2] * b[2] }

	#[inline]
	fn new([a, b]: [[f32; 3]; 2]) -> Self {
		let d = std::array::from_fn(|k| b[k] - a[k]);
		Self { a, d, denominator: Self::dot(d, d).max(1e-12) }
	}

	#[inline]
	fn distance(&self, q: [f32; 3]) -> f32 {
		let e = std::array::from_fn(|k| q[k] - self.a[k]);
		let t = (Self::dot(self.d, e) / self.denominator).clamp(0., 1.);
		let r = std::array::from_fn(|k| e[k] - t * self.d[k]);
		Self::dot(r, r)
	}
}

/// The two weapons of the big change: their pages get the border (`Fill::rim`) before they are loaded.
pub fn prepare(name: (u32, u64), points: &[[f32; 3]], uvs: &[[f32; 2]], faces: &[(u32, [u32; 3])], textures: &mut HashMap<u32, Texture>) {
	let Some(f) = worn(name.0, name.1).then(|| Fill::find(name, points, uvs, faces, textures)).flatten() else { return };
	for (&key, t) in textures.iter_mut().filter(|(_, t)| t.w > 0 && t.h == 2 * t.w && t.rgba.len() == 2 * t.w * t.w) {
		let n = t.w * t.w;
		let mut low = t.rgba[n..].to_vec();
		f.rim(points, uvs, faces, t, key & KEY_MASK, &mut low, t.w, t.w / 1024);
		t.rgba[n..].copy_from_slice(&low);
	}
}

/// A colour's fourth number from here on = a corner of a liquid window: its look on top, the place in the liquid in the first three.
pub const MARK: f32 = 4096.;

/// The menu's turntable (`ui/stage3`): the window's faces get corners of their own that carry the place in the liquid, before anything
/// turns the mesh. Also the border (`Fill::rim`).
pub fn mark(class: u32, mesh: &mut rac_formats::mesh::Mesh, textures: &mut HashMap<u32, Texture>) {
	let name = (class, 0);
	if !worn(class, 0) {
		return;
	}
	let Some(f) = Fill::find(name, &mesh.positions, &mesh.uvs, &mesh.faces, textures) else { return };
	prepare(name, &mesh.positions, &mesh.uvs, &mesh.faces, textures);
	mesh.colours.resize(mesh.positions.len(), [128.; 4]);
	let mut own: HashMap<u32, u32> = HashMap::new();
	for (key, face) in &mut mesh.faces {
		let (Some(p), Some(uv)) = (corners(&mesh.positions, *face), corners(&mesh.uvs, *face)) else { continue };
		if !textures.get(&(*key & KEY_MASK)).is_some_and(|t| f.takes(t, uv, p.map(frame))) {
			continue;
		}
		for i in face {
			*i = *own.entry(*i).or_insert_with(|| {
				let k = *i as usize;
				let q = f.place(frame(mesh.positions[k]));
				mesh.positions.push(mesh.positions[k]);
				mesh.uvs.push(mesh.uvs[k]);
				if let Some(&n) = mesh.normals.get(k) {
					mesh.normals.push(n);
				}
				mesh.colours.push([q[0], q[1], q[2], MARK + f.look as f32]);
				mesh.positions.len() as u32 - 1
			});
		}
	}
}

fn corners<const N: usize>(all: &[[f32; N]], face: [u32; 3]) -> Option<[[f32; N]; 3]> {
	Some([*all.get(face[0] as usize)?, *all.get(face[1] as usize)?, *all.get(face[2] as usize)?])
}

fn middle(p: [[f32; 3]; 3]) -> [f32; 3] {
	std::array::from_fn(|k| (p[0][k] + p[1][k] + p[2][k]) / 3.)
}

impl Fill {
	/// The window of this body, if its class wears one and its page is there. `points`: the mesh's own.
	pub fn find(name: (u32, u64), points: &[[f32; 3]], uvs: &[[f32; 2]], faces: &[(u32, [u32; 3])], textures: &impl crate::viewer::gpu::plan64::TextureSet) -> Option<Self> {
		Self::find_marked(name, points, uvs, faces, textures, None)
	}

	/// Optional face indices belong to this immutable mesh and texture set.
	pub(in crate::viewer) fn find_marked((class, body): (u32, u64), points: &[[f32; 3]], uvs: &[[f32; 2]], faces: &[(u32, [u32; 3])], textures: &impl crate::viewer::gpu::plan64::TextureSet, selected: Option<&mut Vec<u32>>) -> Option<Self> {
		let d = *WORN.read().ok()?.iter().find(|d| d.fits(class, body))?;
		Self::find_dressed(d, (class, body), points, uvs, faces, textures, selected)
	}

	fn find_dressed(d: Dress, (class, body): (u32, u64), points: &[[f32; 3]], uvs: &[[f32; 2]], faces: &[(u32, [u32; 3])], textures: &impl crate::viewer::gpu::plan64::TextureSet, selected: Option<&mut Vec<u32>>) -> Option<Self> {
		let look = looks().iter().position(|l| std::ptr::eq(*l, d.look))? as u32 + 1;
		let ends = |p: &mut dyn Iterator<Item = [f32; 3]>| p.fold(([f32::MAX; 3], [f32::MIN; 3]), |(a, b), p| (std::array::from_fn(|k| a[k].min(p[k])), std::array::from_fn(|k| b[k].max(p[k]))));
		let prime = selected.is_some() && crate::devtune::f32("rim_prime", 0.) > 0.5;
		let (lo, hi) = if prime { prime::limits(points, faces) } else {
			ends(&mut faces.iter().flat_map(|f| f.1).filter_map(|i| points.get(i as usize)).map(|&p| frame(p)))
		};
		let part = std::array::from_fn(|k| d.part[k].map(|s| lo[k] + s * (hi[k] - lo[k])));
		let mut f = Self { look, at: [0.; 3], size: 1., part, paint: d.paint };
		let mut n = 0;
		let accepted = |&(key, t): &(u32, [u32; 3])| {
			let p = [frame(*points.get(t[0] as usize)?), frame(*points.get(t[1] as usize)?), frame(*points.get(t[2] as usize)?)];
			if prime {
				let m = middle(p);
				if !(0..3).all(|k| (part[k][0]..=part[k][1]).contains(&m[k])) { return None; }
				let uv = corners(uvs, t)?;
				return lit(textures.get(&(key & KEY_MASK))?, uv, f.paint).then_some(p);
			}
			let uv = [*uvs.get(t[0] as usize)?, *uvs.get(t[1] as usize)?, *uvs.get(t[2] as usize)?];
			f.takes(textures.get(&(key & KEY_MASK))?, uv, p).then_some(p)
		};
		let (a, b) = if let Some(selected) = selected {
			use rayon::prelude::*;
			// Only the independent tests run in parallel. Merge accepted
			// indices and fold the bounds in the same order as the mesh.
			let rows: Vec<_> = faces.par_iter().enumerate().with_min_len(1024)
				.filter_map(|(i, face)| accepted(face).map(|p| (i, p))).collect();
			n = rows.len();
			selected.extend(rows.iter().map(|&(i, _)| i as u32));
			ends(&mut rows.into_iter().flat_map(|(_, p)| p))
		} else {
			ends(&mut faces.iter().filter_map(accepted).inspect(|_| n += 1).flatten())
		};
		if n == 0 {
			return None;
		}
		f.at = a;
		f.size = (0..3).map(|k| b[k] - a[k]).fold(1e-4, f32::max);
		let share = |p: [f32; 3]| -> [f32; 3] { std::array::from_fn(|k| (p[k] - lo[k]) / (hi[k] - lo[k]).max(1e-6)) };
		eprintln!("liquid: class {class:04x} body {body:016x} look {look}: {n} of {} faces, {:.2?} to {:.2?} of the body, at {:.4?}, long side {:.4}", faces.len(), share(a), share(b), f.at, f.size);
		Some(f)
	}

	/// Is this face (weapon's axes) one of the window's?
	pub fn takes(&self, page: &Texture, uv: [[f32; 2]; 3], p: [[f32; 3]; 3]) -> bool {
		let m = middle(p);
		(0..3).all(|k| (self.part[k][0]..=self.part[k][1]).contains(&m[k])) && lit(page, uv, self.paint)
	}

	/// Writes into the page how near the window's border is (its metal, which a lit place does not use; 255 = at the border, 0 = `RIM` or
	/// more away), so that frost can grow from all sides of the frame. `data`: the companion, `w` wide and high; every `step`th place is asked.
	pub fn rim(&self, points: &[[f32; 3]], uvs: &[[f32; 2]], faces: &[(u32, [u32; 3])], page: &Texture, key: u32, data: &mut [[u8; 4]], w: usize, step: usize) {
		let step = step.max(1);
		if w == 0 || data.len() < w * w {
			return;
		}
		let _ = self.rim_cells(points, uvs, faces, page, key, w, step, None, |x, y, q, border| {
			let v = rim_value(q, border);
			for ty in y * step..((y + 1) * step).min(w) {
				for tx in x * step..((x + 1) * step).min(w) {
					let t = &mut data[ty * w + tx];
					if page.rgba.get(ty * w + tx).is_some_and(|&c| painted(c, self.paint)) {
						t[2] = 255;
					}
					if t[2] > LIT / 2 {
						t[1] = v;
					}
				}
			}
		});
	}

	/// Visit in mesh order. The companion bank can delay the distance computation
	/// until the final face covering a cell is known.
	fn rim_cells(&self, points: &[[f32; 3]], uvs: &[[f32; 2]], faces: &[(u32, [u32; 3])], page: &Texture,
		key: u32, w: usize, step: usize, selected: Option<&[u32]>, mut visit: impl FnMut(usize, usize, [f32; 3], &[[[f32; 3]; 2]])) -> Vec<[[f32; 3]; 2]> {
		let sample = |&(k, t): &(u32, [u32; 3])| {
			if k & KEY_MASK != key { return None; }
			let p = [frame(*points.get(t[0] as usize)?), frame(*points.get(t[1] as usize)?), frame(*points.get(t[2] as usize)?)];
			let uv = [*uvs.get(t[0] as usize)?, *uvs.get(t[1] as usize)?, *uvs.get(t[2] as usize)?];
			(selected.is_some() || self.takes(page, uv, p)).then(|| (p.map(|p| self.place(p)), uv))
		};
		let mine: Vec<_> = match selected {
			Some(ids) => ids.iter().filter_map(|&i| sample(&faces[i as usize])).collect(),
			None => faces.iter().filter_map(sample).collect(),
		};
		// An edge that only one of these faces has is the border.
		let weld = |p: [f32; 3]| p.map(|v| (v * 4096.).round() as i32);
		let mut edges: HashMap<[[i32; 3]; 2], (u32, [[f32; 3]; 2])> = HashMap::new();
		for (p, _) in &mine {
			for k in 0..3 {
				let e = [p[k], p[(k + 1) % 3]];
				let mut name = e.map(weld);
				name.sort_unstable();
				edges.entry(name).or_insert((0, e)).0 += 1;
			}
		}
		let border: Vec<[[f32; 3]; 2]> = edges.into_values().filter(|e| e.0 == 1).map(|e| e.1).collect();
		if border.is_empty() {
			return border;
		}
		for (p, uv) in &mine {
			let x0 = (uv[0][0].min(uv[1][0]).min(uv[2][0]) - 0.0005).floor();
			let at = uv.map(|c| [(c[0] - x0) * w as f32, c[1] * w as f32 * 2.]);
			let area = (at[1][0] - at[0][0]) * (at[2][1] - at[0][1]) - (at[2][0] - at[0][0]) * (at[1][1] - at[0][1]);
			if area.abs() < 1e-6 {
				continue;
			}
			let ends = |k: usize| {
				let (a, b) = at.iter().fold((f32::MAX, 0f32), |(a, b), c| (a.min(c[k]), b.max(c[k])));
				((a.max(0.) as usize / step).saturating_sub(1), ((b as usize / step) + 1).min((w - 1) / step))
			};
			let (xs, ys) = (ends(0), ends(1));
			let slack = 1.5 * step as f32 * at.iter().zip(at.iter().cycle().skip(1)).map(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1])).fold(0., f32::max) / area.abs();
			for y in ys.0..=ys.1 {
				for x in xs.0..=xs.1 {
					let c = [(x as f32 + 0.5) * step as f32, (y as f32 + 0.5) * step as f32];
					let b1 = ((c[0] - at[0][0]) * (at[2][1] - at[0][1]) - (at[2][0] - at[0][0]) * (c[1] - at[0][1])) / area;
					let b2 = ((at[1][0] - at[0][0]) * (c[1] - at[0][1]) - (c[0] - at[0][0]) * (at[1][1] - at[0][1])) / area;
					if b1.min(b2).min(1. - b1 - b2) < -slack {
						continue;
					}
					let q: [f32; 3] = std::array::from_fn(|k| p[0][k] + b1 * (p[1][k] - p[0][k]) + b2 * (p[2][k] - p[0][k]));
					visit(x, y, q, &border);
				}
			}
		}
		border
	}

	/// The place in the liquid, about 0 to 1.
	pub fn place(&self, p: [f32; 3]) -> [f32; 3] {
		std::array::from_fn(|k| (p[k] - self.at[k]) / self.size)
	}
}

/// The turn from the weapon's axes to the world as the first three numbers of a quaternion whose fourth is not negative. `rows`: the
/// mesh's own axes to the world, any even stretch. Also that stretch.
pub fn turn(rows: &[[f32; 3]; 3]) -> ([f32; 3], f32) {
	// Columns: where the weapon's x, y, z point to in the world (`frame` the other way round).
	let col = |k: usize, s: f32| -> [f32; 3] { std::array::from_fn(|r| rows[r][k] * s) };
	let c = [col(1, -1.), col(2, -1.), col(0, 1.)];
	let l = c.map(|v| v.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-9));
	let m = |r: usize, k: usize| c[k][r] / l[k];
	let (a, b, d) = (m(0, 0), m(1, 1), m(2, 2));
	let near = |v: f32| v.max(0.).sqrt() * 0.5;
	let w = near(1. + a + b + d);
	let q = if w > 0.1 {
		[(m(2, 1) - m(1, 2)) / (4. * w), (m(0, 2) - m(2, 0)) / (4. * w), (m(1, 0) - m(0, 1)) / (4. * w)]
	} else {
		let (x, y, z) = (near(1. + a - b - d), near(1. - a + b - d), near(1. - a - b + d));
		let (x, y, z, w) = if x >= y && x >= z {
			(x, (m(0, 1) + m(1, 0)) / (4. * x), (m(0, 2) + m(2, 0)) / (4. * x), (m(2, 1) - m(1, 2)) / (4. * x))
		} else if y >= z {
			((m(0, 1) + m(1, 0)) / (4. * y), y, (m(1, 2) + m(2, 1)) / (4. * y), (m(0, 2) - m(2, 0)) / (4. * y))
		} else {
			((m(0, 2) + m(2, 0)) / (4. * z), (m(1, 2) + m(2, 1)) / (4. * z), z, (m(1, 0) - m(0, 1)) / (4. * z))
		};
		if w < 0. { [-x, -y, -z] } else { [x, y, z] }
	};
	(q, l[0])
}

/// The shader part both renderers put behind their own text: the table of the looks and the material.
pub fn source() -> String {
	use std::fmt::Write;
	let v = |c: [f32; 3]| format!("vec3f({:?},{:?},{:?})", c[0], c[1], c[2]);
	let mut s = String::from("\nstruct LqLook { deep: vec3f, body: vec3f, pale: vec3f, speed: f32, fine: f32, bubbles: f32, frost: f32, mist: f32, depth: f32, light: f32, shine: f32, own: vec4f }\nfn lq_look(k: u32) -> LqLook {\n    switch k {\n");
	let none = Look { deep: [0.; 3], body: [0.; 3], pale: [0.; 3], speed: 0., fine: 1., bubbles: 0., frost: 0., mist: 0., depth: 1., light: 0., shine: 1., own: [0.; 4] };
	let mut line = |case: String, l: &Look| {
		let _ = writeln!(s, "        {case}: {{ return LqLook({}, {}, {}, {:?}, {:?}, {:?}, {:?}, {:?}, {:?}, {:?}, {:?}, vec4f({:?},{:?},{:?},{:?})); }}", v(l.deep), v(l.body), v(l.pale), l.speed, l.fine, l.bubbles, l.frost, l.mist, l.depth, l.light, l.shine, l.own[0], l.own[1], l.own[2], l.own[3]);
	};
	for (i, l) in looks().iter().enumerate() {
		line(format!("case {}u", i + 1), l);
	}
	line("default".into(), &none);
	s.push_str("    }\n}\n");
	s.push_str(include_str!("liquid/liquid.wgsl"));
	crate::devtune::wgsl("liquid", s.into()).into_owned()
}

#[cfg(test)]
mod tests {
	#[test]
	fn the_turn_is_the_matrix() {
		for (a, b) in [(0.3f32, 1.1f32), (2.9, -2.), (-1.7, 3.1)] {
			let (s, c, t, d) = (a.sin(), a.cos(), b.sin(), b.cos());
			let rows = [[c * d, -s, c * t], [s * d, c, s * t], [-t, 0., d]].map(|r: [f32; 3]| r.map(|x| x * 2.));
			let (q, size) = super::turn(&rows);
			let w = (1. - q.iter().map(|x| x * x).sum::<f32>()).max(0.).sqrt();
			let cross = |a: [f32; 3], b: [f32; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
			for p in [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]] {
				let f = super::frame(p);
				let i = cross(q, f);
				let j = cross(q, [i[0] + w * f[0], i[1] + w * f[1], i[2] + w * f[2]]);
				for r in 0..3 {
					let want: f32 = (0..3).map(|k| rows[r][k] * p[k]).sum();
					assert!(((f[r] + 2. * j[r]) * size - want).abs() < 1e-3);
				}
			}
		}
	}
}
