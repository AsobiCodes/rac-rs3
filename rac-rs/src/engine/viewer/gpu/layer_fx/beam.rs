//! Optional beam accents for already drawn particle layers. A camera-facing
//! spark can be a pair of very long, thin triangles too. Its light fades out
//! inside the texture. Inferring a full laser from that pair adds two false
//! endpoints, a line and sometimes a hit flash after the real shot expires.
use super::WorldTri;
use rac_formats::level::Texture;

type Point = [f32; 3];

/// Local to a single layer history. WorldTri::id identifies the actual
/// texels, so changing texture packs cannot reuse the previous verdict.
/// A collision only replaces an entry. Never retain the image itself.
#[derive(Default)]
pub struct BeamFilter {
	masks: [Option<(u64, bool)>; 32],
}

fn distance2(a: Point, b: Point) -> f32 {
	(0..3).map(|k| (a[k] - b[k]).powi(2)).sum()
}

/// Look for signal reaching the border of an additive sprite. Use all
/// edges because UVs can be rotated, mirrored or scaled by perspective.
/// Sample at most 128 by 128 even on a large replacement. No scan in
/// the usual case once the texture has been seen by this history.
fn carries_light(tex: &Texture) -> bool {
	let (w, h) = (tex.w, tex.h);
	if w == 0 || h == 0 || w.checked_mul(h) != Some(tex.rgba.len()) {
		return false;
	}
	// Solid colours and tiny masks have no useful interior to compare.
	if w < 8 || h < 8 { return true; }
	let (nx, ny) = (w.min(128), h.min(128));
	let (bx, by) = ((w / 16).max(1), (h / 16).max(1));
	let (mut peak, mut edge) = (0u32, 0u32);
	for j in 0..ny {
		let y = j * (h - 1) / (ny - 1);
		let row = &tex.rgba[y * w..][..w];
		let rim = y < by || y >= h - by;
		for i in 0..nx {
			let x = i * (w - 1) / (nx - 1);
			let [r, g, b, a] = row[x];
			let light = u32::from(r.max(g).max(b)) * u32::from(a);
			peak = peak.max(light);
			if rim || x < bx || x >= w - bx {
				edge = edge.max(light);
				if edge * 8 >= 255 * 255 { return true; }
			}
		}
	}
	// A faint compression fringe must not turn a closed spark into a
	// beam. This gate applies only to extra inferred geometry.
	peak != 0 && edge * 8 >= peak
}

impl BeamFilter {
	fn open(&mut self, t: &WorldTri) -> bool {
		let cache = &mut self.masks[t.id as usize % 32];
		if let Some((id, pass)) = *cache {
			if id == t.id { return pass; }
		}
		let pass = carries_light(&t.tex);
		*cache = Some((t.id, pass));
		if crate::devtune::f32("wfx_dump_lamps", 0.) > 0.5 {
			eprintln!("[wfx beam mask] {:016x} {}x{} carries_light={pass}", t.id, t.tex.w, t.tex.h);
		}
		pass
	}

	/// Return the centre of the short edge and the opposite corner only
	/// for eligible strips. Never modify the submitted layer triangles.
	pub fn span(&mut self, t: &WorldTri) -> Option<(Point, Point)> {
		let mut p = t.pos;
		if !p.iter().flatten().all(|v| v.is_finite() && v.abs() < 16384.) { return None; }
		if distance2(p[0], p[2]) < distance2(p[0], p[1]) { p.swap(1, 2); }
		if distance2(p[1], p[2]) < distance2(p[0], p[1]) { p.swap(0, 2); }
		let a = std::array::from_fn(|k| (p[0][k] + p[1][k]) * 0.5);
		let l = distance2(a, p[2]);
		let w = distance2(p[0], p[1]);
		if !(0.000016..0.36).contains(&w) || !(0.25..6400.).contains(&l) || l <= 49. * w {
			return None;
		}
		self.open(t).then_some((a, p[2]))
	}
}
