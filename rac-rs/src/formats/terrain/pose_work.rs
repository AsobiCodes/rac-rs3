use super::{TfragLods, morph_weights};

/// Per-worker storage. Every active range is rebuilt from the current fragment.
#[derive(Default)]
pub struct PoseWork {
	pos: Vec<[f32; 3]>,
	col: Vec<[f32; 4]>,
	source: Vec<usize>,
}
impl PoseWork {
	pub fn visit(
		&mut self,
		l: &TfragLods,
		code: u8,
		t: [f32; 3],
		cc60: f32,
		cols: &[[f32; 4]],
		z: impl Fn([f32; 3]) -> f32,
		mut emit: impl FnMut(usize, [f32; 3], [f32; 4], [f32; 2]),
	) {
		let nv = match code {
			6 => l.far.positions.len(),
			8 | 0xa => l.mid.positions.len(),
			_ => l.near.positions.len(),
		};
		let Self { pos, col, source } = self;
		pos.clear();
		pos.extend_from_slice(&l.pos_world);
		col.clear();
		col.extend_from_slice(cols);
		let bands = [
			(matches!(code, 8 | 0xa | 0xe), t[1], t[0]),
			(matches!(code, 0xe | 0x10), t[2], t[1]),
		];
		for (st, (on, lo, hi)) in bands.into_iter().enumerate() {
			if !on {
				continue;
			}
			for &[k, a, b] in &l.morph[st] {
				let (k, a, b) = (k as usize, a as usize, b as usize);
				let (x, y) = morph_weights(z(l.pos_world[k]), lo, hi);
				pos[k] = std::array::from_fn(|j| x * (pos[a][j] + pos[b][j]) + y * l.pos_world[k][j]);
				col[k] = std::array::from_fn(|j| x * (col[a][j] + col[b][j]) + y * cols[k][j]);
			}
		}
		let snap = match code {
			8 => Some((0, t[0])),
			0xe => Some((1, t[1])),
			_ => None,
		};
		if let Some((st, edge)) = snap {
			let tp = edge * cc60;
			source.clear();
			source.extend(0..nv);
			let past = |d: f32| d < 0.0 && d.is_normal();
			for &[i, a, b] in &l.snap[st] {
				let (i, b) = (i as usize, b as usize);
				if i >= nv || b >= nv {
					continue;
				}
				let (wa, wb) = (cc60 * z(pos[a as usize]), cc60 * z(pos[l.vert_pos[source[b]] as usize]));
				if past(wa - tp) && past(wb - tp) {
					// Preserve sequential collapse, including chains and later changes to b.
					source[i] = source[b];
				}
			}
		}
		for i in 0..nv {
			let from = if snap.is_some() { source[i] } else { i };
			let p = l.vert_pos[from] as usize;
			emit(i, pos[p], col[p], l.near.uvs[from]);
		}
	}
}
