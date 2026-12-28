//! Reuse rank lists, never the previous field's match decisions.
use super::{HashMap, Selection, Work, WorldTri};
use rayon::prelude::*;

type Group = (u64, bool, bool, bool, bool);

#[derive(Default)]
pub struct Matcher {
	groups: HashMap<Group, [Vec<usize>; 2]>,
	work: Work,
	parallel: Vec<Work>,
}

impl Matcher {
	pub fn pair(&mut self, a: &[WorldTri], b: &[WorldTri], selection: Selection, out: &mut Vec<Option<usize>>) {
		self.run(a, b, selection, out, false);
	}

	pub fn pair_parallel(&mut self, a: &[WorldTri], b: &[WorldTri], selection: Selection, out: &mut Vec<Option<usize>>) {
		let split = b.len() >= 512 && crate::viewer::bgpool::local_frame_threads() >= 2;
		self.run(a, b, selection, out, split);
	}

	fn run(&mut self, a: &[WorldTri], b: &[WorldTri], selection: Selection, out: &mut Vec<Option<usize>>, split: bool) {
		out.clear();
		out.resize(b.len(), None);
		for lists in self.groups.values_mut() {
			for list in lists { list.clear(); }
		}
		let key = |t: &WorldTri| (t.id, t.additive, t.depth, t.replace, selection != Selection::AllLayers && t.effect);
		for (side, triangles) in [a, b].into_iter().enumerate() {
			let mut base = 0;
			for run in triangles.chunk_by(|x, y| key(x) == key(y)) {
				// Blend eligibility can change within a run (zwrite).
				let ranks = &mut self.groups.entry(key(&run[0])).or_default()[side];
				for (j, t) in run.iter().enumerate() {
					if selection.accepts(t) { ranks.push(base + j); }
				}
				base += run.len();
			}
		}
		// Give substantial independent groups to the render pool. Small
		// groups share one serial scratch space, limiting retained storage.
		let large = |o: &[usize], n: &[usize]| !o.is_empty() && n.len() >= 48;
		let parallel = split && (self.groups.values().any(|[o, n]| !o.is_empty() && n.len() >= 512)
			|| self.groups.values().filter(|[o, n]| large(o, n)).take(2).count() == 2);
		if parallel {
			let mut jobs: Vec<_> = self.groups.values().filter(|[o, n]| large(o, n)).collect();
			// Keep scratch size proportional to the corresponding group rank.
			jobs.sort_unstable_by_key(|v| std::cmp::Reverse(v[0].len() + v[1].len()));
			self.parallel.resize_with(jobs.len(), Work::default);
			self.parallel.par_iter_mut().zip(jobs.par_iter()).for_each(|(w, job)| {
				w.decide::<true, true>(a, b, selection, &job[0], &job[1]);
			});
			for (w, job) in self.parallel.iter().zip(jobs) {
				w.publish(&job[1], out);
			}
		}
		// Group outputs are disjoint. Both rank orders are capture order.
		let work = &mut self.work;
		self.groups.retain(|_, [older, newer]| {
			if newer.is_empty() { return false; }
			if !older.is_empty() && !(parallel && large(older, newer)) { work.choose::<true>(a, b, selection, older, newer, out); }
			// A large burst can shrink to a single persistent glow.
			for v in [older, newer] {
				if v.capacity() > 1024.max(4 * v.len()) { v.shrink_to_fit(); }
			}
			true
		});
	}
}
