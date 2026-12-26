//! [PC] Enhanced ice: Hoven's ice floes, ice blocks and icicles get a cold gloss that follows the camera,
//! a fresnel rim, light through their thin edges and small sparkles (`ice_look` in the world shader, viewer.rs). No retail
//! colour changes: the look only adds light on top of the retail texel x baked colour.
//!
//! The ice is picked by texture: at load every tie and shrub vertex remembers the texture key of a face that uses it
//! (`vertex_keys`); once the level is known, `retag` marks the vertices on the level's ice textures (`ice_keys`) by moving their
//! class tag (vertex light w) from -3 / -2 / 0 to -3.25 / -2.25 / -0.25, inside the original fog class. The look runs only while the
//! gate (`ICE_GATE`) is Enhanced (`flag`, the uniform eye w).

use crate::mesh::Mesh;

mod soft;
pub(super) use self::soft::soft_keys;

/// Which Graphics row turns the ice on (`ICE_GATE`; Water = only while Water is Enhanced too).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Gate {
	Lighting,
	Water,
}

pub(super) const ICE_GATE: Gate = Gate::Lighting;

/// The look (`ice_look` in viewer.rs): 1 = a cold gloss that follows the camera and a fresnel rim, 2 = also light through
/// the thin edges and sparkles, 3 = all of it stronger.
pub(super) const ICE_LOOK: f32 = 2.0;

/// How far the ice mark moves the class tag (tie -3, shrub -2).
pub(super) const MARK: f32 = 0.25;

/// Per vertex of a batch (`n` vertices, each mesh starting at its offset), the bare texture key of a face using it (u32::MAX: none).
pub(super) fn vertex_keys<'a>(meshes: impl Iterator<Item = (&'a Mesh, usize)>, n: usize) -> Vec<u32> {
	let mut keys = vec![u32::MAX; n];
	for (m, at) in meshes {
		for &(key, f) in &m.faces {
			for v in f {
				if let Some(k) = keys.get_mut(at + v as usize) {
					*k = crate::shrubs::bare_key(key);
				}
			}
		}
	}
	keys
}

/// The level's ice textures: (tie keys, shrub keys) (the pack's `Looks::ice_keys`).
pub(super) fn ice_keys(level: usize) -> (&'static [u32], &'static [u32]) {
	(crate::looks::get().ice_keys)(level)
}

/// Marks the vertices of class `base` (-3 tie, -2 shrub) whose key is in `ice` (the ice mark) or in `soft` (the soft-alpha mark of
/// `soft.rs`, no ice look and no crisp alpha) and clears the rest; true when any changed.
pub(super) fn retag(verts: &mut [super::Vertex], keys: &[u32], ice: &[u32], soft: &[u32], base: f32) -> bool {
	let mut changed = false;
	for (v, k) in verts.iter_mut().zip(keys) {
		let w = v.light[3];
		// A batch of ties can have baked vertex colours but no Lit record.
		// Preserve the distance fog fallback. A -3 tag would make it read
		// the missing instance centre as a position at the world origin.
		let base = if base == -3.0 && (w == 0.0 || w == -MARK) { 0.0 } else { base };
		if (w - base).abs() > 0.4 {
			continue;
		}
		let want = if ice.contains(k) { base - MARK } else if soft.contains(k) { base - soft::SOFT_MARK } else { base };
		if w != want {
			v.light[3] = want;
			changed = true;
		}
	}
	changed
}

/// The uniform eye w: 1 off, 1 + `ICE_LOOK` the ice look.
pub(super) fn flag(level: usize) -> f32 {
	let (t, s) = ice_keys(level);
	if t.is_empty() && s.is_empty() {
		return 1.0;
	}
	let g = crate::gfx::graphics();
	let post = g.enhanced() && !crate::viewer::pipe_guard::off(crate::viewer::pipe_guard::Effect::Post); // [PC] a refused Post (pipe_guard.rs) = the Classic picture
	let on = match ICE_GATE {
		Gate::Lighting => post,
		Gate::Water => post && g.water,
	};
	if crate::splitview::fx(on) { 1.0 + ICE_LOOK } else { 1.0 }
}
