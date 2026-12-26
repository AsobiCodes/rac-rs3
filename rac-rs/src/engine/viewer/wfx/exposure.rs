//! Enhanced PAL weapon lighting. Work in incident peak-channel units before
//! albedo. The separate retail meter works on texture samples.
use super::{
	atlas,
	lamp::KitLight,
	look_power::tune,
	parts::{self, Card, Light},
	rows::Class,
};
use std::sync::OnceLock;

type Volume = fn(u8, Option<[f32; 3]>) -> f32;
static VOLUME: OnceLock<Volume> = OnceLock::new();

/// Packs classify their own tags. Leave sprite-only packs and unclassified rows alone.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Emitter { Other, Muzzle, Motor, Salvo, Blast, Arc, Beam, Fan, Layer, Lash }
static EMITTER: OnceLock<fn(u8) -> Emitter> = OnceLock::new();

pub fn register_emitters(classify: fn(u8) -> Emitter) {
	let _ = EMITTER.set(classify);
}

pub(super) fn emitter(tag: u8) -> Emitter {
	EMITTER.get().map_or(Emitter::Other, |classify| classify(tag))
}

pub(super) fn source_kind(key: u64) -> Emitter {
	if key == 0 { Emitter::Other } else { emitter((key >> 32) as u8) }
}

/// Only the PAL pack opts in, when constructing its Enhanced point rows.
pub fn register(volume: Volume) {
	let _ = VOLUME.set(volume);
}

pub(super) fn retail_alpha() -> f32 {
    limits().flash.min(0.58)
}

pub(super) fn blast_radius(key: u64) -> Option<f32> {
	Some(VOLUME.get()?((key >> 32) as u8, None))
}

// Keep the PAL exposure budget in its original units. Convert confirmed
// combustion, discharges and launches to direct-light scale at output.
fn radiant(key: u64) -> bool {
	matches!(source_kind(key), Emitter::Motor | Emitter::Salvo | Emitter::Blast | Emitter::Muzzle | Emitter::Arc)
}

fn peak(c: [f32; 3]) -> f32 {
	c[0].max(c[1]).max(c[2])
}

fn flash(c: &Card) -> bool {
	c.g[2] >= 0. && (c.kind() == parts::K_FLASH || (c.kind() == parts::K_SPRITE && c.class() == Class::Flash as u32) || star(c))
}

fn star(c: &Card) -> bool {
	(c.kind() == parts::K_SPRITE || c.kind() == parts::K_FLASH)
		&& ((c.f[0] == 0. && c.f[1] == atlas::C_STAR as f32)
			|| (c.f[1] == super::look_energy::E_STAR as f32 && c.f[0] == atlas::layer("energy") as f32))
}

fn shrink(c: &mut Card, ratio: f32) {
	c.m[2] *= ratio;
	c.m[3] *= ratio;
}

/// Includes custom geometry emitters, interpolated live points and one-shot
/// births/deaths. Leave beams, analytic shields, smoke and fire books alone.
pub(super) fn source(key: u64, normal: Option<[f32; 3]>, cards: &mut [Card], lights: &mut [Light]) {
	let Some(volume) = VOLUME.get() else { return };
	let r = volume((key >> 32) as u8, normal);
	apply(key, r, cards, lights);
}

// An unrelated layer bolt may pass in front of a volley. Keep its PAL
// geometry and lamp, but give its *additional* flash less exposure while
// the two angular footprints intersect. A true 0070 is never a Layer.
pub(super) fn crossing(eye: [f32; 3], layer: &super::track::Obs, obs: &[super::track::Obs], cards: &mut [Card]) {
	if cards.is_empty() || source_kind(layer.key) != Emitter::Layer { return; }
	let ray: [f32; 3] = std::array::from_fn(|i| layer.pos[i] - eye[i]);
	let depth = length(ray).max(0.01);
	let radius = VOLUME.get().map_or(0.32, |volume| volume((layer.key >> 32) as u8, layer.normal));
	let mut clearance = 1.0_f32;
	for head in obs.iter().filter(|o| source_kind(o.key) == Emitter::Salvo) {
		let dir: [f32; 3] = std::array::from_fn(|i| head.pos[i] - eye[i]);
		let d = length(dir).max(0.01);
		let gap = length(std::array::from_fn(|i| ray[i] / depth - dir[i] / d));
		let spread = (radius / depth + 0.14 / d).min(0.18);
		clearance = clearance.min(gap / spread.max(0.001));
	}
	if clearance >= 1. { return; }
	let x = ((clearance - 0.45) / 0.55).max(0.);
	let share = 0.12 + 0.88 * x * x * (3. - 2. * x);
	for c in cards.iter_mut().filter(|c| c.g[2] >= 0. && c.g[3] % 2. == 1.) {
		c.c0[3] *= share;
		c.c1[3] *= share;
	}
}

pub(super) fn apply(key: u64, r: f32, cards: &mut [Card], lights: &mut [Light]) {
	let cfg = limits();
	// Light can travel beyond a projectile's collision envelope. Keep the
	// visual cap below independent from the lamp's attenuation distance.
	let emitter = source_kind(key);
	let reach = match emitter {
		Emitter::Motor | Emitter::Salvo => cfg.motor,
		Emitter::Arc => cfg.arc,
		Emitter::Muzzle => cfg.muzzle,
		_ => r * cfg.reach,
	};
	for l in lights {
		l.shape.source = key;
		if emitter == Emitter::Salvo {
			// A sweep is a record of motion, not a row of equally hot
			// exhausts. Keep the current end fixed and let the light leave
			// the muzzle with the motor, even after a skipped field.
			let span = tune("wfx_ryno_exhaust_m", 0.26).min(0.5);
			trim_exhaust(l, span);
		}
		l.reach = l.reach.min(reach.min(5.4));
		if radiant(key) {
			// A fixed irradiance threshold gives R proportional to sqrt(power).
			// Use nominal flux here so the culling sphere never pumps with flicker,
			// ageing or the arrival of another rocket. The renderer attenuates once.
			let flux = (peak(l.rgb) * cfg.gain / cfg.source.max(1e-6)).clamp(0., 1.);
			l.reach *= (1. + (cfg.radiant_gain - 1.) * flux).sqrt();
		}
	}
	for c in cards {
		// Live plasma bodies and halos can otherwise grow larger than a
		// tracked free round. Preserve filament spans and shield geometry.
		// Storm's negative selectors carry a measured outer envelope around the hot core.
		if (-50.0..=-42.0).contains(&c.f[0]) { continue; }
		if (c.kind() == parts::K_SPRITE || c.kind() == 6) && c.g[2] >= 0. && c.class() == Class::Sprite as u32 && c.g[3] % 2. == 1. {
			shrink(c, (2. * r / c.m[2].max(c.m[3]).max(0.001)).min(1.));
		}
		if flash(c) {
			let diameter = r * if star(c) { 0.72 } else { 2. };
			shrink(c, (diameter / c.m[2].max(c.m[3]).max(0.001)).min(1.));
			c.c0[3] *= cfg.flash;
			c.c1[3] *= cfg.flash;
		}
	}
}

fn trim_exhaust(l: &mut Light, span: f32) {
	let len = 2. * length(l.seg);
	if len <= span { return; }
	for i in 0..3 {
		let head = l.pos[i] - l.seg[i];
		l.seg[i] *= span / len;
		l.pos[i] = head + l.seg[i];
	}
}

struct Limits {
	gain: f32,
	radiant_gain: f32,
	source: f32,
	overlap: f32,
	frame: f32,
	reach: f32,
	motor: f32,
	arc: f32,
	muzzle: f32,
	flash: f32,
	height: f32,
	star: f32,
	area: f32,
	crosses: usize,
}

fn limits() -> &'static Limits {
	static LIMITS: crate::serve::PerOrder<Limits> = crate::serve::PerOrder::new();
	LIMITS.get_or_init(|| Limits {
		gain: tune("wfx_exposure", 0.105),
		radiant_gain: tune("wfx_radiant_gain", 2.5).clamp(1., 3.),
		source: tune("wfx_source_cap", 0.78),
		overlap: tune("wfx_overlap_cap", 0.96),
		frame: tune("wfx_frame_cap", 2.4),
		reach: tune("wfx_reach_per_radius", 8.),
		motor: tune("wfx_motor_reach_m", 4.8),
		arc: tune("wfx_arc_reach_m", 5.4),
		muzzle: tune("wfx_muzzle_reach_m", 3.6),
		flash: tune("wfx_flash_alpha", 0.58),
		height: tune("wfx_flash_height", 0.14),
		star: tune("wfx_star_height", 0.045),
		area: tune("wfx_flash_area", 0.04),
		crosses: tune("wfx_star_count", 4.) as usize,
	})
}

fn length(v: [f32; 3]) -> f32 {
	(v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

// Any point in the union has a nearest segment i in normalized distance
// d_i/R_i. Triangle inequality gives d_j/R_j >= gap(i,j)/(R_i+R_j).
// Bounding each segment by its midpoint sphere only reduces that gap.
// The fast renderer's cutoff^2 * soft^2/(d^2+soft^2) decreases with d.
fn bound(i: &KitLight, j: &KitLight) -> f32 {
	let gap = length(std::array::from_fn(|k| i.pos[k] - j.pos[k])) - length(i.seg) - length(j.seg);
	let u = (gap / (i.reach + j.reach)).clamp(0., 1.);
	let soft = (j.reach * 0.25).max(0.1);
	(1. - u * u).powi(2) / (1. + (u * j.reach / soft).powi(2))
}

fn ratio(cap: f32, value: f32) -> f32 {
	(cap / value.max(1e-8)).min(1.)
}

/// After joining, splitting, ranking and flicker. Each nearest-region
/// constraint scales all its participants, and only ever scales them down.
pub(super) fn budget(out: &mut [KitLight], ids: &[u64]) {
	if out.is_empty() || VOLUME.get().is_none() {
		return;
	}
	let cfg = limits();
	let mut total = 0.0_f32;
	let mut scale = [1.0_f32; 8];
	// High quality currently selects eight. A larger future list can still
	// use the conservative full-sum bound.
	if out.len() > scale.len() {
		let factor = ratio(cfg.source.min(cfg.overlap).min(cfg.frame), out.iter().map(|l| peak(l.rgb)).sum());
		for l in out {
			l.rgb = l.rgb.map(|c| c * factor.min(cfg.gain));
		}
		return;
	}
	for i in 0..out.len() {
		let energy: f32 = out.iter().zip(ids).filter(|(_, id)| **id == ids[i]).map(|(l, _)| peak(l.rgb)).sum();
		scale[i] = cfg.gain.min(ratio(cfg.source, energy));
	}
	for (l, k) in out.iter_mut().zip(scale) {
		l.rgb = l.rgb.map(|c| c * k);
		total += peak(l.rgb);
	}
	scale.fill(ratio(cfg.frame, total));
	for i in out.iter() {
		let mut weights = [0.; 8];
		let mut sum = 0.0_f32;
		for (weight, j) in weights.iter_mut().zip(out.iter()) {
			*weight = bound(i, j);
			sum += peak(j.rgb) * *weight;
		}
		let k = ratio(cfg.overlap, sum);
		if k < 1. {
			for (s, weight) in scale.iter_mut().zip(weights) {
				if weight > 0. {
					*s = (*s).min(k);
				}
			}
		}
	}
	for ((l, k), &id) in out.iter_mut().zip(scale).zip(ids) {
		let power = if radiant(id) { cfg.radiant_gain } else { 1. };
		l.rgb = l.rgb.map(|c| c * k * power);
	}
}

/// Kit-only flares. The collision envelope in apply() sets their authored
/// world size. On the upload copy pass pressure to the fragment shader in
/// the unused billboard endpoint. Never resize or replace a star on screen.
pub(super) fn screen(cards: &mut [Card], cam: &super::Camera, t: f32, aspect: f32) {
    if VOLUME.get().is_none() { return; }
    let cfg = limits();
    let (sp, cp) = cam.pitch.sin_cos();
    let (sy, cy) = cam.yaw.sin_cos();
    let mut crosses = 0;
    for c in cards.iter_mut().rev().filter(|c| flash(c) && c.f[0] < 64.) {
        let Some(p) = parts::pos_at(c, t) else { continue };
        let z = (p[0]-cam.pos[0])*cp*cy + (p[1]-cam.pos[1])*cp*sy + (p[2]-cam.pos[2])*sp;
        if z <= 0. { continue; }
        let h = c.size_at(t) / (2. * cam.tan_half.max(0.001) * z);
        let mut cap = cfg.height.min((cfg.area * aspect).sqrt());
        if star(c) {
            crosses += 1;
            cap = cap.min(cfg.star);
            if crosses > cfg.crosses { cap *= 0.34; }
        }
        // Sentinel distinguishes this payload from ordinary billboard data.
        c.b[0] = -2. - (1. - ratio(cap, h));
    }
}
