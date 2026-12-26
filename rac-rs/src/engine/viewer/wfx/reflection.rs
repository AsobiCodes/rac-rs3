//! Reflection-only emissive geometry for the host's secondary rays.
//! Built from this view's unsplit sources, independent of the direct-light slots.
use super::{WeaponFx, exposure::{self, Emitter}, lamp, look_power::tune, parts::Light};

pub const MAX_CORES: usize = 64;
pub const CORE_WGSL: &str = include_str!("reflection.wgsl");

/// Three vec4s in world metres and scene-linear HDR. Equal endpoints are a sphere.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ReflectionCore {
	pub a_radius: [f32; 4],
	pub b_kind: [f32; 4], // 1 motor, 2 blast, 3 beam
	pub radiance: [f32; 4], // w reserved
}

fn core(l: &Light, t: f32, gain: f32) -> Option<ReflectionCore> {
	let kind = exposure::source_kind(l.shape.source);
	let a: [f32; 3] = std::array::from_fn(|i| l.pos[i] - l.seg[i]);
	let half = l.seg.iter().map(|x| x*x).sum::<f32>().sqrt();
	let (radius, span, code) = match kind {
		// The lamp runs back along the swept step. Only the hot head and
		// short exhaust reflect, even if a field was skipped.
		Emitter::Motor => (0.09, 0.21, 1.),
		// The visible pin is reduced for crowded primary views. A ray
		// from an armour panel sees the full hot bore and the same short
		// measured exhaust as the lamp, independent of screen separation.
		Emitter::Salvo => (tune("wfx_ryno_reflect_m", 0.09).clamp(0.01, 0.12), 2. * half, 1.),
		Emitter::Blast => {
			let r = exposure::blast_radius(l.shape.source)?;
			let age = ((t - l.born) / l.life.max(0.001)).clamp(0., 1.);
			// Follow the expanding inner fire, excluding smoke and the outer ring.
			(r * (0.20 + 0.32 * (age / 0.30).min(1.)), 0., 2.)
		}
		Emitter::Arc | Emitter::Beam if half >= 0.0075 => (0.032, 2. * half, 3.),
		_ => return None,
	};
	let f = (span / half.max(1e-6)).min(2.);
	let b: [f32; 3] = std::array::from_fn(|i| a[i] + f * l.seg[i]);
	let k = gain * lamp::strength(l, t);
	let rgb = l.rgb.map(|x| x * k);
	if !a.iter().chain(&b).chain(&rgb).all(|x| x.is_finite())
		|| !(radius > 0. && radius.is_finite()) || rgb.iter().all(|x| *x <= 0.) {
		return None;
	}
	Some(ReflectionCore {
		a_radius: [a[0], a[1], a[2], radius],
		b_kind: [b[0], b[1], b[2], code],
		radiance: [rgb[0], rgb[1], rgb[2], 0.],
	})
}

impl WeaponFx {
	/// Call after begin for each view, including disabled frames to clear host state.
	/// No history, camera frustum culling, primary visibility or extra diffuse light.
	pub fn with_reflection_cores<R>(&self, on: bool, submit: impl FnOnce(&[ReflectionCore]) -> R) -> R {
		if !on || !self.on || !crate::splitview::fx(true) || !crate::gfx::graphics().enhanced() || !crate::wfx_option::enabled() {
			return submit(&[]);
		}
		let gain = tune("wfx_reflection_gain", 1.);
		if gain <= 0. { return submit(&[]); }
		// Diagnostic only. Follow the PAL launch ID, not the upload slot
		// (ranking and retirements can reorder slots between fields).
		// All direct lamps and visible missiles remain in the comparison.
		let solo = crate::devtune::f32("wfx_reflection_salvo_id", 0.) as u32;
		let mut out = [ReflectionCore::default(); MAX_CORES];
		let mut ranks = [0_f32; MAX_CORES];
		let mut sources = [0_u64; MAX_CORES];
		let mut n = 0;
        // One segment per link is the smallest drawable chain.
        let mut probe = [ReflectionCore::default(); 9];
        let reserve = if solo == 0 && crate::devtune::f32("r10_lash",0.) > 0.5 {
            self.lash_capsules(&mut probe)
        } else { 0 };
		for l in &self.lights {
			if solo != 0 && (exposure::source_kind(l.shape.source) != Emitter::Salvo || l.shape.source as u32 != solo) {
				continue;
			}
			let Some(c) = core(l, self.t, gain) else { continue };
			let i = if n < MAX_CORES - reserve {
				n += 1;
				n - 1
			} else {
				// Rare overflow. Prefer bright nearby sources without sorting the frame.
				let mut least = 0;
				for j in 1..n {
					if ranks[j] < ranks[least] { least = j; }
				}
				least
			};
			let peak = c.radiance[0].max(c.radiance[1]).max(c.radiance[2]);
			let score = peak / (1. + lamp::dist(l.pos, l.seg, self.eye));
			if score > ranks[i] {
				out[i] = c;
				sources[i] = l.shape.source;
				ranks[i] = score;
			}
		}
		// Keep shot and burst ranking intact. Append a single contiguous chain
		// from the displayed lash, never during the solo salvo diagnostic.
		let lash = if solo == 0 { self.lash_capsules(&mut out[n..]) } else { 0 };
		n += lash;
		if crate::devtune::f32("wfx_dump_cores", 0.) > 0. && n > 0 {
			eprintln!("[wfx cores] t={:.3} count={n} lash={lash} {:?} sources={:x?}", self.t, &out[..n], &sources[..n]);
		}
		submit(&out[..n])
	}
}
