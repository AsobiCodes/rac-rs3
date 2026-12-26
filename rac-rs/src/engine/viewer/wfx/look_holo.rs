//! 186d only. One additive card, one projected floor echo and a segment light.
//! No synthetic opening, collapse or crossing shot. The PAL rows grow and retire.
use super::{
	field_light,
	look_power::tune,
	parts::{self, At, Card, Light},
	rows::{Cell, Class, Kind, Look, Part, When},
};
use std::borrow::Cow;
type V = [f32; 3];

static TAGS: std::sync::OnceLock<(u8, u8)> = std::sync::OnceLock::new();

pub fn register(hand: u8, placed: u8) {
	let _ = TAGS.set((hand, placed));
}

// Keep the white limiter off unknown retail draws around a deployed shield,
// even after switching weapons. Do not exempt the new weapon's muzzle.
pub(super) fn guard(held: u8, points: &[super::feed::WfxPoint]) -> impl Fn(V, bool) -> bool + '_ {
	let tags = TAGS.get().copied().filter(|&(muzzle, placed)| {
		held == muzzle || points.iter().any(|p| p.tag == placed)
	});
	move |centre, hand| {
		tags.is_some_and(|(muzzle, placed)| {
			(hand && held == muzzle) || points.iter().any(|p| {
				if p.tag != placed {
					return false;
				}
				let Some((_, r, h)) = axes(p.normal) else { return false };
				let d2 = (0..3).map(|k| (centre[k] - p.pos[k]).powi(2)).sum::<f32>();
				d2 <= (r.max(h) + 0.32).powi(2)
			})
		})
	}
}

pub fn look(name: &'static str) -> &'static Look {
	let skin = Part {
		kind: Kind::Cells { flat: true },
		class: Class::Sprite,
		when: When::Live,
		cell: Cell { layer: 0, first: 0, frames: 1, grid: 1 },
		size: [tune("wfx_holo_diameter", 2.45).max(0.25); 2],
		colour: [[1.; 4]; 2],
		life: 0.,
		additive: true,
		glow: 0.54,
		tinted: true,
	};
	Box::leak(Box::new(Look { name, parts: Box::leak(Box::new([skin])) }))
}

// Width is encoded in the horizontal face vector, height in its z component.
fn axes(normal: Option<V>) -> Option<(V, f32, f32)> {
	let [x, y, h] = normal?;
	let r = x.hypot(y);
	if !(0.0009..=6.001).contains(&r) || !(0.001..=4.).contains(&h) {
		return None;
	}
	Some(([y / r, -x / r, 0.], r, h))
}

pub(super) fn emit(part: &Part, at: &At<'_>, time: f32, out: &mut Vec<Card>, lights: &mut Vec<Light>) {
	let Some((axis, r, h)) = axes(at.normal) else { return };
	let scale = part.size[0] / 2.45;
	let mut skin = parts::base(part, 17, at.pos, time, at.rgb, tune("wfx_cell_ripple_s", 0.68).max(0.18));
	skin.b[..3].copy_from_slice(&axis);
	skin.m[2] = 2. * r * scale;
	skin.m[3] = 2. * h * scale;
	skin.g[0] = r * scale / field_light::pitch(true);
	skin.g[2] = tune("wfx_cell_edge", 1.85).clamp(0.1, 5.);
	skin.c1 = [0., 0., 0., -100.];
	out.push(skin);
	field_light::foot(skin, true, axis, time, out, lights);
}

// Called on raw field observations only. Never interpolate different impacts.
// Coordinates are fractions of the two independent half-axes, positive z up.
pub(super) fn contact(centre: V, normal: Option<V>, logged: Option<V>) -> Option<V> {
	let p = logged?;
	let (axis, r, h) = axes(normal)?;
	let [x, y, z]: V = std::array::from_fn(|j| p[j] - centre[j]);
	let u = (axis[0] * x + axis[1] * y) / r;
	let v = z / h;
	let depth = axis[0] * y - axis[1] * x;
	(depth.abs() <= 0.32 && u * u + v * v <= 1.).then_some([u, v, 0.])
}

pub(super) fn shader(src: Cow<'static, str>) -> Cow<'static, str> {
	let mut s = src.into_owned();
	for (from, to) in [
		("let c = cards[ii];", "let c = cards[ii]; if c.b.w % 32. == 17. && c.g.z >= 0. {return holo_vertex(c,vi);}"),
		("var tex = vec4<f32>(0.0);", "if i.k.z == 17. {return holo_air(i,gx,gy);} var tex = vec4<f32>(0.0);"),
	] {
		s = s.replacen(from, to, 1);
	}
	s.push_str(concat!("\n", include_str!("holo.wgsl")));
	s.into()
}

#[cfg(test)]
mod tests {
	use super::contact;
	#[test]
	fn only_an_observed_point_in_the_ellipse() {
		let centre = [4., 7., 8.];
		let axes = Some([0., 2., 1.]);
		assert_eq!(contact(centre, axes, None), None);
		assert_eq!(contact(centre, None, Some(centre)), None);
		assert_eq!(contact(centre, axes, Some([5., 7., 8.5])), Some([0.5, 0.5, 0.]));
		assert_eq!(contact(centre, axes, Some([5., 7., 9.])), None);
		assert_eq!(contact(centre, axes, Some([4., 8., 8.])), None);
	}
}
