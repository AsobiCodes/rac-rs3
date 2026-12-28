//! Expand a stream draw in place in the *new* indirect list. A single
//! job tests its indexed block against every face that referenced the draw.
//! Unexpanded draws retain their order, including within mixed runs.
use super::super::super::{Scratch, Src};
use std::collections::{HashMap, hash_map::Entry};

const BLOCK: u32 = 128 * 3;
const MAX_ARGS: usize = 131_072;
const MAX_JOBS: usize = 65_535;
const MAX_DATA: usize = 32_768;
const RECORD: usize = 8;
const FACES: usize = (RECORD - 2) * 4;
const ABSENT: u32 = u32::MAX;

#[derive(Default)]
pub(super) struct Plan {
	pub(super) jobs: Vec<[u32; 4]>,
	pub(super) data: Vec<[u32; 4]>,
	pub(super) args: Vec<[u32; 5]>,
	pub(super) runs: Vec<(usize, Src, u64, u32)>,
	pub(super) source_end: u32,
	/// Triangles sent to clipping, counting every destination face.
	pub(super) input_tris: u64,
	records: HashMap<[u32; 5], usize>,
}

impl Plan {
	/// On failure the caller draws Scratch unchanged. Only a successful
	/// fill produces a plan for upload. Keep all capacities across frames.
	pub(super) fn fill(&mut self, sc: &Scratch) -> bool {
		self.jobs.clear();
		self.data.clear();
		self.args.clear();
		self.runs.clear();
		self.records.clear();
		self.source_end = 0;
		self.input_tris = 0;
		if sc.args.len() > MAX_ARGS || sc.runs.len() > sc.args.len() { return false; }
		let mut cursor = 0;
		for &(face, src, byte, count) in &sc.runs {
			// lists() emits contiguous, nonempty runs of five-word rows.
			if face >= FACES || byte != cursor as u64 * 20 || count == 0
				|| count as usize > sc.args.len() - cursor {
				return false;
			}
			let start = self.args.len();
			let end = cursor + count as usize;
			let rows = &sc.args[cursor..end];
			if matches!(src, Src::ActorStream | Src::PropStream) {
				for &row in rows {
					if !self.stream(face, src == Src::ActorStream, row) { return false; }
				}
			} else {
				if rows.len() > MAX_ARGS - start { return false; }
				self.args.extend_from_slice(rows);
			}
			self.runs.push((face, src, start as u64 * 20, (self.args.len() - start) as u32));
			cursor = end;
		}
		cursor == sc.args.len() && !self.jobs.is_empty()
	}

	fn stream(&mut self, face: usize, actor: bool, row: [u32; 5]) -> bool {
		let [count, instances, first, base, slot] = row;
		if instances != 1 || count == 0 || count % 3 != 0 || slot == u32::MAX { return false; }
		let Some(end) = first.checked_add(count) else { return false; };
		self.source_end = self.source_end.max(end);
		let blocks = count.div_ceil(BLOCK) as usize;
		let output = self.args.len();
		if blocks > MAX_ARGS - output { return false; }
		if count < BLOCK {
			self.args.push(row);
			return true;
		}
		// base is the signed base_vertex bit pattern. Neither its sign
		// nor the actor/prop placement may be lost when sharing work.
		let record = match self.records.entry([first, count, base, slot, actor as u32]) {
			Entry::Occupied(e) => *e.get(),
			Entry::Vacant(e) => {
				let at = self.data.len();
				if at > MAX_DATA - RECORD || blocks > MAX_JOBS - self.jobs.len() { return false; }
				self.data.push([slot, base, first, count]);
				self.data.push([actor as u32, 0, 0, 0]);
				self.data.resize(at + RECORD, [ABSENT; 4]);
				self.jobs.extend((0..blocks as u32).map(|block| [at as u32, block, 0, 0]));
				e.insert(at);
				at
			}
		};
		let dest = &mut self.data[record + 2 + face / 4][face % 4];
		if *dest != ABSENT { return false; }
		*dest = output as u32;
		self.args.resize(output + blocks, [0; 5]);
		self.input_tris += u64::from(count / 3);
		true
	}
}
