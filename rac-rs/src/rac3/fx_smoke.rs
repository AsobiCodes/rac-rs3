//! Matched grey program-2 puffs. Only a complete billboard pair may leave
//! the retail draw, and only after the engine confirms it took that sprite.
use crate::fx_motion::Billboard;
use rac_engine::prims::{FX_TEX, Sprite};
use rac_engine::smoke_rows::SmokeRow;
use rac_engine::viewer::Gpu;
use rac_engine::viewer::gpu::layer_fx::{PoolQuad, WorldTri};
use std::collections::HashMap;

// PAL quicksaves 33/34: type 22 texture 13 is grey alpha-over smoke.
// Type 23 texture 0 is additive glow and must stay in the layer pass.
pub const KIND: u8 = 22;
const TEXTURE: u8 = 13;
pub static ROWS: &[SmokeRow] = &[SmokeRow {
	kind: KIND,
	tex: TEXTURE,
	grey_only: true,
	radius: 0.5,
	density: 1.0,
	rise: 1.0,
	billow: 0.35,
}];

pub fn enabled() -> bool {
	let g = crate::options::graphics();
	g.lighting != 0 && g.particles && rac_engine::smoke_option::level() > 0
}

#[derive(Clone, Copy)]
pub struct Puff {
	index: u16,
	colour: [f32; 4],
	rot: f32,
	fade: u8,
	kind: u8,
	tex: u8,
}

pub type Puffs = HashMap<[u32; 3], Puff>;

pub fn note(puffs: &mut Puffs, i: usize, s: &[u8]) {
	if s[0] != KIND || s[1] & 0x83 != 0 || s[2] != TEXTURE || s[3] != 0x44 || s[7] == 0 {
		return;
	}
	let colour = std::array::from_fn(|k| s[4 + k] as f32 / 128.0);
	let [r, g, b, _] = colour;
	if rac_engine::smoke_rows::saturation([r, g, b]) > rac_engine::smoke_rows::GREY_LIMIT {
		return;
	}
	insert(puffs, i, s, KIND, colour);
}

/// A particle of a body set alight (fire_puffs.rs).
pub fn note_fire(puffs: &mut Puffs, i: usize, s: &[u8], kind: u8) {
	insert(puffs, i, s, kind, std::array::from_fn(|k| s[4 + k] as f32 / 128.0));
}

fn insert(puffs: &mut Puffs, i: usize, s: &[u8], kind: u8, colour: [f32; 4]) {
	let key = std::array::from_fn(|k| u32::from_le_bytes(s[16 + 4 * k..20 + 4 * k].try_into().unwrap()));
	puffs.insert(
		key,
		Puff {
			index: i as u16,
			colour,
			rot: s[8] as f32 * std::f32::consts::TAU / 256.0,
			fade: s[9],
			kind,
			tex: s[2],
		},
	);
}

#[derive(Default)]
pub struct Batch {
	pub sprites: Vec<Sprite>,
	pub slots: Vec<u16>,
	pub types: Vec<u8>,
	pub texs: Vec<u8>,
	owners: Vec<usize>,
}

fn order(a: &Billboard, b: &Billboard) -> Option<[(usize, usize); 4]> {
	if a.centre != b.centre {
		return None;
	}
	let mut shared = (0..3).filter(|&i| b.xy.contains(&a.xy[i]));
	let (x, y) = (shared.next()?, shared.next()?);
	let u = (0..3).find(|&i| !b.xy.contains(&a.xy[i]))?;
	let v = (0..3).find(|&i| !a.xy.contains(&b.xy[i]))?;
	Some([(0, x), (1, v), (0, y), (0, u)])
}

impl Batch {
	pub fn prepare(g: &mut Gpu, w: &[WorldTri], boards: &[Option<Billboard>], puffs: &Puffs) -> Self {
		let mut batch = Self::default();
		let mut quads = Vec::new();
		let mut next = 0;
		for (i, pair) in boards.windows(2).enumerate() {
			if i < next {
				continue;
			}
			let [Some(a), Some(b)] = pair else { continue };
			let Some(p) = puffs.get(&a.centre.map(f32::to_bits)) else {
				continue;
			};
			let Some(q) = order(a, b) else { continue };
			let (t, u) = (&w[i], &w[i + 1]);
			if t.id != u.id || (p.kind == KIND && (t.additive || u.additive)) || t.additive != u.additive || t.replace || u.replace || t.depth != u.depth {
				continue;
			}
			let Some(key) = g.layer_key(t.id, t.depth) else { continue };
			let corners = q.map(|(j, k)| w[i + j].pos[k]);
			let size = (0..3).map(|k| (corners[1][k] - corners[0][k]).powi(2)).sum::<f32>().sqrt();
			if !size.is_finite() || size <= 0.0 {
				continue;
			}
			let pos = std::array::from_fn(|k| corners.iter().map(|p| p[k]).sum::<f32>() * 0.25);
			quads.push(PoolQuad {
				pos: corners,
				uv: q.map(|(j, k)| w[i + j].uv[k]),
				col: q.map(|(j, k)| w[i + j].col[k]),
			});
			batch.sprites.push(Sprite {
				pos,
				size,
				rot: p.rot,
				colour: p.colour,
				tex: FX_TEX + key,
				additive: t.additive,
				pool: Some(p.fade),
				flat: false,
			});
			batch.slots.push(p.index);
			batch.types.push(p.kind);
			batch.texs.push(p.tex);
			batch.owners.push(i);
			next = i + 2;
		}
		g.set_pool_quads(quads);
		batch
	}

	/// `more`: triangles of ours laid over the field's.
	pub fn finish(&self, g: &mut Gpu, w: &[WorldTri], more: &[WorldTri]) {
        // The filter below removes the pairs the engine drew as smoke or as fire on a body.
        g.wfx.flash_layers(w);
		if self.owners.is_empty() && more.is_empty() {
			g.set_ordered_layer_tris(w);
			g.bind_lash_art();
			return;
		}
		if crate::fx_lights::log_on() && !self.owners.is_empty() {
			eprintln!(
				"rac3: smoke: {} matched pairs, {} taken",
				self.owners.len(),
				g.pool_taken().iter().filter(|&&v| v).count()
			);
		}
		let mut skip = vec![false; w.len()];
		for (&i, &taken) in self.owners.iter().zip(g.pool_taken()) {
			if taken {
				skip[i..i + 2].fill(true);
			}
		}
		let kept: Vec<_> = w
			.iter()
			.zip(skip)
			.filter(|(_, drop)| !drop)
			.map(|(t, _)| t)
			.chain(more)
			.map(|t| WorldTri { tex: t.tex.clone(), ..*t })
			.collect();
		g.set_ordered_layer_tris(&kept);
		g.bind_lash_art();
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	#[test]
	fn alpha_over_only() {
		let mut puffs = Puffs::new();
		let mut s = [0; 64];
		s[..8].copy_from_slice(&[23,32,0,72,62,62,70,127]);
		note(&mut puffs, 0, &s);
		assert!(puffs.is_empty());
		s[..8].copy_from_slice(&[22,32,13,72,63,63,63,30]);
		note(&mut puffs, 1, &s);
		assert!(puffs.is_empty());
		s[3] = 68;
		note(&mut puffs, 2, &s);
		assert_eq!(puffs[&[0;3]].index, 2);
	}

	#[test]
	fn requires_two_shared_corners_and_one_anchor() {
		let a = Billboard {
			centre: [1.; 3],
			xy: [[0., 0.], [1., 0.], [1., 1.]],
			pull: [0.; 3],
		};
		let mut b = Billboard {
			xy: [[0., 0.], [1., 1.], [0., 1.]],
			..a
		};
		assert_eq!(order(&a, &b), Some([(0, 0), (1, 2), (0, 2), (0, 1)]));
		assert!(order(&a, &a).is_none());
		b.centre[0] += 1.;
		assert!(order(&a, &b).is_none());
	}
}
