//! The mission and its destination share one atlas update per selection.
use crate::icons::Img;
use std::sync::{Arc, Mutex};

const PHOTO: u32 = 0x8000;
static LAST: Mutex<[Option<Arc<Img>>; 2]> = Mutex::new([None, None]);

pub fn show(f: &crate::modern2_ms::Facts) -> [Option<u32>; 2] {
	let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
	let mut images = Vec::new();
	let mut ids = [None; 2];
	for (i, item) in [f.photo.as_ref(), f.panorama.as_ref()].into_iter().enumerate() {
		let Some(img) = item else { continue };
		let id = PHOTO + i as u32;
		if !last[i].as_ref().is_some_and(|p| Arc::ptr_eq(p,img)) || !rac_engine::ui::images::has(id) {
			images.push((id, (**img).clone()));
			last[i] = Some(img.clone());
		}
		ids[i] = Some(id);
	}
	crate::icons::put_models(images);
	ids
}
