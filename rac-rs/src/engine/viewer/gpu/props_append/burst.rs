//! An append of several small pieces can be as much work as a large
//! arrival. Count distinct meshes, since growth also requests spare slots.
use super::{Mesh, Vertex, arrive};
use std::collections::HashMap;
use std::ops::Range;

const MIN_PIECES: usize = 4;
const MIN_VERTICES: usize = 8192;

pub(in crate::viewer::gpu) struct Burst<'a> {
	distinct: Vec<&'a Mesh>,
	which: Vec<usize>,
}

pub(in crate::viewer::gpu) fn plan<'a>(classes: &[u32], meshes: &[&'a Mesh], direct: bool) -> Option<Burst<'a>> {
	let mode = crate::devtune::f32("ap_burst", 0.);
	if mode <= 0.5 || classes.len() != meshes.len() { return None; }
	if mode <= 1.5 && (!direct || meshes.len() < MIN_PIECES) { return None; }
	let mut seen = HashMap::with_capacity(meshes.len());
	let mut distinct = Vec::new();
	let mut which = Vec::with_capacity(meshes.len());
	let mut alias = false;
	for (&class, &mesh) in classes.iter().zip(meshes) {
		let (owner, index) = *seen.entry(mesh as *const Mesh).or_insert_with(|| {
			distinct.push(mesh);
			(class, distinct.len() - 1)
		});
		// Repeated slots for one class share a source. Different classes
		// resolving to a single fallback mesh keep the ordinary builder.
		alias |= owner != class;
		which.push(index);
	}
	let pieces = distinct.iter().filter(|m| !m.positions.is_empty()).count();
	let vertices = distinct.iter().map(|m| m.positions.len()).sum::<usize>();
	let largest = distinct.iter().map(|m| m.positions.len()).max().unwrap_or(0);
	let compatible = distinct.iter().all(|m| arrive::compatible(m));
	let active = direct && !alias && compatible && pieces >= MIN_PIECES
		&& vertices >= MIN_VERTICES && largest < MIN_VERTICES;
	if mode > 1.5 {
		let field = crate::serve::rel(crate::viewer::framecsv::FIELD.load(std::sync::atomic::Ordering::Relaxed));
		let total = meshes.iter().map(|m| m.positions.len()).sum::<usize>();
		eprintln!("ap_burst field={field} active={active} slots={} pieces={pieces} unique_verts={vertices} max={largest} total={total} direct={direct} alias={alias} compatible={compatible}", meshes.len());
	}
	active.then_some(Burst { distinct, which })
}

impl Burst<'_> {
	pub(in crate::viewer::gpu) fn append(&self, meshes: &[&Mesh], v0: usize, tail: &mut Vec<Vertex>)
		-> (Vec<Range<usize>>, Vec<f32>) {
		if tail.is_empty() {
			tail.reserve_exact(meshes.iter().map(|m| m.positions.len()).sum());
		}
		arrive::extend(meshes, v0, tail, &self.distinct, |i| self.which[i])
	}
}
