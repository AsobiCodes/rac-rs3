//! Split pure per-triangle placement, preserving the capture order and
//! the alignment of the surviving triangles, sprite records and sources.
use super::{LayerTri, WorldTri};
use rayon::prelude::*;

type Sources = Vec<Option<(u8, u64)>>;

struct Part<B> {
	world: Vec<WorldTri>,
	boards: Vec<Option<B>>,
	sources: Sources,
}

pub struct Packet<B> {
	scratch: Vec<Part<B>>,
}

impl<B> Default for Packet<B> {
	fn default() -> Self { Self { scratch: Vec::new() } }
}

fn fill<B>(tris: &[LayerTri], world: &mut Vec<WorldTri>, boards: &mut Vec<Option<B>>,
	sources: &mut Sources, place: &impl Fn(&LayerTri) -> Option<(WorldTri, Option<B>)>) {
	world.reserve(tris.len());
	boards.reserve(tris.len());
	sources.reserve(tris.len());
	for t in tris {
		if let Some((w, sprite)) = place(t) {
			world.push(w);
			boards.push(sprite);
			sources.push(t.lash_source);
		}
	}
}

impl<B: Send> Packet<B> {
	pub fn place(&mut self, tris: &[LayerTri], world: &mut Vec<WorldTri>, boards: &mut Vec<Option<B>>,
		sources: &mut Sources, place: impl Fn(&LayerTri) -> Option<(WorldTri, Option<B>)> + Sync) {
		let workers = crate::viewer::bgpool::local_frame_threads().min(4).min(tris.len() / 384);
		if workers < 2 { return fill(tris, world, boards, sources, &place); }
		world.reserve(tris.len());
		boards.reserve(tris.len());
		sources.reserve(tris.len());
		let n = tris.len().div_ceil(workers);
		let (first, rest) = tris.split_at(n);
		self.scratch.resize_with(rest.len().div_ceil(n), || Part {
			world: Vec::new(), boards: Vec::new(), sources: Vec::new(),
		});
		// The first range goes directly to the live outputs. The others
		// retain capacity but no texture references between fields.
		rayon::join(
			|| fill(first, world, boards, sources, &place),
			|| self.scratch.par_iter_mut().zip(rest.par_chunks(n)).for_each(|(part, input)| {
				part.world.clear();
				part.boards.clear();
				part.sources.clear();
				fill(input, &mut part.world, &mut part.boards, &mut part.sources, &place)
			}),
		);
		for part in &mut self.scratch {
			world.append(&mut part.world);
			boards.append(&mut part.boards);
			sources.append(&mut part.sources);
		}
	}
}
