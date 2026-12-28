//! A replacement can update several slots with the same class. Give the
//! ordered queue the finished class buffer and keep every slot-local write.
use super::{GatedQueue, Mesh, NewSlots, Placed, Scene, Vertex, arrive};
use crate::viewer::{gpu::props_append::model_vertices, profile};
use rayon::prelude::*;
use std::sync::Arc;

pub(super) fn enabled(meshes: &[&Mesh], changed: &[u32], slots: &[u32], ranges: &[std::ops::Range<usize>]) -> bool {
	if !(crate::devtune::f32("ap_start", 0.) > 0.5) { return false; }
	let mut total = 0;
	let mut count = 0;
	for (c, r) in slots.iter().zip(ranges) {
		if let Some(k) = changed.iter().position(|v| v == c) {
			let n = meshes[k].positions.len();
			total += n;
			count += 1;
			// A single growing slot already transfers its owned vector.
			// Cover in-place updates and any substantial batch of slots.
			if total >= arrive::LARGE && (count >= 2 || n <= r.len()) { return true; }
		}
	}
	false
}

pub(super) struct Class {
	vertices: Arc<Vec<Vertex>>,
	radius: f32,
}

pub(super) enum Build {
	Original(NewSlots),
	Shared(Vec<Class>),
}

impl Build {
	pub(super) fn per_class(meshes: &[&Mesh], arrival: bool) -> Self {
		let make = |&m: &&Mesh| {
			let (vertices, radius) = if arrival && m.positions.len() >= arrive::LARGE {
				let built = arrive::slots(&[m], 0);
				(built.verts, built.rad[0])
			} else {
				model_vertices(m)
			};
			Class { vertices: Arc::new(vertices), radius }
		};
		Self::Shared(meshes.par_iter().map(make).collect())
	}

	pub(super) fn lengths(&self) -> Vec<usize> {
		match self {
			Self::Original(built) => built.ranges.iter().map(|r| r.len()).collect(),
			Self::Shared(classes) => classes.iter().map(|c| c.vertices.len()).collect(),
		}
	}
}

pub(super) fn write(scene: &mut Scene, queue: &GatedQueue, placed: &Placed, classes: &[Class]) {
	let writes = profile::span("ap_replace_write");
	let mut updates = Vec::with_capacity(placed.slots.len());
	for (slot, k, range) in &placed.slots {
		let class = &classes[*k];
		let offset = (range.start * std::mem::size_of::<Vertex>()) as u64;
		let vertices = &class.vertices;
		if vertices.is_empty() { continue; }
		#[cfg(feature = "scene-winner")]
		queue.write_shared(&scene.props.vbuf, offset, vertices);
		#[cfg(not(feature = "scene-winner"))]
		queue.write_buffer(&scene.props.vbuf, offset, bytemuck::cast_slice(vertices.as_slice()));
		if let Some(sj) = &scene.props_sj {
			let attr: Vec<_> = (0..range.len() as u32).map(|j| [*slot as u32, j]).collect();
			#[cfg(feature = "scene-winner")]
			if attr.len() >= 1024 {
				queue.write_shared(sj, range.start as u64 * 8, &Arc::new(attr));
			} else {
				queue.write_buffer(sj, range.start as u64 * 8, bytemuck::cast_slice(&attr));
			}
			#[cfg(not(feature = "scene-winner"))]
			queue.write_buffer(sj, range.start as u64 * 8, bytemuck::cast_slice(&attr));
		}
		updates.push((range.clone(), vertices.as_slice()));
	}
	drop(writes);
	let _copy = profile::span("ap_replace_model");
	let model = &mut scene.props_model;
	let shared = if crate::devtune::f32("ap_place", 0.) > 0.5 {
		let mut sources: Vec<_> = placed.slots.iter().map(|(_, k, r)| (r.clone(), &classes[*k].vertices)).collect();
		let _span = profile::span("ap_place_model");
		model.replace_shared(&mut sources, placed.end)
	} else { false };
	if !shared && !model.replace_disjoint(&mut updates, placed.end) {
		// A crossing range needs the original flattening behavior. Preserve
		// slot order here in case two writes ever overlap.
		let extra = placed.end.saturating_sub(model.len());
		if extra > 0 {
			let tail = model.tail();
			tail.resize(tail.len() + extra, <Vertex as bytemuck::Zeroable>::zeroed());
		}
		for (_, k, r) in &placed.slots {
			model[r.clone()].copy_from_slice(classes[*k].vertices.as_slice());
		}
	}
	for (slot, k, _) in &placed.slots {
		scene.props_rad[*slot] = classes[*k].radius;
	}
}
