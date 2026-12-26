//! Lawns: the light on a reviewed lawn sheet, the planting as a field of the finished grass meshes (external.rs), and the colour
//! the grass takes from the picture that is drawn there. Which sheets grow grass is the pack's own list of ground pictures.
//! A level in warm evening light paints a grey-green sheet under an orange light: the raw sheet alone looks like metal, and texel for
//! texel its drawn colour looks like straw. So the light's own hue is taken out again where it is strong (`Light::even`). The test by
//! picture (`Light::lawn`) lets a listed sheet through that `cover::grass_like` refuses, and names candidates; it never plants alone.
//! Off: RAC_TUNE lawn_rule=0 (the older test only), lawn_tint=0 (grass in the colour of the original sheet), lawn_field=0 (the
//! older thin planting).
use super::*;

/// Least share of green texels, highest interior line and least grain of a lawn sheet (measured over all 26 played maps of R&C3: every
/// lawn, moss and leaf sheet has a line of at most 1.7, the nearest hex tiles, rock and slime 1.9).
const GREEN: f32 = 0.30;
const LINE: f32 = 1.8;
const GRAIN: f32 = 1.5;
/// Blue over green as drawn, at most.
const BLUE: f32 = 0.78;
/// A baked light this much redder than green counts as coloured (evening light).
const WARM: f32 = 1.15;
/// A spot this much redder against green than its sheet in the mean is painted earth.
const PAINTED: f32 = 1.25;
/// Rows of the blades' colour table (`VegU::tint`).
pub(super) const ROWS: usize = 32;

fn on(name: &str) -> bool {
	crate::devtune::f32(name, 1.0) > 0.5
}

/// Per terrain sheet: the mean baked light on its ground faces, weighted by their size (1 = the sheet as it is).
pub(super) struct Light(HashMap<u32, [f32; 3]>);

impl Light {
	pub(super) fn none() -> Self {
		Light(HashMap::new())
	}

	/// The light over a plain-mesh terrain (its vertices are their own colour records); none for terrain fragments (R&C1).
	pub(super) fn seen(scene: &TfView, plain: bool) -> Self {
		if !plain || !on("lawn_rule") {
			return Self::none();
		}
		Self::of(scene.set.iter().zip(scene.cols).map(|(t, c)| (t.near, &c[..])))
	}

	pub(super) fn of<'a>(meshes: impl Iterator<Item = (&'a Mesh, &'a [[f32; 4]])>) -> Self {
		let mut sum: HashMap<u32, ([f32; 3], f32)> = HashMap::new();
		for (m, cols) in meshes.filter(|m| !underlay::screen(m.0)) {
			for &(key, f) in &m.faces {
				let ix = f.map(|i| i as usize);
				if ix.iter().any(|&i| i >= m.positions.len() || i >= cols.len()) {
					continue;
				}
				let [a, b, c] = ix.map(|i| m.positions[i]);
				let d = |v: [f32; 3]| [v[0] - a[0], v[1] - a[1], v[2] - a[2]];
				let n = rac_formats::physics::cross(d(b), d(c));
				let size = rac_formats::physics::length(n);
				if !(size > 1e-6) || n[2].abs() < COS_SLOPE * size {
					continue;
				}
				let s = sum.entry(key & 0xff).or_default();
				for k in 0..3 {
					s.0[k] += size * ix.iter().map(|&i| cols[i][k].min(255.0)).sum::<f32>() / 384.0;
				}
				s.1 += size;
			}
		}
		Light(sum.into_iter().map(|(k, (s, n))| (k, s.map(|v| v / n))).collect())
	}

	/// The light of sheet `tex` where it is coloured (evening light).
	fn warm(&self, tex: u32) -> Option<&[f32; 3]> {
		self.0.get(&tex).filter(|l| l[1] > 1e-3 && l[0] > WARM * l[1])
	}

	/// What the grass tests see of a spot drawn in colour `c` under `shade`. A listed sheet under coloured light is lawn all over (texel
	/// for texel its blue swings across the test and left bare stripes): it counts as grass green, but where the vertex colours paint
	/// it clearly redder than the rest of the sheet (earth).
	pub(super) fn even(&self, tex: u32, c: [f32; 4], shade: [f32; 3]) -> [f32; 4] {
		let Some(l) = self.warm(tex).filter(|l| shade[0] * l[1] < PAINTED * shade[1] * l[0]) else { return c };
		let y = lum([c[0], c[1], c[2]]).max(45.0);
		[0.8 * y, 1.15 * y, 0.5 * y, c[3]]
	}

	/// The shade a blade keeps from the ground: without the hue of a coloured light, as the renderer lights the ground anew.
	pub(super) fn plain(&self, tex: u32, shade: [f32; 3]) -> [f32; 3] {
		let Some(&l) = self.warm(tex) else { return shade };
		let y = lum(l);
		std::array::from_fn(|k| shade[k] * y / l[k].max(0.1))
	}

	/// The lawn rule on the picture `img` of sheet `tex`.
	pub(super) fn lawn(&self, tex: u32, img: &Texture) -> bool {
		let (green, cut, mean) = tex_stats(img);
		if green < GREEN || cut > 0.1 || !self.earthy(tex, mean) {
			return false;
		}
		let (grain, _, line) = cover::detail(img);
		line <= LINE && grain >= GRAIN
	}

	/// Earthy green as drawn: the sheet's mean colour under its light.
	pub(super) fn earthy(&self, tex: u32, mean: [f32; 3]) -> bool {
		let l = self.0.get(&tex).copied().unwrap_or([1.0; 3]);
		mean[2] * l[2] <= BLUE * (mean[1] * l[1]).max(1.0)
	}
}

/// The sheets of `terrain` that look like lawn by their picture: names for the pack's list, never planted by themselves.
pub fn candidates(terrain: &[Mesh], textures: &HashMap<u32, Texture>) -> Vec<u32> {
	let light = Light::of(terrain.iter().map(|m| (m, &m.colours[..])));
	let mut out: Vec<u32> = light.0.keys().copied().filter(|t| textures.get(t).is_some_and(|i| light.lawn(*t, i))).collect();
	out.sort_unstable();
	out
}

/// Whether anything is left to plant after `underlay::select`.
pub fn any(terrain: &[Mesh]) -> bool {
	terrain.iter().any(|m| !underlay::screen(m) && !m.faces.is_empty())
}

/// Whether lawns are planted as a field.
pub(super) fn fields() -> bool {
	crate::looks::get().lawn_field && on("lawn_field")
}

/// The planting of a lawn as a field, for games that ask for it (`Looks::lawn_field`): clumps per m2, blade height, clump radius and
/// the distances of the full and of the last blades.
pub(super) fn field(base: &'static Dens, lush: bool) -> &'static Dens {
	static D: std::sync::OnceLock<[Dens; 2]> = std::sync::OnceLock::new();
	if !fields() {
		return base;
	}
	let t = crate::devtune::f32;
	let d = D.get_or_init(|| {
		[
			Dens { blade_m2: t("lawn_m2_moderate", 7.0), blade_h: (0.08, 0.16), clump_r: 0.27, blade_full: t("lawn_full", 10.0), blade_end: t("lawn_end", 46.0), flower: 0.005, ..MODERATE },
			Dens { blade_m2: t("lawn_m2", 18.0), blade_h: (t("lawn_h0", 0.08), t("lawn_h1", 0.17)), clump_r: 0.27, blade_full: t("lawn_full", 10.0), blade_end: t("lawn_end", 46.0), flower: 0.005, ..LUSH },
		]
	});
	&d[lush as usize]
}

/// The rows of the colour table: which sheet each stands for, and the sheet's own mean colour (0..1).
pub(super) struct Rows(Vec<(u32, [f32; 3])>);

impl Rows {
	pub(super) fn new(spots: &[Spot], textures: &HashMap<u32, &Texture>) -> Self {
		let mut n: HashMap<u32, usize> = HashMap::new();
		for s in spots {
			*n.entry(s.tex).or_default() += 1;
		}
		let mut list: Vec<_> = n.into_iter().filter_map(|(t, n)| Some((n, t, tex_stats(textures.get(&t)?).2.map(|c| c / 255.0)))).collect();
		list.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
		list.truncate(ROWS);
		Rows(list.into_iter().map(|(_, t, c)| (t, c)).collect())
	}

	/// What an instance carries for sheet `tex`: minus the row number from 1, 0 without a row.
	pub(super) fn mark(&self, tex: u32) -> f32 {
		self.0.iter().position(|r| r.0 == tex).map_or(0.0, |i| -(i as f32 + 1.0))
	}

	/// The factors from the original sheet to the drawn one (`drawn`: its mean colour, None = the original is drawn).
	pub(super) fn table(&self, drawn: impl Fn(u32) -> Option<[f32; 3]>) -> [[f32; 4]; ROWS] {
		let mut out = [[1.0; 4]; ROWS];
		if on("lawn_tint") {
			let paint = [("lawn_r", 1.0), ("lawn_g", 1.0), ("lawn_b", 1.0)].map(|(n, v)| crate::devtune::f32(n, v));
			for (o, (tex, own)) in out.iter_mut().zip(&self.0) {
				if let Some(c) = drawn(*tex) {
					*o = std::array::from_fn(|k| if k < 3 { (c[k] / own[k].max(0.02)).clamp(0.2, 4.0) * paint[k] } else { 1.0 });
				}
			}
		}
		out
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	/// An evening light over a grey-green sheet: straw as drawn, green again without the light's hue; a neutral light changes nothing.
	#[test]
	fn warm_light_is_taken_out() {
		let l = Light([(1, [1.33, 1.05, 0.72]), (2, [0.8, 0.82, 0.6])].into());
		let c = [77.0 * 1.33, 88.0 * 1.05, 70.0 * 0.72, 255.0];
		assert!(green(l.even(1, c, [1.33, 1.05, 0.72])));
		assert_eq!(l.even(1, c, [1.33, 0.7, 0.5]), c, "painted earth");
		assert_eq!(l.even(2, c, [1.0; 3]), c);
		assert!(l.earthy(1, [77.0, 93.0, 77.0]) && !Light(HashMap::new()).earthy(1, [77.0, 93.0, 77.0]));
	}
}
