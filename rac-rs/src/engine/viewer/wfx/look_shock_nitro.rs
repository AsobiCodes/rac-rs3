//! Live additive paintings. The pack supplies all spans, sizes and launch colours.
//! No simulation, deferred births, retained cards or frame-dependent randomness.
use super::{
	current::Mode,
	lamp, look_detail,
	look_power::tune,
	parts::{self, At, Card, Light},
	rows::{Cell, Class, Kind, Look, Part, When},
};
#[path = "shock_sparks.rs"]
mod shock_sparks;
use std::borrow::Cow;
use std::sync::OnceLock;

pub(super) const PAINT: [&[u8]; 6] = [
	include_bytes!("shock_nitro/ray_p78.png"),
	include_bytes!("shock_nitro/tip_p78.png"),
	include_bytes!("shock_nitro/shock_p78.png"),
	include_bytes!("shock_nitro/charge.png"),
	include_bytes!("shock_nitro/motor.png"),
	include_bytes!("shock_nitro/ember.png"),
];

// Reuse the 512-square array following the three Coil layers. No new bindings.
pub(super) fn shader(src: Cow<'static, str>) -> Cow<'static, str> {
	const VS: &str = "o.fb.w = rim;";
	const FS: &str = "var tex = vec4<f32>(0.0);";
	if !src.contains(VS)
		|| !src.contains(FS)
		|| !src.contains("@fragment fn fs_wfx(i: VOut) -> FxOut {")
		|| !src.contains("var a = clamp(tex.a * i.col.a, 0.0, 1.0);")
	{
		return src;
	}
	// Reserve g.x = -43 on our Live cards only. c1 carries material and UV range.
	let mut s = src
		.replacen(
			VS,
			concat!(
				"o.fb.w = rim; ",
				"    if (kind == 15. || kind == K_SEG) && c.g.x == -43. { o.fb = vec4f(c.c1.xy, -c.c1.z, -43.); }"
			),
			1,
		)
		.replacen(
			FS,
			concat!(
				"if i.fb.w == -43. { return shock_nitro(i,gx,gy); }\n",
				"    var tex = vec4<f32>(0.0);"
			),
			1,
		);
	s.push_str(concat!("\n", include_str!("shock_nitro.wgsl")));
	Cow::Owned(s)
}

static TAGS: OnceLock<([u8; 4], [u8; 4])> = OnceLock::new();
pub fn register(shock: [u8; 4], nitro: [u8; 4]) {
	let _ = TAGS.set((shock, nitro));
}

pub(super) fn wake_tags() -> Option<(u8, u8)> {
	TAGS.get().map(|(_, tags)| (tags[3], tags[1]))
}

pub(super) fn protected() -> [Option<&'static [u8; 4]>; 2] {
	let Some((s, n)) = TAGS.get() else { return [None, None] };
	[(tune("wfx_shock_suppress", 0.) < 0.5).then_some(s),
	 (tune("wfx_nitro_suppress", 0.) < 0.5).then_some(n)]
}

pub fn look(name: &'static str, mode: Mode, radius: f32) -> &'static Look {
	let p = Part {
		kind: Kind::Filaments {
			mode,
			reach: 0.,
			gain: 0.,
		},
		class: Class::Sprite,
		when: When::Live,
		cell: Cell {
			layer: 0,
			first: 0,
			frames: 1,
			grid: 1,
		},
		size: [radius; 2],
		colour: [[1.; 4]; 2],
		life: 0.,
		additive: true,
		glow: 1.,
		tinted: true,
	};
	Box::leak(Box::new(Look {
		name,
		parts: Box::leak(Box::new([p])),
	}))
}

type V = [f32; 3];
fn paint(mut c: Card, layer: f32, uv: [f32; 2], opacity: f32, out: &mut Vec<Card>) {
	c.g[0] = -43.;
	c.c1 = [layer, uv[0], uv[1], 0.];
	c.c0[3] *= opacity;
	out.push(c);
}

fn sprite(p: &Part, pos: V, time: f32, layer: f32, rgb: [f32; 4], fade: f32, out: &mut Vec<Card>) {
	paint(parts::base(p, 15, pos, time, rgb, 0.), layer, [0., 1.], fade, out);
}

fn streak(mut p: Part, at: &At<'_>, time: f32, seed: u32, out: &mut Vec<Card>, lights: &mut Vec<Light>) {
	let Some([remaining, rim_g, rim_b]) = at.normal else { return };
	let left = remaining.clamp(0., 1.);
	let r = p.size[0] * tune("wfx_pellet_size", 1.).clamp(0.4, 1.);
	let rgb = shock_sparks::tint(at.rgb);
	let lit = At { rgb, ..*at };
	look_detail::pellet(&p, &lit, time, seed, lights);
	p.size = [2. * r; 2];
	if let Some(tail) = at.to {
		// The range-tested tip and current clipped tail are the only endpoints.
		let line = parts::segment(&p, tail, at.pos, time, rgb, 0., left.sqrt());
		paint(line, 0., [rim_g, rim_b], 1., out);
	}
	shock_sparks::contact(&p, at.pos, time, rgb, left, out);
}

fn lamp_at(p: Part, at: &At<'_>, time: f32, seed: u32, reach: f32, gain: f32, lights: &mut Vec<Light>) {
	let lit = Part {
		kind: Kind::LineLight {
			reach,
			gain,
			flick: 0.,
			back: 0,
			tail: 0.,
		},
		..p
	};
	if let Some(l) = lamp::make(&lit, at, time, seed) {
		lights.push(l);
	}
}

pub(super) fn emit(mut p: Part, at: &At<'_>, time: f32, seed: u32, out: &mut Vec<Card>, lights: &mut Vec<Light>) {
	let Kind::Filaments { mode, .. } = p.kind else { return };
	let r = p.size[0];
	match mode {
		Mode::Shock => streak(p, at, time, seed, out, lights),
		Mode::ShockStar => {
			// The debit and recovered muzzle may both exist. Only the live
			// origin carrying a pellet countdown can light the star.
			let Some([left, _, _]) = at.normal else { return };
			let left = left.clamp(0., 1.);
			let glow = left.powi(3);
			let rgb = shock_sparks::tint(at.rgb);
			let lit = At { rgb, ..*at };
			p.size = [2. * r; 2];
			paint(parts::base(&p, 15, at.pos, time, rgb, 0.), 2., [left, 0.], left.sqrt(), out);
			lamp_at(p, &lit, time, seed, tune("wfx_flash_radius", 4.65),
				tune("wfx_flash_power", 4.24) * glow, lights);
		}
		Mode::ShockSpray => {
			let fade = at.normal.map_or(1., |v| v[0].clamp(0., 1.));
			shock_sparks::eject(&p, at.pos, time, shock_sparks::tint(at.rgb), fade, out);
		}
		Mode::Nitro => {
			// Only the confirmed paint has a lens. Never cover the retail body
			// with an opaque image. Other palettes retain their own visible lens.
			let Some([lens, _, _]) = at.normal else { return };
			if lens > 0. {
				p.size = [2. * r * (21.8 / 16.8); 2];
				sprite(&p, at.pos, time, 3., [1.; 4], 1., out);
			}
			lamp_at(
				p,
				at,
				time,
				seed,
				3.9 * tune("wfx_flight_radius", 1.62),
				0.98 * tune("wfx_flight_power", 5.4),
				lights,
			);
		}
		Mode::NitroWake => {
			let (Some(b), Some([u, v, sparks])) = (at.to, at.normal) else {
				return;
			};
			p.size = [2. * r * (20. / 16.8); 2];
			let strip = parts::segment(&p, at.pos, b, time, [1.; 4], 0., 1.);
			paint(strip, 4., [u, v], 1., out);
			if sparks > 0. {
				p.size = [2. * r * sparks; 2];
				sprite(&p, b, time, 5., [1.; 4], 1., out);
			}
		}
		_ => {}
	}
}
