//! Fit local spherical and line emitters to the game's current 3D effect layers.
//! A bright patch can consist of dozens of intersecting sprites. Its energy
//! grows with apparent area and opacity, never linearly with triangle count.
use super::super::{gpu::layer_fx::WorldTri, presenter::GatedQueue};
#[path = "impact.rs"]
mod impact;
use super::afterglow::Streaks;
pub(super) type Vec3 = [f32; 3];
const LIMIT: usize = 24;
const ROWS: usize = 1 + 3 * LIMIT;
const MAGIC: f32 = 452876.;
pub(super) fn dot(a: Vec3, b: Vec3) -> f32 {
	a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub(super) fn sub(a: Vec3, b: Vec3) -> Vec3 {
	std::array::from_fn(|i| a[i] - b[i])
}
pub(super) fn add(a: Vec3, b: Vec3) -> Vec3 {
	std::array::from_fn(|i| a[i] + b[i])
}
pub(super) fn mul(a: Vec3, b: f32) -> Vec3 {
	a.map(|x| x * b)
}
pub(super) fn length(a: Vec3) -> f32 {
	dot(a, a).sqrt()
}
pub(super) fn norm(a: Vec3) -> Vec3 {
	mul(a, 1. / length(a).max(0.00001))
}
fn peak(c: Vec3) -> f32 {
	c[0].max(c[1]).max(c[2])
}
fn row(v: Vec3, w: f32) -> [f32; 4] {
	[v[0], v[1], v[2], w]
}
#[derive(Clone, Copy, Default)]
pub(super) struct Cue {
	pub center: Vec3,
	pub axis: Vec3,
	pub color: Vec3,
	pub reach: f32,
	pub size: f32,
	pub intensity: f32,
	pub kind: u8,
	pub strength: f32,
	pub hits: u32,
	/// Blue or green gas (shader/gas.rs): its light does not grow with the number of sprites on one spot.
	pub gas: bool,
}
impl Cue {
	pub(super) fn power(&self) -> f32 {
		let level = 1. - (-self.intensity).exp();
		self.strength * level * self.reach * self.reach
	}
	fn score(&self, eye: Vec3, anchor: Vec3) -> f32 {
		let d = sub(self.center, eye);
		let h = sub(self.center, anchor);
		let span = dot(self.axis, self.axis);
		let p = dot(d, d) - span * 0.2;
		self.power() / (0.18 + 0.12 * self.reach * self.reach + p.min(dot(h, h) * 1.46).max(0.01))
	}
	fn matches(&self, b: &Self) -> bool {
		// A nearby point cannot shorten a tube by swallowing its centre.
		if (dot(self.axis,self.axis)>0.01) != (dot(b.axis,b.axis)>0.01) { return false; }
		if (self.kind == 20 || self.kind == 21) != (b.kind == 20 || b.kind == 21) {
			return false;
		}
		let d = sub(self.center, b.center);
		let size = self.size.max(b.size);
		if dot(d, d) > (0.122 + size * 1.35).powi(2) {
			return false;
		}
		if dot(self.axis, self.axis) > 0.01 {
			let diff = sub(self.axis, b.axis);
			let plus = add(self.axis, b.axis);
			if dot(diff, diff).min(dot(plus, plus)) > (size + 0.128).powi(2) {
				return false;
			}
		}
		dot(self.color, b.color) > 0.685
	}
	fn blend(&mut self, b: &Self) {
		let mass = self.intensity + b.intensity;
		let w = b.intensity / mass.max(0.00001);
		self.center = add(self.center, mul(sub(b.center, self.center), w));
		let color = add(self.color, mul(sub(b.color, self.color), w));
		self.color = mul(color, 1. / peak(color).max(0.001));
		self.reach = self.reach.max(b.reach);
		self.size = self.size.max(b.size);
		if b.strength > self.strength {
			self.kind = b.kind;
			self.strength = b.strength;
		}
		// Twenty blue puffs on one spot are one cloud: summed, they painted the whole robot behind them blue.
		self.intensity = if self.gas && b.gas { self.intensity.max(b.intensity) } else { mass };
		self.gas &= b.gas;
		self.hits += b.hits;
	}
	fn layer(t: &WorldTri, kind: u8) -> Option<Self> {
		if !t.depth || t.replace || !t.additive || !matches!(kind, 12..=28 | 30 | 31 | 50..=55) {
			return None;
		}
		if !t.effect && !matches!(kind, 20..=25 | 27 | 28 | 50 | 51 | 53 | 54) {
			return None;
		}
		if !t.pos.iter().flatten().all(|v| v.is_finite() && v.abs() < 10_000.) {
			return None;
		}
		let raw: Vec3 = std::array::from_fn(|k| (t.col[0][k] + t.col[1][k] + t.col[2][k]) / 3.);
		let strength = peak(raw);
		let alpha = (t.col[0][3] + t.col[1][3] + t.col[2][3]) / 3.;
		let brightness = strength * alpha;
		if !(0.019..=12.).contains(&brightness) {
			return None;
		}
		let mut color = raw.map(|v| {
			let a = (v / strength).clamp(0., 1.);
			a * (0.39 + 0.61 * a)
		});
		let mut order: [(f32, usize); 3] = std::array::from_fn(|j| {
			let d = sub(t.pos[j], t.pos[(j + 1) % 3]);
			(dot(d, d), j)
		});
		order.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
		let (d, j) = order[0];
		let (extent, width) = (d.sqrt(), order[2].0.sqrt());
		if !(0.048..185.).contains(&extent) || width < 0.003 {
			return None;
		}
		let a = t.pos[j];
		let b = t.pos[(j + 1) % 3];
		if matches!(kind, 30 | 31 | 50..=55) || (kind==26 && t.effect && extent<=2.4*width) {
			return impact::source(t,kind,extent,width,a,b);
		}
		// Blue or green gas is drawn with the game's own picture, like smoke: it gives no light either. Stars, beams and bolts do.
		let gas = matches!(kind, 12..=18) && raw[1].max(raw[2]) > 3. * raw[0] && crate::devtune::f32("gas_light", 1.) > 0.5;
		if gas && !matches!(kind, 13 | 14) {
			return None;
		}
		let center = mul(add(a, b), 0.5);
		let warm = raw[0] > raw[2] * 1.3 && raw[0] > 0.43;
		if warm && matches!(kind, 14..=19) {
			color[1] = 0.105 + 0.685 * color[1];
			color[2] = 0.022 + 0.43 * color[2];
		}
		let strip = matches!(kind, 20 | 21) && extent > 2.65 * width;
		let axis = if strip { mul(sub(a, b), 0.50) } else { [0.; 3] };
		// Near-isotropic emitters, colored accents, and long traveling lines.
		let (reach, size, gain, energy) = match kind {
			13 => (1.32, 0.082, 0.24, 0.116),
			14 => (1.34, 0.109, 0.119, 0.163),
			15 => (2.82, 0.255, 0.183, 0.212),
			16..=18 => (2.47, 0.227, 0.156, 0.292),
			19 => (1.38, 0.221, 0.136, 0.104),
			20 | 21 if strip => (3.14, 0.218, 0.335, 0.264),
			20 | 21 => (1.51, 0.13, 0.26, 0.133),
			22 | 23 => (1.82, 0.128, 0.4, 0.238),
			24 | 25 | 27 | 28 => (1.36, 0.125, 0.267, 0.144),
			26 => (1.44, 0.131, 0.34, 0.359),
			_ => (1.34, 0.187, 0.25, 0.186),
		};
		let w = if strip {
			width.clamp(0.23, 1.58)
		} else {
			extent.min(width * 2.7).min(9.58)
		};
		let reach = (reach * w + 0.28).clamp(0.46, 21.);
		Some(Self {
			kind,
			center,
			axis,
			color,
			reach,
			size: (w * size).clamp(0.033, 2.44),
			hits: 1,
			gas,
			intensity: brightness * gain,
			strength: energy,
		})
	}
}

/// Spare vectors at the end of the existing per-room light buffer. The last
/// two rows remain the original bevel index tail, even for an older shader.
pub(super) fn reserve(bytes: &mut Vec<u8>) {
	if let Some(opt) = super::profile().and_then(|p| p.action.as_ref()).filter(|p| p.flashes > 0) {
		if bytes.len() >= 32 && opt.flashes > 0 {
			let n = bytes.len();
			bytes.resize(n + ROWS * 16, 0);
			bytes.extend_from_within(n - 32..n);
		}
	}
}
#[derive(Default)]
pub(in crate::viewer) struct Lighting {
	drafts: Vec<Cue>,
	chosen: Vec<Cue>,
    #[cfg(feature="scene-winner")]
    extra_live: Vec<Cue>,
	previous: Vec<Cue>,
	pub streaks: Streaks,
	last: f32,
	limit: usize,
	observe: bool,
	frozen: bool,
	step: f32,
}
impl Lighting {
	pub(in crate::viewer) fn begin(&mut self, time: f32, enabled: bool) -> bool {
		self.limit = 0;
        #[cfg(feature="scene-winner")]
        self.extra_live.clear();
		let Some(cfg) = super::profile().and_then(|p| p.action.as_ref()) else {
			return false;
		};
		if cfg.flashes == 0 {
			return false;
		}
		self.limit = usize::from(cfg.flashes).min(LIMIT);
		self.observe = cfg.observe;
		self.drafts.clear();
		if !enabled {
			self.streaks.clear();
			self.chosen.clear();
			self.previous.clear();
			self.last = time;
			return false;
		}
		let dt = time - self.last;
		self.frozen = dt.abs() < 0.00025;
		if !dt.is_finite() || !(0.0..0.176).contains(&dt) {
			self.streaks.clear();
			self.chosen.clear();
			self.previous.clear();
		}
		self.step = if (0.0..0.176).contains(&dt) { dt } else { 0.02 };
		self.last = time;
		self.streaks.begin();
		true
	}
	pub(in crate::viewer) fn consider(&mut self, t: &WorldTri, mark: u8) {
		if self.drafts.len() >= 4096 {
			return;
		}
		if let Some(light) = Cue::layer(t, mark) {
			if matches!(mark, 13 | 19 | 22..=25 | 27 | 28) {
				self.streaks.sample(light);
			}
			self.drafts.push(light);
		}
	}
	pub(in crate::viewer) fn finish(&mut self, eye: Vec3, anchor: Vec3, tick: u64) {
		let rank = |a: &Cue, b: &Cue| b.score(eye, anchor).total_cmp(&a.score(eye, anchor));
		self.drafts.sort_by(rank);
		let mut sum = Vec::<Cue>::with_capacity(96);
		for src in &self.drafts {
			if let Some(light) = sum.iter_mut().find(|x| x.matches(src)) {
				light.blend(src)
			} else if sum.len() < 96 {
				sum.push(*src)
			}
		}
		// Align the new peak immediately. Spatially overlapping decay is a
		// short fill only. It cannot drag an old emitter across the screen.
		if !self.frozen {
			std::mem::swap(&mut self.previous, &mut self.chosen);
		}
		let decay = (-self.step * 22.2).exp();
		for prev in self.previous.iter().take(12) {
			if !matches!(prev.kind, 14..=18 | 26) {
				continue;
			}
			let tail = prev.intensity.min(3.12) * decay;
			if tail < 0.067 {
				continue;
			}
			if let Some(target) = sum.iter_mut().find(|x| x.matches(prev)) {
				target.intensity = target.intensity.max(tail);
			} else if sum.len() < 108 && !self.drafts.is_empty() {
				sum.push(Cue {
					intensity: tail,
					hits: 0,
					..*prev
				});
			}
		}
		sum.sort_by(rank);
        #[cfg(feature="scene-winner")]
        if crate::devtune::f32("r10_live_cues",0.)>0.5 {
            // Reserve the host's afterglow ordering. Fill gaps in the direct
            // list from this draw's remaining live cues only.
            let gaps=sum.iter().take(self.limit).filter(|c|c.hits==0).count();
            self.extra_live.extend(sum.iter().skip(self.limit).filter(|c|c.hits>0).take(gaps).copied());
        }
		sum.truncate(self.limit);
		self.streaks.respond(eye, self.step, self.frozen, &sum);
		self.chosen = sum;
		if self.observe && tick > 0 && tick <= 300 {
			self.note(tick);
		}
	}
	fn note(&self, tick: u64) {
		use std::io::Write;
		let path = format!("plate-samples/l{tick:04}.tsv");
		let Ok(mut f) = std::fs::File::options().create_new(true).write(true).open(path) else {
			return;
		};
		for s in &self.chosen {
			let _ = writeln!(
				f,
				"{}\t{}\t{:.3}\t{:.3}\t{:.3}\t{:?}\t{:?}\t{:?}",
				s.kind,
				s.hits,
				s.power(),
				s.reach,
				s.size,
				s.center,
				s.color,
				s.axis
			);
		}
	}
    #[cfg(feature="scene-winner")]
    pub(in crate::viewer) fn l01_prefix(&self, enabled: bool) -> [[f32;4];28] {
        let mut rows = [[0.;4];28];
        if enabled {
            // Same order and units as send(). Preserve Studio's own tail entries.
            rows[0][0] = self.chosen.len().min(9) as f32;
            for (dst, light) in rows[1..].chunks_exact_mut(3).zip(&self.chosen) {
                dst[0] = row(light.center, light.reach);
                dst[1] = row(light.color, light.power());
                dst[2] = row(light.axis, light.size);
            }
        }
        rows
    }
    /// Same current scene-layer emitters as the Studio light buffer.
    #[cfg(feature="scene-winner")]
    pub(in crate::viewer) fn emitters(&self) -> impl Iterator<Item=scene_winner::DynamicLight> + '_ {
        self.chosen.iter().take(self.limit).chain(&self.extra_live).filter(|c| c.hits > 0).map(|c| scene_winner::DynamicLight {
            position: c.center, radius: c.reach, rgb: c.color, intensity: c.power(),
            half_segment: c.axis, soft_radius: (0.087+2.25*c.size*c.size).sqrt(),
        })
    }
	pub(in crate::viewer) fn send(&self, q: &GatedQueue, b: &wgpu::Buffer) {
		if self.limit == 0 || b.size() < ((ROWS + 2) * 16) as u64 {
			return;
		}
		let mut data = [[0f32; 4]; ROWS];
		data[0] = [self.chosen.len() as f32, self.step, self.last, MAGIC];
		for (dst, light) in data[1..].chunks_exact_mut(3).zip(&self.chosen) {
			dst[0] = row(light.center, light.reach);
			dst[1] = row(light.color, light.power());
			dst[2] = row(light.axis, light.size);
		}
		q.write_buffer(b, b.size() - ((ROWS + 2) * 16) as u64, bytemuck::cast_slice(&data));
	}
}
impl super::super::Gpu {
	pub(in crate::viewer) fn studio_lights(&mut self, eye: Vec3) {
		let layer = &mut self.metalenv.studio;
		layer.view = Some(eye);
		layer.lighting.send(&self.queue, &layer.lights);
	}
}
