//! Optional effect palette for the private renderer. Identity comes from pixels, never
//! texture addresses. Extra interpolants are used only by the additive/over shader.
use super::super::gpu::layer_fx::WorldTri;
use rac_formats::level::Texture;
use std::{collections::HashMap, io::Write, path::Path};

#[derive(Default)]
pub(super) struct Palette {
	bank: HashMap<u64, u8>,
	pub detail: u8,
	pub(super) flashes: u8,
	pub(super) observe: bool,
}
impl Palette {
	pub fn read(dir: &Path) -> Option<Self> {
		let mut p = Self::default();
		let src = std::fs::read_to_string(dir.join("action.tsv")).ok()?;
		if !src.starts_with("# light-plates 1\n") && !src.starts_with("# light-plates 1\r\n") {
			return None;
		}
		for row in src.lines().filter(|x| !x.is_empty() && !x.starts_with('#')) {
			let mut s = row.split_ascii_whitespace();
			let tag = s.next()?;
			let v = s.next()?.parse::<u8>().ok()?;
			match tag {
				"detail" => p.detail = v.min(4),
				"observe" => p.observe = v == 1,
				"flashes" => p.flashes = v.min(24),
				_ => {
					p.bank.insert(u64::from_str_radix(tag, 16).ok()?, v);
				}
			}
		}
		Some(p)
	}
}
pub(in crate::viewer) fn enabled() -> bool {
	super::profile().is_some_and(|p| p.action.is_some())
}
pub(in crate::viewer) fn auxiliary(name: &str, stock: &'static str) -> std::borrow::Cow<'static, str> {
	let path = super::profile()
		.filter(|p| p.action.is_some())
		.map(|p| p.dir.join(format!("{name}.wgsl")));
	if let Some(text) = path.and_then(|p| std::fs::read_to_string(p).ok()).filter(|s| !s.is_empty()) {
		return std::borrow::Cow::Owned(text);
	}
	std::borrow::Cow::Borrowed(stock)
}
fn analyse(t: &Texture) -> u8 {
	if t.w <= 2 && t.h <= 2 {
		return 1;
	}
	if t.w < 8 || t.h < 8 || t.w.max(t.h) > 1024 {
		return 0;
	}
	let mut center = [0f32; 3];
	let mut count = [0u32; 3];
	let mut tint = 0;
	for y in 0i32..11 {
		for x in 0i32..11 {
			let i = ((y as usize * (t.h - 1) + 5) / 10) * t.w + (x as usize * (t.w - 1) + 5) / 10;
			let Some(&[r, g, b, a]) = t.rgba.get(i) else { return 0 };
			let m = r.max(g).max(b);
			if a > 40 && m - r.min(g).min(b) > 51 {
				tint += 1;
			}
			let k = match (x - 5) * (x - 5) + (y - 5) * (y - 5) {
				0..=4 => 0,
				5..=18 => 1,
				_ => 2,
			};
			center[k] += f32::from(m) * f32::from(a) / 65025.;
			count[k] += 1;
		}
	}
	let [hub, ring, rim] = std::array::from_fn(|i| center[i] / count[i] as f32);
	if tint > 8 {
		return 7;
	}
	if hub > 0.43 && rim < 0.08 && ring < 0.47 {
		return 2;
	}
	if hub < ring * 0.61 && ring > 0.015 && rim < ring * 0.6 {
		return 3;
	}
	if rim < 0.09 && hub > rim * 2. + 0.008 {
		return 4;
	}
	if rim > 0.33 {
		return 6;
	}
	5
}
fn sample(t: &WorldTri, mark: u8) {
	// In the isolated developer profile only. No raw image data enters the executable.
	let dir = Path::new("plate-samples");
	if !dir.is_dir() {
		return;
	}
	let Ok(mut f) = std::fs::File::options()
		.create_new(true)
		.write(true)
		.open(dir.join(format!("{:016x}.rgba", t.id)))
	else {
		return;
	};
	let texture = &t.tex;
	for word in [
		texture.w as u32,
		texture.h as u32,
		mark as u32,
		u32::from(t.effect) + 2 * u32::from(t.additive),
	] {
		if f.write_all(&word.to_le_bytes()).is_err() {
			return;
		}
	}
	let _ = f.write_all(texture.rgba.as_flattened());
}
pub(in crate::viewer) fn classify(t: &WorldTri) -> u8 {
	let Some(action) = super::profile().and_then(|p| p.action.as_ref()) else {
		return 0;
	};
	let mark = action.bank.get(&t.id).copied().unwrap_or_else(|| analyse(&t.tex));
	if action.observe {
		sample(t, mark);
	}
	mark
}

/// Transform world and local scale together. Some original billboards use ST/Q with a
/// very large Q. Keep their source UV as-is and supply a separate normalized chart.
pub(in crate::viewer) fn plate(t: &WorldTri, mark: u8) -> ([f32; 4], [[f32; 2]; 3]) {
	if mark == 0 || t.replace || (!t.additive && !t.effect) {
		return ([0.; 4], [[0.; 2]; 3]);
	}
	let [a, b, c] = t.pos;
	let len = |p: [f32; 3], q: [f32; 3]| -> f32 {
		let [x, y, z] = std::array::from_fn(|k| p[k] - q[k]);
		x * x + y * y + z * z
	};
	let mut lengths = [len(a, b), len(b, c), len(c, a)];
	lengths.sort_unstable_by(f32::total_cmp);
	let size = lengths[2].sqrt();
	if !size.is_finite() || !(0.00005..2000.).contains(&size) {
		return ([0.; 4], [[0.; 2]; 3]);
	}
	let width = lengths[0].sqrt().max(0.00001);
	let mut uv = t.uv;
	for j in 0..2 {
		let lo = uv[0][j].min(uv[1][j]).min(uv[2][j]);
		let hi = uv[0][j].max(uv[1][j]).max(uv[2][j]);
		if (hi - lo) > 8. && lo.abs() < 0.001 {
			for p in &mut uv {
				p[j] = (p[j] - lo) / (hi - lo);
			}
		}
	}
	let tag = if t.effect { -17. } else { -16. };
	([f32::from(mark), size, (size / width).min(1e4), tag], uv)
}

/// A private art session can record sprite masks and their original chart ranges.
/// No capture directory, vertex data or I/O when the opt-in flag is absent.
pub(in crate::viewer) fn sketch(tris: &[WorldTri], frame: u64) {
	if !super::profile().and_then(|p| p.action.as_ref()).is_some_and(|p| p.observe) || frame > 300 || tris.is_empty() {
		return;
	}
	let dir = Path::new("plate-samples");
	if !dir.is_dir() {
		return;
	}
	let Ok(f) = std::fs::File::options().create_new(true).write(true).open(dir.join(format!("f{frame:04}.tsv"))) else {
		return;
	};
	let mut out = std::io::BufWriter::new(f);
	for t in tris.iter().filter(|t| !t.replace && (t.effect || t.additive)).take(2500) {
		let (l, _) = plate(t, 1);
		let _ = write!(out, "{:016x}\t{}\t{}\t{}\t{:.4}\t{:.3}", t.id, u8::from(t.effect), u8::from(t.additive), u8::from(t.depth), l[1], l[2]);
		for (set, n) in [(t.uv.as_flattened(), 6), (t.col.as_flattened(), 12), (t.pos.as_flattened(), 9)] {
			for v in set.iter().take(n) {
				let _ = write!(out, "\t{v:.5}");
			}
		}
		let _ = writeln!(out);
	}
}
