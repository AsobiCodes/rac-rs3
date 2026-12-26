//! PAL 27 and 77. Consume admitted tracks only, never scan a second actor pool.
use super::{ALL, WfxPoint, hits, point, scatter, volume};
use rac_engine::viewer::wfx::{
	current::Mode,
	look_power::tune,
	look_shock_nitro as paint,
	rows::{Src, WfxRow},
};
type V = [f32; 3];
const WAKE: u8 = 243;
const SPRAY: u8 = 244;

pub(super) fn install(rows: &mut Vec<WfxRow>) {
	let Some(s) = ALL.iter().position(|f| f.base == 0x27).map(|i| i as u8) else {
		return;
	};
	let Some(n) = ALL.iter().position(|f| f.base == 0x77).map(|i| i as u8) else {
		return;
	};
	paint::register([s, 32 + s, hits::TAG + s, SPRAY], [n, 32 + n, 64 + n, WAKE]);
	// Replace the profiled flight rows once. Retain the hit and blast hooks.
	for (tag, mode) in [(s, Mode::ShockStar), (32 + s, Mode::Shock), (32 + n, Mode::Nitro)] {
		if let Some(row) = rows.iter_mut().find(|r| r.src == Src::Point(tag)) {
			row.look = paint::look(row.look.name, mode, volume(tag, None));
		}
	}
	for (tag, name, mode, r) in [
		(SPRAY, "Shock ejecta", Mode::ShockSpray, volume(32 + s, None)),
		(WAKE, "Nitro strip", Mode::NitroWake, volume(32 + n, None)),
	] {
		rows.push(WfxRow {
			src: Src::Point(tag),
			look: paint::look(name, mode, r),
			hide: false,
		});
	}
}

fn dist(a: V, b: V) -> f32 {
	(0..3).map(|j| (a[j] - b[j]).powi(2)).sum::<f32>().sqrt()
}

// Palette estimates from 0010 and 0227 Original, not GS byte claims. A zero
// dye requests retail-only mains until a same-level PAL colour is available.
pub(super) fn dye(version: u8) -> V {
	match version {
		3 => [1., 0.20, 0.038],
		5 => [0.29, 0.48, 1.],
		_ => [0.; 3],
	}
}

#[derive(Default)]
pub(super) struct Trails(Vec<(u32, Vec<V>)>);

impl Trails {
	pub(super) fn update(
		&mut self,
		ram: &[u8],
		actors: impl Iterator<Item = ((u32, u32, u16), u32, u8, u8)>,
		out: &mut Vec<WfxPoint>,
	) {
		self.0.retain(|(id, _)| {
			out.iter()
				.any(|p| p.id == *id && (32..=51).contains(&p.tag) && ALL[(p.tag - 32) as usize].base == 0x77)
		});
		for ((rec, vars, class), id, i, version) in actors {
			if !matches!(class, 0x1862 | 0x1883 | 0x185a) {
				continue;
			}
			let Some(p) = out.iter_mut().find(|p| p.tag == 32 + i && p.id == id) else {
				continue;
			};
			if class == 0x185a {
				// G35 0230 V5 lens. No V1..4 lens tint inferred from a V5 shot.
				p.normal = Some([if version == 5 { 1. } else { 0. }, 0., 0.]);
				p.rgb = Some(super::tint(0x77).glow);
				let head = *p;
				self.strip(head, out);
			} else {
				// scatter::publish has clipped the tail, checked the countdown
				// and emitted only actual +34 hits. Recover the shared live root.
				let Some([left, _, _]) = p.normal else { continue };
				// The track carries its last measured hue across hand changes.
				// V3 pink-white rim. Zero green requests the material's neutral rim.
				p.normal = Some(if version == 3 {
					[left, 0.72, 0.84]
				} else {
					[left, 0., version as f32]
				});
				let tail = p.to;
				let pellet_rgb = p.rgb;
				let Some(origin) = scatter::vec3(ram, vars) else {
					continue;
				};
				// All clipped tails can coincide with the root. Keep the star clear.
				if let Some(pos) = tail.filter(|&t| dist(t, origin) > volume(i, None)) {
					let mut chip = point(SPRAY, id | 0x8000_0000, pos);
					chip.normal = Some([left.sqrt(), 0., 0.]);
					chip.rgb = pellet_rgb;
					out.push(chip);
				}
				if !out.iter().any(|q| q.tag == i && q.normal.is_some() && q.pos == origin) {
					let mut star = point(i, id ^ 0x8000_0000, origin);
					star.rgb = pellet_rgb.filter(|v| v.iter().any(|&x| x > 0.)).or(Some([1., 0.57, 0.19]));
					star.normal = Some([left, 0., version as f32]);
					out.push(star);
				}
			}
			if hits::log() {
				if let Some(p) = out.iter().find(|p| p.tag == 32 + i && p.id == id) {
					eprintln!(
						"[wfx shock-nitro] rec {rec:08x} class {class:04x} id {id} V{version} pos {:?} to {:?} data {:?} rgb {:?}",
						p.pos, p.to, p.normal, p.rgb
					);
				}
			}
		}
	}

	fn strip(&mut self, p: WfxPoint, out: &mut Vec<WfxPoint>) {
		// G35 F006..020: at most 14 observed intervals, no extrapolated arc.
		// Store positions only. Age-indexed IDs keep both ends together when
		// Pair::blended interpolates the display between successive PAL fields.
		let slot = self.0.iter().position(|t| t.0 == p.id).unwrap_or_else(|| {
			self.0.push((p.id, Vec::with_capacity(15)));
			self.0.len() - 1
		});
		let path = &mut self.0[slot].1;
		if path.len() == 15 {
			path.remove(0);
		}
		path.push(p.pos);
		let count = (tune("wfx_exhaust_s", 0.26) * 50.).round() as usize;
		if count == 0 {
			return;
		}
		let path = &path[path.len().saturating_sub((count + 2).min(15))..];
		let length = path.windows(2).map(|w| dist(w[0], w[1])).sum::<f32>();
		if length <= 0.0001 {
			return;
		}
		let mut u = 1.;
		for (age, span) in path.windows(2).rev().enumerate() {
			let d = dist(span[0], span[1]);
			if d <= 0.0001 {
				continue;
			}
			let start = (u - d / length).max(0.);
			let mut section = point(WAKE, p.id.wrapping_mul(16) + age as u32, span[0]);
			section.to = Some(span[1]);
			// Ember paint at the corresponding G35 path knots, never free shots.
			let ember = match age {
				0 => 31.,
				5 => 23.,
				9 => 17.,
				_ => 0.,
			};
			section.normal = Some([start, u, ember / 16.8]);
			out.push(section);
			u = start;
		}
	}
}

// Use only already filtered 2c/18 samples while a matching volley is live.
// No trajectory or lifetime is reconstructed from the 29 screen measurements.
pub(super) fn stream(
	base: u8,
	version: u8,
	tag: u8,
	field: u64,
	samples: impl Iterator<Item = (V, V, f32)>,
	points: &mut Vec<WfxPoint>,
) -> bool {
	if base == 0x77 {
		return true;
	}
	if base != 0x27 {
		return false;
	}
	let Some(root) = points
		.iter()
		.find(|p| p.tag == tag - 32 && p.normal.is_some_and(|a| a[2] == version as f32))
		.map(|p| p.pos)
	else {
		return true;
	};
	let mut best = 0.;
	let mut hue = [0.; 3];
	for (j, (pos, rgb, weight)) in samples.enumerate() {
		let d = dist(root, pos);
		if d > 2.5 {
			continue;
		}
		let score = weight / (0.08 + d * d);
		if d < 1.2 && score > best && rgb.iter().copied().fold(1., f32::min) < 0.88 {
			hue = rgb;
			best = score;
		}
		// Per-field ID: no interpolation between unrelated particle slots.
		if d <= volume(tag - 32, None) {
			continue;
		}
		let mut fleck = point(SPRAY, (((field as u32) << 16) | (j as u32 & 0xffff)) & 0x7fff_ffff, pos);
		fleck.normal = Some([(weight / 128.).min(1.), 0., 0.]);
		fleck.rgb = Some(rgb);
		points.push(fleck);
	}
	if best > 0. && dye(version) == [0.; 3] {
		for p in points
			.iter_mut()
			.filter(|p| p.tag == tag && p.normal.is_some_and(|a| a[2] == version as f32))
		{
			p.rgb = Some(hue);
		}
	}
	true
}
