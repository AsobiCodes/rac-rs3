//! R&C3 effect redraws. Adapted from R&C2 host/ov_blend.rs. The world and
//! camera share the same two fields here, so there is no extrapolation.
//! Store original positions separately: repeated redraws never feed their
//! blended positions back into the next field.
use crate::addrs::View;
use rac_engine::viewer::gpu::layer_fx::{motion, WorldTri};

mod prior;

#[path = "fx_ordnance.rs"]
pub(crate) mod ordnance;
use rac_engine::viewer::wfx::feed;
type Vec3 = [f32; 3];
type Corners = [Vec3; 3];

/// A camera-facing quad has one world centre. Keep its radius in world
/// units, so zoom and the late mouse turn use the same projection as props.
#[derive(Clone, Copy)]
pub(super) struct Billboard {
	pub centre: Vec3,
	pub xy: [[f32; 2]; 3],
	pub pull: [f32; 3],
}

impl Billboard {
	fn draw(&self, v: &View) -> Corners {
		std::array::from_fn(|i| {
			let [x, y] = self.xy[i];
			let at: Vec3 = std::array::from_fn(|k| self.centre[k] + x * v.basis[k][0] + y * v.basis[k][1]);
			let d: Vec3 = std::array::from_fn(|k| at[k] - v.eye[k]);
			let len = d.iter().map(|x| x * x).sum::<f32>().sqrt();
			let bias = (self.pull[i] / len.max(1e-4)).min(0.25);
			std::array::from_fn(|k| at[k] - d[k] * bias)
		})
	}

	fn between(&self, b: &Self, t: f32) -> Self {
		let lerp = |a: f32, b: f32| a + (b - a) * t;
		Self {
			centre: std::array::from_fn(|k| lerp(self.centre[k], b.centre[k])),
			xy: std::array::from_fn(|k| std::array::from_fn(|j| lerp(self.xy[k][j], b.xy[k][j]))),
			pull: std::array::from_fn(|k| lerp(self.pull[k], b.pull[k])),
		}
	}
}

#[derive(Default)]
pub(super) struct History {
	key: Option<(u64, u32)>,
	latest: Vec<WorldTri>,
	spare: Vec<WorldTri>,
	original: Vec<Corners>,
	sprites: Vec<Option<Billboard>>,
	older: Vec<Corners>,
	old_sprites: Vec<Option<Billboard>>,
	partners: Vec<Option<usize>>,
	matcher: motion::Matcher,
	pub(super) placement: rac_engine::viewer::gpu::layer_fx::projection::Packet<Billboard>,
	ordnance: ordnance::Layers,
	eye: Vec3,
	/// Moving bodies of the field pushed next (fx_carriers.rs).
	pub carriers: Vec<crate::fx_carriers::Carrier>,
}

impl History {
	/// The previous triangle allocation and the two-fields-old billboard
	/// allocation are free once the last redraw of this field has finished.
	pub fn buffers(&mut self, n: usize) -> (Vec<WorldTri>, Vec<Option<Billboard>>) {
		let mut tris = std::mem::take(&mut self.spare);
		let mut boards = std::mem::take(&mut self.old_sprites);
		boards.clear();
		tris.reserve(n);
		boards.reserve(n);
		(tris, boards)
	}

	pub fn push(&mut self, field: u64, level: u32, tris: Vec<WorldTri>, sprites: Vec<Option<Billboard>>) {
		debug_assert_eq!(sprites.len(), tris.len());
		let consecutive = self.key.is_some_and(|(k, l)| k.checked_add(1) == Some(field) && l == level);
		self.key = Some((field, level));
		self.partners.clear();
		let armed = feed::wanted() && rac_engine::wfx_option::enabled();
		if consecutive && (crate::options::smoothing() || armed) {
			for (p, pos) in self.latest.iter_mut().zip(&self.original) {
				p.pos = *pos;
			}
			let _span = rac_engine::viewer::profile::span("packet_pairs");
			if rac_engine::devtune::f32("packet_match", 0.) > 0.5 {
				self.matcher.pair_parallel(&self.latest, &tris, motion::Selection::Translucent, &mut self.partners);
			} else if rac_engine::devtune::f32("packet_share", 0.) > 0.5 {
				self.matcher.pair(&self.latest, &tris, motion::Selection::Translucent, &mut self.partners);
			} else {
				self.partners = motion::pairs(&self.latest, &tris, motion::Selection::Translucent);
			}
		}
		if armed {
			self.ordnance.update(&tris, &sprites, &self.sprites, &self.partners, self.eye, !consecutive, &self.carriers);
		} else {
			self.ordnance = Default::default();
		}
		if !crate::options::smoothing() { self.partners.clear(); }
		std::mem::swap(&mut self.older, &mut self.original);
		self.original.clear();
		self.original.extend(tris.iter().map(|p| p.pos));
		self.old_sprites = std::mem::replace(&mut self.sprites, sprites);
		self.spare = std::mem::replace(&mut self.latest, tris);
		self.spare.clear();
		static LOG: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
		if *LOG.get_or_init(|| std::env::var_os("RAC3_LAYERBLEND").is_some()) {
			eprintln!(
				"layerblend field {field} level {level} tris {} sprites {} paired {}",
				self.latest.len(),
				self.sprites.iter().flatten().count(),
				self.partners.iter().flatten().count()
			);
		}
	}

	pub(super) fn boards(&self) -> &[Option<Billboard>] { &self.sprites }
	pub(super) fn field(&self) -> Option<u64> { self.key.map(|k| k.0) }
	pub(super) fn placed(&self) -> &[WorldTri] { &self.latest }

	pub fn at(&mut self, shown: Option<&View>, fraction: Option<f32>) -> &[WorldTri] {
		if let Some(v) = shown { self.eye = v.eye; }
		if feed::wanted() { feed::placed(if shown.is_some() { self.ordnance.display(fraction) } else { &[] }); }
		let t = fraction.filter(|t| (0.0..1.0).contains(t));
		for (i, p) in self.latest.iter_mut().enumerate() {
			let prev = t.and_then(|t| self.partners.get(i).copied().flatten().map(|j| (j, t)));
			let current = self.original[i];
			p.pos = if let (Some(v), Some(b)) = (shown, self.sprites[i]) {
				let b = prev.and_then(|(j, t)| self.old_sprites[j].map(|a| a.between(&b, t))).unwrap_or(b);
				b.draw(v)
			} else if let Some((j, t)) = prev.filter(|(j, _)| self.sprites[i].is_none() && self.old_sprites[*j].is_none()) {
				let a = self.older[j];
				motion::interpolate(&a, &current, t)
			} else {
				current
			};
		}
		&self.latest
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn reuse_preserves_live_history_and_discards_old_entries() {
		let mut h = History::default();
		for f in 1..=4 {
			let (mut a, mut b) = h.buffers(2300);
			assert!(a.is_empty() && b.is_empty());
			assert!(a.capacity() >= 2300 && b.capacity() >= 2300);
			a.push(tri(1, f as f32));
			b.push(None);
			h.push(f, 12, a, b);
			assert_eq!(h.at(None, None)[0].pos[0][0], f as f32);
		}
	}

	fn tri(id: u64, x: f32) -> WorldTri {
		let tex = std::sync::Arc::new(rac_formats::level::Texture {
			w: 1,
			h: 1,
			rgba: vec![[255; 4]],
		});
		WorldTri {
			fog: [255.0; 3],
			pos: [[x, 0.0, 0.0], [x, 1.0, 0.0], [x, 0.0, 1.0]],
			uv: [[0.0; 2]; 3],
			col: [[1.0; 4]; 3],
			id,
			tex,
			additive: false,
			depth: true,
			effect: true,
			replace: false,
			zwrite: false,
			alpha: Default::default(),
		}
	}

	#[test]
	fn repeat_redraws_never_drift_or_blend_across_a_gap() {
		let mut h = History::default();
		for (f, x) in [(1, 0.), (2, 1.)] {
			h.push(f, 2, vec![tri(1, x)], vec![None]);
		}
		// The game setting can be off during a test. Supply the known match.
		h.partners = vec![Some(0)];
		for t in [0.25, 0.75, 0.0, 1.0] {
			assert_eq!(h.at(None, Some(t))[0].pos[0][0], t);
		}
		h.push(4, 2, vec![tri(1, 1.1)], vec![None]);
		assert!(h.partners.is_empty());
		h.push(5, 3, vec![tri(1, 1.2)], vec![None]);
		assert!(h.partners.is_empty());
	}
	#[test]
	fn redraw_faces_new_camera_without_moving_the_emitter() {
		let v = View {
			eye: [0.; 3],
			basis: [[0., 0., 1.], [-1., 0., 0.], [0., -1., 0.]],
			fx: 400.,
			fy: 400.,
			half: [256., 224.],
		};
		let b = Billboard {
			centre: [8., 0., 0.],
			xy: [[-1., 0.], [1., 0.], [0., 1.]],
			pull: [0.; 3],
		};
		assert_eq!(b.draw(&v), [[8., 1., 0.], [8., -1., 0.], [8., 0., -1.]]);
	}
}
