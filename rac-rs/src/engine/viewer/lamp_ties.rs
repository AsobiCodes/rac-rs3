//! [PC] The lit faces of scenery the game moves or hides at run time (landing ships, lifts, doors: `Gpu::move_tie`, `Gpu::hide_tie`).
//! The faces lie in one buffer at their place in the level file; those of such a body follow it here, and fold to nothing while the
//! game hides it. A body whose lamps the game lets pulse or switches (`Gpu::tint_ties`) shows them in that colour. Holds for every map and body, for the light of the new scenery (lamp_shine.rs) as for the original glow.
use super::*;

pub(super) struct Lit {
	tie: usize,
	/// First vertex in the buffer, and the vertices at the file place.
	first: u32,
	home: Vec<GlowVert>,
	/// What was written last: hidden, the affine from the file place, and the colour the game gave it.
	now: (bool, Option<[f64; 12]>, Option<[u8; 3]>),
}

/// The lit faces of `runs` that belong to a body, in the order `upload` puts them into the buffer.
pub(super) fn lit(runs: &[&GlowRun]) -> Vec<Lit> {
	let (mut out, mut first) = (Vec::new(), 0u32);
	for r in runs {
		for (tie, at) in &r.ties {
			if let Some(v) = r.verts.get(at.start as usize..at.end as usize) {
				out.push(Lit { tie: *tie as usize, first: first + at.start, home: v.to_vec(), now: (false, None, None) });
			}
		}
		first += r.verts.len() as u32;
	}
	out
}

fn moved(v: &GlowVert, a: &[f64; 12]) -> GlowVert {
	GlowVert { pos: std::array::from_fn(|r| ((0..3).map(|k| a[3 * k + r] * v.pos[k] as f64).sum::<f64>() + a[9 + r]) as f32), uv: v.uv, col: v.col }
}

impl super::super::Gpu {
	/// The ties whose lit faces the game colours itself now, and the colour (0x80 = the picture's own); all others keep the level file's.
	/// `RAC_TUNE=lamp_pulse=0`: off.
	pub fn tint_ties(&mut self, now: std::collections::BTreeMap<usize, [u8; 3]>) {
		let r = &mut self.retail_glow;
		if r.tint.len() != now.len() {
			let lit = r.src.as_ref().map_or(0, |s| s.ties.iter().filter(|l| now.contains_key(&l.tie)).map(|l| l.tie).collect::<std::collections::HashSet<_>>().len());
			eprintln!("lamp pulse: level {}: the game colours {} pieces of scenery itself, {lit} of them have lit faces", self.level, now.len());
		}
		r.tint = now;
	}
}

impl RetailGlow {
	/// How far the new scenery stands in front of each lit face (lamp_reach.rs), as soon as it is measured. Before `follow_ties`, which then
	/// writes the bodies that are elsewhere anew.
	pub(in crate::viewer) fn take_reach(&mut self, queue: &presenter::GatedQueue, level: usize) {
		let _span = crate::viewer::profile::span("lamp_reach_cpu");
		let Some(src) = self.src.as_mut() else { return };
		let stamp = crate::viewer::lamp_reach::stamp(level);
		if src.reach == stamp || stamp == 0 {
			return;
		}
		src.reach = stamp;
		crate::viewer::lamp_reach::write(level, &mut src.faces);
		queue.write_buffer(&src.vb, 0, bytemuck::cast_slice(&src.faces));
		for l in &mut src.ties {
			let (first, n) = (l.first as usize, l.home.len());
			l.home.copy_from_slice(&src.faces[first..first + n]);
			l.now = (false, None, None);
		}
	}

	/// Once a frame, before the faces are drawn. Writes only what changed. `low` = metres the new scenery has the body lower than the
	/// game (coverage/moved.rs: its floor stands under the feet).
	pub(in crate::viewer) fn follow_ties(&mut self, queue: &presenter::GatedQueue, s: &crate::viewer::Scene, low: impl Fn(usize) -> f64) {
		let _span = crate::viewer::profile::span("lamp_ties_cpu");
		let Some(src) = self.src.as_mut() else { return };
		let pulse = crate::devtune::f32("lamp_pulse", 1.) > 0.5;
		for l in &mut src.ties {
			let mut want = (s.tie_hid.get(l.tie).copied().unwrap_or(false), s.tie_home.get(&l.tie).map(|h| h.want), self.tint.get(&l.tie).copied().filter(|_| pulse));
			let down = low(l.tie);
			if down != 0. {
				want.1.get_or_insert([1., 0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0.])[11] -= down;
			}
			if want == l.now {
				continue;
			}
			let mut v: Vec<GlowVert> = match want {
				(true, ..) => vec![GlowVert { pos: [0.; 3], uv: [0.; 2], col: [0; 4] }; l.home.len()],
				(_, Some(a), _) => l.home.iter().map(|v| moved(v, &a)).collect(),
				_ => l.home.clone(),
			};
			if let Some(c) = want.2 {
				v.iter_mut().for_each(|v| v.col = [c[0], c[1], c[2], v.col[3] | 0x80]);
			}
			queue.write_buffer(&src.vb, l.first as u64 * std::mem::size_of::<GlowVert>() as u64, bytemuck::cast_slice(&v));
			l.now = want;
		}
	}
}
