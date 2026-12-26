//! Fixed finishes of detailed equipment on the turntable. Such a mesh carries no picture place but a code (u 1034.., v -45..-9), which the
//! world's material library looks up in its own tables. The same tables are read here, once, from that library's text, so an item has
//! the colours it has in the player's hand. Without the library (or with another one) nothing changes.
use crate::{level::Texture, mesh::Mesh};
use std::{collections::HashMap, sync::OnceLock};

struct Tables {
	/// (surface, pigment) of every code.
	swatch: Vec<[f32; 2]>,
	pigment: Vec<[f32; 3]>,
	/// Metal, roughness, coat, glow.
	surface: Vec<[f32; 4]>,
	/// Strength and kind of the grain; kinds 11 to 14 run along the local x.
	grain: Vec<[f32; 2]>,
}

fn table<const N: usize>(text: &str, name: &str) -> Option<Vec<[f32; N]>> {
	let from = text.find(&format!("const {name}=array<vec{N}f,"))?;
	let body = &text[from..];
	let body = &body[body.find('(')? + 1..body.find(");")? + 1];
	let rows = body.split("vec").skip(1).map(|row| {
		let mut v = row[row.find('(')? + 1..row.find(')')?].split(',').map(|x| x.trim().parse::<f32>());
		let mut out = [0.; N];
		for o in &mut out {
			*o = v.next()?.ok()?;
		}
		Some(out)
	});
	rows.collect()
}

fn read(text: &str) -> Option<Tables> {
	Some(Tables { swatch: table(text, "EQUIP_SWATCH")?, pigment: table(text, "ARMORY_COLOR")?, surface: table(text, "ARMORY_SURFACE")?, grain: table(text, "ARMORY_GRAIN")? })
}

fn tables() -> Option<&'static Tables> {
	static T: OnceLock<Option<Tables>> = OnceLock::new();
	T.get_or_init(|| {
		let dir = std::env::var_os("RAC_STUDIO_DIR")?;
		let text = std::fs::read_to_string(std::path::Path::new(&dir).join("scene.wgsl")).ok()?;
		let t = read(&text);
		if t.is_none() {
			eprintln!("menu stage: no finish tables in the material library");
		}
		t
	})
	.as_ref()
}

/// Display colour and the stage's own material (2 metal, 3 glowing, 4 matt) of a coded place; None: an ordinary texture place.
pub(super) fn of([u, v]: [f32; 2]) -> Option<([f32; 3], f32)> {
	let x = u - 1024.;
	if !(10.0..45.0).contains(&x) || !(-45.0..-9.0).contains(&v) {
		return None;
	}
	tables()?.finish(x, v)
}

/// Colour (sRGB) and material (as `of`) of a fixed finish, whichever of the two codes it has; None: an ordinary texture place.
pub fn colour(uv: [f32; 2]) -> Option<([u8; 3], u8)> {
	let plated = (260.0..509.0).contains(&uv[0]).then(|| ((uv[0] - 256.) / 8.).round() as usize).and_then(|k| super::style::PLATED.get(k.checked_sub(19)?).copied());
	plated.map(|c| (c, 2)).or_else(|| of(uv).map(|(c, m)| (c.map(|v| (v * 255.).min(255.) as u8), m as u8)))
}

/// The mesh with every coded surface as a small plain texture, for the list pictures (they know only textures).
pub fn plain(mesh: &Mesh, maps: &HashMap<u32, Texture>) -> (Vec<(u32, [u32; 3])>, HashMap<u32, Texture>) {
	const OWN: u32 = 0x2e_0000;
	let mut colours: HashMap<[u8; 3], u32> = HashMap::new();
	let faces = mesh.faces.iter().map(|&(key, f)| {
		let Some(&uv) = mesh.uvs.get(f[0] as usize) else { return (key, f) };
		let Some((c, _)) = colour(uv) else { return (key, f) };
		let n = colours.len() as u32;
		(OWN + *colours.entry(c.map(|v| v & 0xfc)).or_insert(n), f)
	});
	let faces = faces.collect();
	let mut all: HashMap<_, _> = colours.into_iter().map(|([r, g, b], n)| (OWN + n, Texture { w: 1, h: 1, rgba: vec![[r, g, b, 255]] })).collect();
	all.extend(maps.iter().map(|(k, t)| (*k, Texture { w: t.w, h: t.h, rgba: t.rgba.clone() })));
	(faces, all)
}

impl Tables {
	fn finish(&self, x: f32, v: f32) -> Option<([f32; 3], f32)> {
		let index = (x.floor() as i32 - 10) * 35 - v.floor() as i32 - 10;
		let [s, p] = *self.swatch.get(index.clamp(0, self.swatch.len() as i32 - 1) as usize)?;
		let mut c = *self.pigment.get(p as usize)?;
		let [metal, _, coat, glow] = *self.surface.get(s as usize)?;
		let local = |f: f32| ((f - f.floor() - 0.075) / 0.85).clamp(0., 1.);
		let (a, b) = (local(x), local(v));
		let mut lamp = glow;
		match s as u32 {
			46 => (c, lamp) = ([a, b, 0.], 0.41),
			47 => (c, lamp) = ([0., a, b], 0.41),
			48 => (c, lamp) = ([a, 0.096 * a, b], 0.41),
			53 => (c, lamp) = ([a * 0.41, a, b], 0.25),
			54 => (c, lamp) = ([0.013, 0.031, 0.047], 0.12),
			55 => c = c.map(|k| k * b),
			28 => c = [a, b, b * 0.47],
			_ => {}
		}
		let mix = |c: [f32; 3], to: [f32; 3], t: f32| [0, 1, 2].map(|i| c[i] + (to[i] - c[i]) * t);
		match self.grain.get(s as usize).map_or(0, |g| g[1] as u32) {
			11 => c = [0, 1, 2].map(|i| c[i] * ([0.29, 0.37, 0.52][i] + ([1.43, 1.31, 1.19][i] - [0.29, 0.37, 0.52][i]) * a)),
			12 => c = mix(c, [0.34, 0.251, 0.092], a),
			14 => c = mix(c, [0.303, 0.399, 0.052], a),
			_ => {}
		}
		let material = if lamp > 0.2 { 3. } else if metal > 0.45 || coat > 0.6 { 2. } else { 4. };
		let gain = 1. + lamp.min(1.5);
		Some((c.map(|v| (v * gain).max(0.).powf(1. / 2.2).min(1.3)), material))
	}
}

#[cfg(test)]
#[test]
fn a_code_finds_its_pigment() {
	let text = "const EQUIP_SWATCH=array<vec2f,2>(\n vec2f(0.0,1.0),\n vec2f(1.0,0.0));\nconst ARMORY_COLOR=array<vec3f,2>(\n vec3f(1.0,.0,.0),\n vec3f(.0,.25,.0));\nconst ARMORY_SURFACE=array<vec4f,2>(\n vec4f(.9,.3,.1,.0),\n vec4f(.0,.8,.0,1.0));\nconst ARMORY_GRAIN=array<vec2f,2>(\n vec2f(.0,.0),\n vec2f(.0,.0));";
	let t = read(text).unwrap();
	let (c, m) = t.finish(10.5, -9.5).unwrap();
	assert!(c[0] == 0. && (c[1] - 0.25_f32.powf(1. / 2.2)).abs() < 1e-4 && m == 2.);
	assert_eq!(t.finish(10.5, -10.5).unwrap().1, 3.);
}
