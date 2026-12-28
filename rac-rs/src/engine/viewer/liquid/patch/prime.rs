//! Cache the output of the final-cell raster and border walk, never any
//! pixel or upload. Every arrival uses its current colour and companion planes.
//! A bank of integral power-of-two scale always has exactly 512 x 512 cells.
use super::super::{Fill, KEY_MASK, frame};
use crate::viewer::{gpu::pixels, profile};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

type Raster = (Vec<u32>, Vec<u8>);
type Triangle = [[u32; 5]; 3];
const LIMIT: usize = 4;
static BORDERS: Mutex<VecDeque<Border>> = Mutex::new(VecDeque::new());

struct Border {
	epoch: pixels::Epoch,
	width: usize,
	triangles: Vec<Triangle>,
	raster: Arc<Raster>,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn reuse(fill: &Fill, points: &[[f32; 3]], uvs: &[[f32; 2]], faces: &[(u32, [u32; 3])],
	key: u32, width: usize, ids: &[u32], make: impl FnOnce() -> Raster) -> Arc<Raster> {
	let epoch = pixels::epoch();
	let mut triangles = Vec::with_capacity(ids.len());
	// Mirror rim_cells' sample exactly: an accepted face contributes its
	// three normalized points and raw UVs, in order, only on this page.
	// Keep every bit, including signs of zero and the order of overlaps.
	for &id in ids {
		let Some(&(material, face)) = faces.get(id as usize) else { continue };
		if material & KEY_MASK != key || face.iter().any(|&i| i as usize >= points.len().min(uvs.len())) {
			continue;
		}
		triangles.push(face.map(|i| {
			let [x, y, z] = fill.place(frame(points[i as usize]));
			let [u, v] = uvs[i as usize];
			[x, y, z, u, v].map(f32::to_bits)
		}));
	}
	if let Ok(cache) = BORDERS.try_lock()
		&& let Some(hit) = cache.iter().find(|e| e.width == width && e.epoch == epoch && e.triangles == triangles)
	{
		let _hit = profile::span("rim_border_hit");
		return hit.raster.clone();
	}
	let raster = Arc::new(make());
	if pixels::epoch() == epoch && let Ok(mut cache) = BORDERS.try_lock() {
		cache.retain(|e| e.epoch == epoch);
		if cache.len() >= LIMIT { cache.pop_front(); }
		cache.push_back(Border { epoch, width, triangles, raster: raster.clone() });
	}
	raster
}
