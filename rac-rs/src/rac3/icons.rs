//! Legacy grid icon cache. Native vendor content comes entirely from inventory data.
use crate::modern2_grid::{self as mg, Kind};
use rac_engine::ui::images::{self, ImageSet, Pic};
use std::collections::HashMap;
use std::sync::Mutex;

const GRID_BASE: u32 = 0x4000;
/// Retail picture size the rectangles below are measured in.
const RW: f32 = 512.0;
const RH: f32 = 448.0;

pub type Img = (u32, u32, Vec<u8>);
static STORE: Mutex<Option<HashMap<u32, Img>>> = Mutex::new(None);

fn kind_ix(k: Kind) -> u32 {
	match k {
		Kind::Weapons => 0,
		Kind::Gadgets => 1,
		Kind::Items => 2,
		Kind::Quick => 3,
	}
}

/// Atlas id of the icon of cell `i` of page `k`.
pub fn grid_id(k: Kind, i: usize) -> u32 {
	GRID_BASE + kind_ix(k) * 32 + (i as u32).min(31)
}

/// The id when the picture was captured, else None (draw the fallback).
pub fn grid(k: Kind, i: usize) -> Option<u32> {
	Some(grid_id(k, i)).filter(|&id| images::has(id))
}
/// Retail rectangle (x, y, w, h) in the 512 x 448 picture of the icon inside cell `i` of page `k` (inside the cell's border).
pub fn cell_rect(k: Kind, i: usize) -> (f32, f32, f32, f32) {
	let (c, r) = (i % k.cols().max(1), i / k.cols().max(1));
	let (c, r) = (c as f32, r as f32);
	match k {
		Kind::Weapons => (46.0 + 43.0 * c, 280.0 + 56.0 * r, 36.0, 38.0),
		Kind::Quick => (47.0 + 43.25 * c, 169.0 + 55.7 * r, 36.0, 36.0),
		Kind::Items => (47.0 + 42.7 * c, 298.0 + 51.0 * r, 34.0, 33.0),
		// 5 cells on top, 4 below (the bottom row sits further right).
		Kind::Gadgets if i < 5 => (44.0 + 51.4 * c, 279.0, 45.0, 41.0),
		Kind::Gadgets => (71.0 + 51.0 * c, 340.0, 44.0, 41.0),
	}
}

const COUNTER_RECTS: [(f32, f32, f32, f32); 3] = [(261.0, 233.0, 32.0, 37.0), (261.0, 294.0, 32.0, 36.0), (264.0, 350.0, 30.0, 30.0)];

/// Atlas id of the Items page's counter icon `n` (0 titanium bolt, 1 sewer crystal, 2 bolt) when captured.
pub fn counter(n: usize) -> Option<u32> {
	Some(grid_id(Kind::Items, crate::modern2_items::CELLS + n.min(2))).filter(|&id| images::has(id))
}

fn lum(p: &[u8]) -> u32 {
	(u32::from(p[0]) * 3 + u32::from(p[1]) * 6 + u32::from(p[2])) / 10
}

/// Copies rectangle `r` (retail units) out of the `w` x `h` RGBA picture; the pixel size and the pixels.
fn crop(px: &[u8], w: u32, h: u32, r: (f32, f32, f32, f32)) -> Option<(u32, u32, Vec<u8>)> {
	let (sx, sy) = (w as f32 / RW, h as f32 / RH);
	let (x0, y0) = ((r.0 * sx).round() as u32, (r.1 * sy).round() as u32);
	let (cw, ch) = (((r.2 * sx).round() as u32).max(1), ((r.3 * sy).round() as u32).max(1));
	if x0 + cw > w || y0 + ch > h || px.len() < (w * h * 4) as usize {
		return None;
	}
	let mut out = Vec::with_capacity((cw * ch * 4) as usize);
	for y in y0..y0 + ch {
		let a = ((y * w + x0) * 4) as usize;
		out.extend_from_slice(&px[a..a + (cw * 4) as usize]);
	}
	Some((cw, ch, out))
}

/// The icon of a retail cell as a white picture whose alpha is the brightness above the cell colour; None when the cell is empty (no
/// pixels clearly brighter than the background).
pub fn silhouette(img: &Img) -> Option<Img> {
	let (w, h, px) = (img.0, img.1, &img.2);
	let mut l: Vec<u32> = px.chunks_exact(4).map(lum).collect();
	let mut sorted = l.clone();
	sorted.sort_unstable();
	let n = sorted.len();
	let (bg, hi) = (sorted[n / 5], sorted[n - 1 - n / 100]);
	if hi < bg + 60 {
		return None;
	}
	let span = (hi - bg) as f32;
	let mut lit = 0;
	let mut out = Vec::with_capacity(px.len());
	for v in l.drain(..) {
		let a = ((v as f32 - bg as f32 - 6.0) * 255.0 / span).clamp(0.0, 255.0) as u8;
		lit += usize::from(a > 128);
		out.extend_from_slice(&[255, 255, 255, a]);
	}
	(lit * 100 >= n * 6).then_some((w, h, out))
}

pub fn opaque(img: Img) -> Img {
	let (w, h, mut px) = img;
	px.chunks_exact_mut(4).for_each(|p| p[3] = 255);
	(w, h, px)
}

/// [b26 P2f] A rectangle of the retail picture (the Missions page's box).
pub fn crop_rect(px: &[u8], w: u32, h: u32, r: (f32, f32, f32, f32)) -> Option<Img> {
	crop(px, w, h, r)
}

/// [b26 P2f] Adds one picture to the shared atlas.
pub fn put(id: u32, img: Img) {
	store(vec![(id, img)], true);
}

pub(crate) fn image(id: u32) -> Option<Img> {
	STORE.lock().unwrap_or_else(|e| e.into_inner()).as_ref()?.get(&id).cloned()
}

pub fn put_models(images: Vec<(u32, Img)>) {
	if !images.is_empty() {
		store(images, true);
	}
}

static REPACK: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static PENDING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Stores `new` (id, picture); when a picture changed the atlas is packed again.
fn store(new: Vec<(u32, Img)>, single_update: bool) {
	let mut g = STORE.lock().unwrap_or_else(|e| e.into_inner());
	let m = g.get_or_insert_with(HashMap::new);
	// [b26 R] A new picture packs at once; a changed one (animated highlight, rotating art) waits up to 4 calls, so the atlas is not
	// packed again every frame.
	let (mut fresh, mut changed) = (false, false);
	let mut ids = Vec::new();
	for (id, img) in new {
		if m.get(&id) != Some(&img) {
			// A static page may only submit this replacement once.
			fresh |= single_update || !m.contains_key(&id);
			changed = true;
			m.insert(id, img);
			ids.push(id);
		}
	}
	// [b159 P12a-2] The same pictures with new pixels (the radar's arrow, every field of a turn): their tiles alone, no new atlas.
	if changed && images::update(&ids.iter().filter_map(|id| m.get(id).map(|i| Pic { id: *id, w: i.0, h: i.1, rgba: &i.2 })).collect::<Vec<_>>()) {
		(fresh, changed) = (false, false);
	}
	let since = REPACK.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
	if changed {
		PENDING.store(true, std::sync::atomic::Ordering::Relaxed);
	}
	if PENDING.load(std::sync::atomic::Ordering::Relaxed) && (fresh || since >= 4) {
		PENDING.store(false, std::sync::atomic::Ordering::Relaxed);
		REPACK.store(0, std::sync::atomic::Ordering::Relaxed);
		let pics: Vec<Pic> = m.iter().map(|(id, i)| Pic { id: *id, w: i.0, h: i.1, rgba: &i.2 }).collect();
		images::set(ImageSet::pack(&pics));
	}
}

/// Window thread, once per arriving GS picture (`w` x `h` RGBA): captures what the page now up shows.
pub fn offer(w: u32, h: u32, rgba: &[u8]) {
	if w < 256 || h < 224 {
		return;
	}
	let mut new = Vec::new();
	if let Some(f) = mg::facts() {
		for (i, c) in f.cells.iter().enumerate().filter(|(_, c)| c.item != 0) {
			if rac_engine::vendor_page::thumbnail(c.model).is_some() { continue; }
			let Some(s) = crop(rgba, w, h, cell_rect(f.kind, i)).and_then(|c| silhouette(&c)) else { continue };
			new.push((grid_id(f.kind, i), s));
		}
		if f.kind == Kind::Items {
			for (n, r) in COUNTER_RECTS.iter().enumerate() {
				if let Some(s) = crop(rgba, w, h, *r).and_then(|c| silhouette(&c)) {
					new.push((grid_id(Kind::Items, crate::modern2_items::CELLS + n), s));
				}
			}
		}
	}
	if !new.is_empty() {
		store(new, false);
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn flat(w: u32, h: u32, v: u8) -> Img {
		(w, h, [v, v, v, 255].repeat((w * h) as usize))
	}

	#[test]
	fn an_empty_cell_has_no_icon_and_a_bright_shape_does() {
		assert!(silhouette(&flat(20, 20, 58)).is_none());
		let mut c = flat(20, 20, 58);
		for y in 5..15 {
			for x in 5..15 {
				let a = (y * 20 + x) * 4;
				c.2[a..a + 3].copy_from_slice(&[240, 240, 240]);
			}
		}
		let s = silhouette(&c).expect("shape");
		let p = &s.2[(10 * 20 + 10) * 4..(10 * 20 + 10) * 4 + 4]; // [coord] a 240-bright pixel over a 58 cell is nearly opaque white
		assert_eq!(&p[..3], &[255, 255, 255]);
		assert!(p[3] >= 240, "alpha {}", p[3]);
		assert_eq!(s.2[3], 0, "the cell colour is transparent");
	}

	#[test]
	fn ids_do_not_collide_between_pages() {
		assert_ne!(grid_id(Kind::Weapons, 3), grid_id(Kind::Gadgets, 3));
		assert_ne!(grid_id(Kind::Quick, 19), grid_id(Kind::Weapons, 0));
	}

	#[test]
	fn crop_scales_with_the_picture_and_refuses_outside() {
		let img = flat(1024, 896, 9);
		let c = crop(&img.2, 1024, 896, cell_rect(Kind::Weapons, 0)).expect("crop");
		assert_eq!((c.0, c.1), (72, 76));
		assert!(crop(&img.2, 512, 448, (500.0, 440.0, 36.0, 38.0)).is_none());
		let r = cell_rect(Kind::Gadgets, 7);
		assert!(r.0 > 100.0 && r.1 > 330.0, "bottom row cell 2");
	}
}
