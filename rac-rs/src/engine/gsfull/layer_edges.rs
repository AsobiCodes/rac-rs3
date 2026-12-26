//! The GS CLAMP mode of a captured world layer. The native draw samples every layer texture with a repeating sampler. The game slides a
//! picture ONCE along a strip by moving its coordinates from past 1 to below 0 with CLAMP on (the wrench's swing: v 1.94 to about -1 in
//! 27 fields, 0.077 a field): repeated, the picture came in before the swing and went through a second time after it. So a triangle whose
//! clamped coordinate leaves 0..1 is cut at the outer texels' middles, and the pieces outside keep the outer texel's coordinate: exactly
//! what CLAMP / REGION_CLAMP show, for any sampler and every later pass. RAC_TUNE edge_clamp (1 = on).
use super::fx_native::WVert;
use super::layer_tris::LayerVert;

pub fn on() -> bool {
	crate::devtune::f32("edge_clamp", 1.) > 0.5
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Corner {
	v: LayerVert,
	w: Option<WVert>,
}

/// The first and last coordinate of one axis (texel middles) under its wrap mode; None = the axis repeats.
fn range(mode: u64, min: u64, max: u64, size: f32) -> Option<[f32; 2]> {
	let r = match mode & 3 {
		1 => [0.5 / size, 1. - 0.5 / size],
		2 => [(min as f32 + 0.5) / size, (max as f32 + 0.5) / size],
		_ => return None,
	};
	(r[0] <= r[1]).then_some(r)
}

/// The corner at coordinate `at` of `axis` on the edge a-b. Both triangles of an edge get the same corner: the lower end always leads.
fn cut(a: Corner, b: Corner, axis: usize, at: f32, z: f32) -> Corner {
	let (a, b) = if a.v.uv[axis] <= b.v.uv[axis] { (a, b) } else { (b, a) };
	let t = ((at - a.v.uv[axis]) / (b.v.uv[axis] - a.v.uv[axis])).clamp(0., 1.);
	let mix = |x: f32, y: f32| x + (y - x) * t;
	let byte = |x: u8, y: u8| mix(x as f32, y as f32).round() as u8;
	// Coordinates run evenly in the world, not on the screen: blend by the depth.
	let far = |c: &Corner| 1. / (c.v.z as f32 + z).max(1.);
	let (da, db) = (far(&a), far(&b));
	let d = mix(da, db);
	let mut uv = [mix(a.v.uv[0], b.v.uv[0]), mix(a.v.uv[1], b.v.uv[1])];
	uv[axis] = at;
	Corner {
		v: LayerVert {
			px: mix(a.v.px * da, b.v.px * db) / d,
			py: mix(a.v.py * da, b.v.py * db) / d,
			z: (1. / d - z).round().max(1.) as u32,
			rgba: std::array::from_fn(|k| byte(a.v.rgba[k], b.v.rgba[k])),
			uv,
			f: byte(a.v.f, b.v.f),
		},
		w: a.w.zip(b.w).map(|(p, q)| WVert { p: std::array::from_fn(|k| mix(p.p[k], q.p[k])), off: std::array::from_fn(|k| mix(p.off[k], q.off[k])) }),
	}
}

/// The part of a convex piece on one side of `at` (`above` = the coordinates >= `at`).
fn side(p: &[Corner], axis: usize, at: f32, above: bool, z: f32) -> Vec<Corner> {
	let inside = |c: &Corner| if above { c.v.uv[axis] >= at } else { c.v.uv[axis] <= at };
	let mut out = Vec::with_capacity(p.len() + 1);
	for (i, a) in p.iter().enumerate() {
		let b = &p[(i + 1) % p.len()];
		if inside(a) {
			out.push(*a);
		}
		let (x, y) = (a.v.uv[axis] - at, b.v.uv[axis] - at);
		if x * y < 0. {
			out.push(cut(*a, *b, axis, at, z));
		}
	}
	out
}

/// The triangles that show `v` under the GS CLAMP register `clamp`; None = it is drawn as it is. `size`: the texture's, in texels;
/// `z`: the level's depth offset (`layer_tris::z_offset`).
pub fn split(v: &[LayerVert; 3], world: Option<[WVert; 3]>, clamp: u64, size: [f32; 2], z: f32) -> Option<Vec<([LayerVert; 3], Option<[WVert; 3]>)>> {
	let ranges = [
		range(clamp, (clamp >> 4) & 0x3ff, (clamp >> 14) & 0x3ff, size[0]),
		range(clamp >> 2, (clamp >> 24) & 0x3ff, (clamp >> 34) & 0x3ff, size[1]),
	];
	// Up to one texel beyond the outer middles the repeat shows at most a seam: whole sprites stay whole.
	let leaves = |a: usize| ranges[a].filter(|r| v.iter().any(|c| c.uv[a] < r[0] - 1.01 / size[a] || c.uv[a] > r[1] + 1.01 / size[a]));
	let need = [leaves(0), leaves(1)];
	if need == [None, None] {
		return None;
	}
	let mut parts = vec![(0..3).map(|i| Corner { v: v[i], w: world.map(|w| w[i]) }).collect::<Vec<_>>()];
	for (axis, r) in need.iter().enumerate() {
		let Some([lo, hi]) = *r else { continue };
		let mut next = Vec::new();
		for p in &parts {
			let (mut min, mut max) = (f32::MAX, f32::MIN);
			for c in p {
				min = min.min(c.v.uv[axis]);
				max = max.max(c.v.uv[axis]);
			}
			let mut rest = p.clone();
			for (at, above, there) in [(lo, false, min < lo), (hi, true, max > hi)] {
				if !there {
					continue;
				}
				let mut out = side(&rest, axis, at, above, z);
				out.iter_mut().for_each(|c| c.v.uv[axis] = at);
				rest = side(&rest, axis, at, !above, z);
				next.push(out);
			}
			next.push(rest);
		}
		next.retain(|p| p.len() >= 3);
		parts = next;
	}
	let mut out = Vec::new();
	for p in &parts {
		for i in 1..p.len() - 1 {
			let c = [p[0], p[i], p[i + 1]];
			if c[0] != c[1] && c[1] != c[2] && c[0] != c[2] {
				out.push((c.map(|c| c.v), world.and_then(|_| Some([c[0].w?, c[1].w?, c[2].w?]))));
			}
		}
	}
	Some(out)
}

#[cfg(test)]
mod tests {
	use super::*;

	fn tri(uv: [[f32; 2]; 3]) -> [LayerVert; 3] {
		let at = [[0., 0.], [100., 0.], [0., 100.]];
		std::array::from_fn(|i| LayerVert { px: at[i][0], py: at[i][1], z: 70000, rgba: [128, 128, 128, 80], uv: uv[i], f: 255 })
	}

	fn area(v: &[LayerVert; 3]) -> f32 {
		((v[1].px - v[0].px) * (v[2].py - v[0].py) - (v[2].px - v[0].px) * (v[1].py - v[0].py)).abs() / 2.
	}

	#[test]
	fn a_slid_picture_is_shown_once() {
		let v = tri([[0., -0.5], [1., -0.5], [0., 1.5]]);
		let p = split(&v, None, 5, [64., 64.], 480.).unwrap();
		assert!((p.iter().map(|p| area(&p.0)).sum::<f32>() - 5000.).abs() < 2., "nothing is lost");
		assert!(p.iter().flat_map(|p| p.0).all(|c| c.uv[1] > 0. && c.uv[1] < 1.));
	}

	#[test]
	fn whole_sprites_and_repeated_sheets_stay() {
		assert!(split(&tri([[0., 0.], [1., 0.], [0., 1.]]), None, 5, [64., 64.], 480.).is_none());
		assert!(split(&tri([[0., -3.], [1., 0.], [0., 7.]]), None, 0, [64., 64.], 480.).is_none());
	}
}
