//! The 512 levels of the pages that bodies coming in now bring along, made beside each other before the bodies are put in. `crowd` asks for one
//! page after the other. A page that is not here is made on the spot. Lives for one picture. RAC_TUNE pages_early=0: all on the spot.
use super::prepared::Levels;
use rac_formats::level::Texture;
use rayon::prelude::*;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

pub(in crate::viewer) mod pair;

/// Pictures of 512 (1.4 MB with their levels) held at most.
const MOST: usize = 48;

struct Page {
	sum: u32,
	size: (usize, usize),
	paired: bool,
	/// One, or colour and companion.
	sets: Vec<Arc<Levels>>,
}
type Key = (u32, bool);
type Source<'a> = (Key, &'a Texture);
type Pages = HashMap<Key, Page>;
static PAGES: LazyLock<Mutex<Pages>> = LazyLock::new(Default::default);

fn pages() -> std::sync::MutexGuard<'static, Pages> {
	PAGES.lock().unwrap_or_else(|e| e.into_inner())
}
fn sum(t: &Texture) -> u32 {
	crc32fast::hash(bytemuck::cast_slice(&t.rgba))
}

fn levels(t: &Texture) -> Arc<Levels> {
	let bytes = bytemuck::cast_slice(&t.rgba);
	super::prepared::take(bytes, t.w, t.h).unwrap_or_else(|| {
		let mut out = Levels::with_capacity(8);
		super::generate(&t.rgba, t.w, t.h, |_, px| out.push(px.to_vec()));
		Arc::new(out)
	})
}

fn make(t: &Texture, paged: bool) -> Option<Page> {
	if t.w == 0 || t.h == 0 || t.w.checked_mul(t.h)? != t.rgba.len() {
		return None;
	}
	let sets = if paged { super::super::crowd::halves(t)?.par_iter().map(levels).collect() } else { vec![levels(t)] };
	Some(Page { sum: sum(t), size: (t.w, t.h), paired: false, sets })
}

/// The page as it is now, once. `paged` = colour and companion.
pub(in crate::viewer::studio::winner) fn take(key: u32, paged: bool, t: &Texture) -> Option<Vec<Arc<Levels>>> {
	let page = pages().remove(&(key, paged));
	let found = page.is_some();
	let valid = page.filter(|p| p.size == (t.w, t.h) && p.sum == sum(t));
	pair::lookup((key, paged), found, valid.is_some());
	valid.map(|p| p.sets)
}

/// The bodies of this picture are in.
pub(in crate::viewer::studio::winner) fn forget() {
	pages().clear();
}

fn select<'a>(want: &[Key], textures: &'a HashMap<u32, Texture>, wants: impl Fn(u32, bool) -> bool) -> Vec<Source<'a>> {
	let mut new = Vec::new();
	let mut layers = 0;
	for (i, &at) in want.iter().enumerate() {
		if !wants(at.0, at.1) {
			pair::request(at, "page_unwanted");
			continue;
		}
		let Some(t) = textures.get(&at.0) else {
			pair::request(at, "page_no_texture");
			continue;
		};
		layers += 1 + usize::from(at.1);
		if layers > MOST {
			if crate::viewer::profile::on() {
				for &rest in &want[i..] {
					pair::request(rest, "page_limit");
				}
			}
			break;
		}
		pair::request(at, "page_not_made");
		new.push((at, t));
	}
	new
}

impl super::super::Stage {
	pub(in crate::viewer) fn body_pages<'a>(&self, want: &[Key], textures: &'a HashMap<u32, Texture>) -> Option<pair::Batch<'a>> {
		let crowd = self.actors.as_ref()?.crowd.as_ref()?;
		pair::Batch::new(want, textures, |key, paged| crowd.wants(key, paged))
	}

	/// `want`: texture key, and whether its lower half is a companion page.
	pub(in crate::viewer) fn prepare_pages(&self, want: &[(u32, bool)], textures: &HashMap<u32, Texture>) {
		let Some(crowd) = self.actors.as_ref().and_then(|a| a.crowd.as_ref()).filter(|_| crate::devtune::f32("pages_early", 1.) > 0.5) else { return };
		let _s = crate::viewer::profile::span("page_early");
		let new = select(want, textures, |key, paged| crowd.wants(key, paged));
		// One alone gains nothing here.
		if new.len() < 2 && !new.iter().any(|(at, _)| at.1) {
			if let Some(&(at, _)) = new.first() {
				pair::request(at, "page_alone");
			}
			return;
		}
		let made: Vec<_> = new.par_iter().filter_map(|&(at, t)| Some((at, make(t, at.1)?))).collect();
		pages().extend(made);
	}
}
