//! Fine structure of all waters (R3-WATER-LOWRES-ALL): two layers more in the shared flow pictures, 1024 points a side, out of the
//! picture files `fine/*.png`, and `brine_map` with them. The text itself is `host26_40/water_fine.wgsl` (the lake and the open sea of
//! the fast renderer take it there), so every water of the game reads the same waves. A file of the same name in the folder `water`
//! beside the installed look data goes before the built-in one (texture packs). Off: `RAC_WATER_FINE=0`.
use scene_winner::water_fine::{TEXT, on};

const SIDE: usize = 1024;
const OLD: usize = 512;
const LAYERS: usize = 9;

fn picture(name: &str, built_in: &[u8]) -> Option<Vec<u8>> {
	let own = std::env::var_os("RAC_STUDIO_DIR").and_then(|d| std::fs::read(std::path::Path::new(&d).parent()?.join("water").join(name)).ok());
	for file in own.iter().map(Vec::as_slice).chain([built_in]) {
		match crate::texpack::png::load(file) {
			Ok(i) if i.w as usize == SIDE && i.h as usize == SIDE => return i.levels.into_iter().next(),
			Ok(i) => eprintln!("water: {name} is {} x {}, 1024 x 1024 wanted", i.w, i.h),
			Err(e) => eprintln!("water: {name}: {e}"),
		}
	}
	None
}

/// Slope and light of `rgb`, the foam channel of `foam` as alpha.
fn layer(rgb: &[u8], foam: &[u8], channel: usize) -> Vec<u8> {
	rgb.chunks_exact(4).zip(foam.chunks_exact(4)).flat_map(|(a, b)| [a[0], a[1], a[2], b[channel]]).collect()
}

/// All smaller steps behind the first one.
fn steps(mut out: Vec<u8>, side: usize) -> Vec<u8> {
	let (mut from, mut n) = (0, side);
	while n > 1 {
		let h = n / 2;
		for y in 0..h {
			for x in 0..h {
				let at = |i: usize, j: usize, c: usize| out[from + ((2 * y + j) * n + 2 * x + i) * 4 + c] as u32;
				let v: [u8; 4] = std::array::from_fn(|c| ((at(0, 0, c) + at(1, 0, c) + at(0, 1, c) + at(1, 1, c) + 2) / 4) as u8);
				out.extend_from_slice(&v);
			}
		}
		from += n * n * 4;
		n = h;
	}
	out
}

/// A 512 layer at twice the size: every point lies between four old ones, so it reads as before.
fn double(old: &[u8]) -> Vec<u8> {
	let mut out = Vec::with_capacity(SIDE * SIDE * 4);
	let near = |v: usize| (v / 2, if v % 2 == 0 { (v / 2 + OLD - 1) % OLD } else { (v / 2 + 1) % OLD });
	for y in 0..SIDE {
		let (a, b) = near(y);
		for x in 0..SIDE {
			let (c, d) = near(x);
			for k in 0..4 {
				let p = |j: usize, i: usize| old[(j * OLD + i) * 4 + k] as u32;
				out.push(((9 * p(a, c) + 3 * (p(a, d) + p(b, c)) + p(b, d) + 8) / 16) as u8);
			}
		}
	}
	out
}

/// The seven old layers at twice their size and the two new ones, layer after layer, each with its smaller steps.
/// None = the old set, and `brine` keeps the old text.
pub(super) fn maps(old: &[u8]) -> Option<Vec<u8>> {
	if !on() { return None; }
	let broad = picture("ripples_broad.png", include_bytes!("fine/ripples_broad.png"))?;
	let small = picture("ripples_fine.png", include_bytes!("fine/ripples_fine.png"))?;
	let foam = picture("foam.png", include_bytes!("fine/foam.png"))?;
	let mut all = Vec::with_capacity(LAYERS * SIDE * SIDE * 4 * 4 / 3 + 64);
	// `currents.bin` goes size after size, all layers of one size together. Here: layer after layer (`LayerMajor`).
	let layers = LAYERS - 2;
	for l in 0..layers {
		let (mut at, mut n) = (0, OLD);
		while n > 0 {
			let one = &old[at + l * n * n * 4..][..n * n * 4];
			if n == OLD { all.extend(double(one)); }
			all.extend_from_slice(one);
			at += layers * n * n * 4;
			n /= 2;
		}
	}
	for l in [layer(&broad, &foam, 0), layer(&small, &foam, 1)] { all.extend(steps(l, SIDE)); }
	eprintln!("water: fine ripples, light net and foam ready");
	Some(all)
}

/// The text of `liquid_rays.wgsl`, the reflections by hardware rays of all waters, slime and lava of this pass and of the shoreline.
/// RAC_TUNE water_beside=0 (read when the shaders are made): a place hidden behind a plant or a pole takes the room table's colour again.
pub(in crate::viewer) fn rays() -> String {
	let on = crate::devtune::f32("water_beside", 1.) > 0.5;
	include_str!("liquid_rays.wgsl").replace("LIQ_BESIDE:bool=true", if on { "LIQ_BESIDE:bool=true" } else { "LIQ_BESIDE:bool=false" })
}

/// The text of `currents.wgsl` (or its first part) for the set in use.
pub(in crate::viewer) fn brine(text: &str) -> String {
	let text = text.replace("\r\n", "\n");
	if !on() { return text.replace("+FLOW_STEP, 0., 10.)", ", 0., 9.)"); }
	let mut s = text.replace("FLOW_STEP", "1.").replace("fn brine_map(", "fn brine_broad(");
	s.push_str(&TEXT.replace("FINE_MAP", "flow_chart").replace("FINE_WRAP", "flow_repeat"));
	s.push_str(r#"
fn brine_map(p: vec2f, t: f32, fp: f32, icy: bool) -> vec4f {
    let old = brine_broad(p,t,fp,icy);
    let fine = waterFine(p,t,fp*flow_view.z,fp,flow_view.xy);
    let calm = select(1.,.6,icy);
    return vec4f(old.xy+fine.slope*calm, .4*old.z+.34*calm*(min(fine.net,3.)-1.), old.w*(.2+2.4*fine.lace));
}
"#);
	s
}
