//! Attribute the complete pair of PAL draw lists while a live Enhanced
//! sweep owns the stage. A clipped quad may be a fan, or absent entirely.
//! The texture slots alone are shared with unrelated particle effects.
use super::{CONNECTOR, TRAIL, Retail, Runs, WorldTri, Lens, V, d2, id, layer_fx};
type Source = Option<(u8, u64)>;
const DARK: (u8, u64) = (0x0e, 0x8000000044);

fn connector(t: &WorldTri, src: Source, selector: u8) -> bool {
	if t.effect || !t.depth || t.replace || t.zwrite { return false; }
	let dark = selector >= 4;
	if src != Some(if dark { DARK } else { CONNECTOR }) || t.additive == dark { return false; }
	t.col.iter().all(|c| {
		if dark { return c[3] == 127. / 128. && c[..3] == [0.; 3]; }
		if c[3] != 95. / 128. { return false; }
		let close = |x: f32, y: f32| (x - y).abs() <= 0.00002;
		if selector < 2 {
			close(c[0], 4. * c[2]) && (close(c[1], 2. * c[2]) || close(c[1], c[2]))
		} else {
			close(c[2], 4. * c[0]) && close(c[1], 2. * c[0])
		}
	})
}

// The hand owns the first connector. Clipping can leave only one of
// the two passes, so accept any surviving end near a measured joint.
fn anchored(chain: &[WorldTri], anchors: &[Option<[V; 2]>], lens: Lens) -> bool {
	chain.iter().any(|t| t.pos.iter().any(|&v| {
		lens.project(v).is_some() && anchors.iter().flatten().flatten().any(|&p| d2(p, v) < 1.)
	}))
}

fn accent(t: &WorldTri, rgb: [u8; 3]) -> bool {
	// The zero-width tip fades to black. FIX is applied after clipping
	// and vertex colour quantization, then all channels share the fog.
	let peak = rgb.into_iter().max().unwrap_or(1) as f32;
	t.col.iter().all(|c| {
		let k = c[0].max(c[1]).max(c[2]) / peak;
		c[3] == 1. && k <= 1. / 128. + 0.00002 &&
			(0..3).all(|j| (c[j] - rgb[j] as f32 * k).abs() <= 2. / 128.)
	})
}

fn trail_len(tris: &[WorldTri], src: &[Source], start: usize, selector: u8) -> usize {
	let Some(t) = tris.get(start) else { return 0 };
	// The two FIX registers alternate. Each run of triangles with the
	// same register is one clipped pass, regardless of fan winding.
	let mut i = start;
	let max = if selector >= 3 { 16 } else { 8 };
	for spans in 0..max {
		let pair = i;
		let colours = match selector {
			0 | 1 => [[78; 3], [51, 6, 6]],
			2 | 3 => [[78; 3], [13, 26, 51]],
			_ => [[0, 0, 157], [3, 3, 51]],
		};
		let extra = if selector == 3 { [[78; 3], [51, 6, 6]] } else { [[78; 3], [6, 6, 51]] };
		let (mut a, mut b) = (spans < 8, selector >= 3);
		for pass in 0..2 {
			let begin = i;
			while src.get(i) == Some(&Some(TRAIL[pass])) {
				let q = &tris[i];
				if q.id != t.id || q.effect || !q.depth || !q.additive || q.replace || q.zwrite {
					return pair - start;
				}
				a &= accent(q, colours[pass]);
				b &= accent(q, extra[pass]);
				i += 1;
			}
			if i == begin || (!a && !b) { return pair - start; }
		}
	}
	i - start
}

impl Retail {
	pub(super) fn owned_lash(&mut self, tris: &[WorldTri], sources: &[Source], edges: super::super::feed::LashEdges, lens: Lens) -> bool {
		if sources.len() != tris.len() { return false; }
		let Some(view) = self.view else { return false };
		let mut i = 0;
		while i < tris.len() {
			let first = &tris[i];
			if !connector(first, sources[i], view.selector) { i += 1; continue; }
			let start = i;
			while i < tris.len() && tris[i].id == first.id && connector(&tris[i], sources[i], view.selector) { i += 1; }
			let links = &tris[start..i];
			if links.len() < 2 || links.len() > 18 * 6 || !anchored(links, &edges.connector, lens) { continue; }
			let tails = trail_len(tris, sources, i, view.selector);
			// A lone coincident sprite from the same material is insufficient.
			if tails == 0 && links.len() < 8 { continue; }
			self.art_ids = [Some(first.id), (tails > 0).then(|| tris[i].id)];
			self.owned_links = links.len();
			self.strip_tris.extend(tris[start..i+tails].iter().map(|t| (id(t.pos, t.uv), t.col)));
			let [u, v] = first.uv[0].map(|x| x - x.round());
			self.phase = Some(if u.abs() >= v.abs() { u } else { v });
			return true;
		}
		// If the hand is behind the camera the trail can remain on screen
		// alone. Require both FIX passes and a match to the measured trail.
		for (i, &source) in sources.iter().enumerate() {
			if source != Some(TRAIL[0]) || i > 0 && sources[i-1] == source { continue; }
			let n = trail_len(tris, sources, i, view.selector);
			if n < 4 || !anchored(&tris[i..i+n], &edges.trail, lens) { continue; }
			self.art_ids = [None, Some(tris[i].id)];
			self.strip_tris.extend(tris[i..i+n].iter().map(|t| (id(t.pos, t.uv), t.col)));
			return true;
		}
		false
	}

	// Ordered upload may split a clipped fan across batches. Match the exact
	// projected triangles, colours and texture key, never every use of a slot.
	pub(super) fn hide_owned(&mut self, runs: &mut Runs, field: u32) {
		let mut count = [0; 2];
		let mut used = vec![false; self.strip_tris.len()];
		for (&key, verts) in runs.iter_mut() {
			if key.0 & layer_fx::ORDERED_LAYER == 0 || layer_fx::early(key.2) { continue; }
			let Some(kind) = self.art_keys.iter().position(|k| *k == Some(key.2)) else { continue };
			let range = if kind == 0 { 0..self.owned_links } else { self.owned_links..self.strip_tris.len() };
			for i in (0..verts.len() / 4).map(|k| k * 4) {
				let q = &verts[i..i+4];
				let tri = id([q[0].pos, q[1].pos, q[2].pos], [q[0].uv, q[1].uv, q[2].uv]);
				let Some(j) = range.clone().find(|&j| !used[j] && self.strip_tris[j].0 == tri &&
					self.strip_tris[j].1 == [q[0].colour, q[1].colour, q[2].colour]) else { continue };
				self.original.entry(key).or_insert_with(|| verts.clone());
				for v in &mut verts[i..i+4] { v.colour = [0.; 4]; }
				used[j] = true;
				count[kind] += 1;
			}
		}
		if crate::devtune::f32("wfx_dump_lamps", 0.) > 0. {
			eprintln!("[wfx lash owned] field {field} links {}/{} trail {}/{}", count[0], self.owned_links, count[1], self.strip_tris.len()-self.owned_links);
		}
	}
}
