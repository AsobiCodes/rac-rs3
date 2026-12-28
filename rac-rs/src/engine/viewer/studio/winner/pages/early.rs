//! The 512 levels of the pages that bodies coming in now bring along, made beside each other before the bodies are put in. `crowd` asks for one
//! page after the other. A page that is not here is made on the spot. Lives for one picture. RAC_TUNE pages_early=0: all on the spot.
use super::prepared::Levels;
use crate::viewer::gpu::pixels;
use rac_formats::level::Texture;
use rayon::prelude::*;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

pub(in crate::viewer) mod pair;
pub(in crate::viewer) mod flight;

pub(in crate::viewer) use super::super::crowd::install::{CastLease, CastSwap};

/// Private installs own every level and never consume a one-frame page.
pub(in crate::viewer::studio::winner) fn private_levels(t: &Texture, plane:Option<bool>) -> Levels {
    let h=if plane.is_some(){t.w}else{t.h};
    let start=if plane==Some(true){t.w*t.w}else{0};
    let smooth = crate::devtune::f32("smooth_pages", 1.) > 0.5;
    if super::bank::streaming() && t.w != 0 && h != 0
        && let Some(src) = t.rgba.get(start..start + t.w * h)
    {
        // Use the leaf converter only. Private work owns its output and
        // neither waits for the shared bank nor consumes an early entry.
        return super::bank::private(src, t.w, h, plane == Some(true), smooth);
    }
    let (x, y) = (super::Taps::of(t.w, smooth), super::Taps::of(h, smooth));
    let mut image = vec![[0; 4]; 512 * 512];
    for (j, row) in image.chunks_exact_mut(512).enumerate() {
        for (i, dst) in row.iter_mut().enumerate() {
            let (mut sum, mut n) = ([0u32; 4], 0);
            for (r, b) in y.at(j) {
                for (col, a) in x.at(i) {
                    let mut p = t.rgba[start + r * t.w + col];
                    if plane==Some(true){p[3]/=2;}
                    p[3] = p[3].saturating_mul(2);
                    n += a * b;
                    for c in 0..4 { sum[c] += u32::from(p[c]) * (a * b); }
                }
            }
            *dst = sum.map(|v| ((v + n / 2) / n) as u8);
        }
    }
    let base = Texture { w: 512, h: 512, rgba: image };
    let mips = crate::viewer::targets::mip_chain_on(&base, false);
    std::iter::once(base.rgba).chain(mips.into_iter().take(7).map(|m| m.2)).collect()
}

#[cfg(test)]
mod install_tests {
    use super::*;
    #[test]
    fn both_halves_match_every_bank_level() {
        for w in [3, 512, 513] {
            let t = Texture { w, h: 2*w, rgba: (0..2*w*w).map(|i| [i as u8, 77, 42, (i*37) as u8]).collect() };
            for (i,half) in super::super::super::crowd::halves(&t).unwrap().into_iter().enumerate() {
                let levels = private_levels(&t,Some(i==1));
                assert_eq!(levels.len(), 8);
                super::super::generate(&half.rgba, w, w, |k, px| assert!(levels[k as usize] == px));
            }
        }
    }
}

/// Pictures of 512 (1.4 MB with their levels) held at most.
const MOST: usize = 48;

#[derive(Clone)]
enum Snapshot {
    Whole(Arc<pixels::Pixels>),
    Planes([Arc<pixels::Pixels>; 2]),
    Live(std::sync::Weak<Texture>, usize),
}

impl Snapshot {
    fn matches(&self, t: &Texture) -> bool {
        let src = t.rgba.as_slice();
        match self {
            Self::Live(owner, _) => owner.upgrade().is_some_and(|p| {
                std::ptr::eq(p.as_ref(), t) || ((p.w, p.h) == (t.w, t.h) && p.rgba.as_slice() == src)
            }),
            Self::Whole(p) => p.as_slice() == src,
            Self::Planes([a, b]) => src.split_at_checked(a.len())
                .is_some_and(|(x, y)| a.as_slice() == x && b.as_slice() == y),
        }
    }

    fn bytes(&self) -> usize {
        match self {
            Self::Live(_, bytes) => *bytes,
            Self::Whole(p) => p.capacity() * 4,
            Self::Planes([a, b]) => (a.capacity() + b.capacity()) * 4,
        }
    }
}

#[derive(Clone)]
struct Page {
    source: Option<(pixels::Epoch, Snapshot)>,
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

pub(super) fn levels(t: &Texture) -> Arc<Levels> {
    if let Some(levels) = super::bank::ready(pixels::epoch(), &t.rgba, t.w, t.h, super::bank::arrive()) { return levels; }
	let bytes = bytemuck::cast_slice(&t.rgba);
	super::prepared::take(bytes, t.w, t.h).unwrap_or_else(|| {
		let mut out = Levels::with_capacity(8);
		super::generate(&t.rgba, t.w, t.h, |_, px| out.push(px.to_vec()));
		Arc::new(out)
	})
}

/// A direct consumer has no need for a one-frame source snapshot.
pub(in crate::viewer::studio::winner) fn on_demand(t: &Texture) -> Option<[Arc<Levels>; 2]> {
    if !super::bank::streaming() { return None; }
    if let Some(pair) = flight::planes(pixels::epoch(), t) { return Some(pair); }
    let _span = crate::viewer::profile::span("page_planes");
    Some(super::bank::planes(pixels::epoch(), t)?.map(|p| p.value.clone()))
}

fn make(t: &Texture, paged: bool) -> Option<Page> {
	if t.w == 0 || t.h == 0 || t.w.checked_mul(t.h)? != t.rgba.len() {
		return None;
	}
	let at = pixels::epoch();
    if let Some(page) = flight::page(at, t, paged) { return Some(page); }
    if paged && super::bank::streaming() && let Some(planes) = super::bank::planes(at, t) {
        let sets = planes.iter().map(|p| p.value.clone()).collect();
        let source = Some((at, Snapshot::Planes(planes.map(|p| p.pixels.clone()))));
        return Some(Page { source, sum: 0, size: (t.w, t.h), paired: false, sets });
    }
    if !paged && super::bank::arrive() {
        // Both stores verify the whole image. The bank's own source can
        // validate this frame's page even when cover scanning is disabled.
        let (ready, _) = rayon::join(
            || super::bank::whole(at, t),
            || super::warm_cover(at, t.w, t.h, &t.rgba),
        );
        if let Some(item) = ready {
            let source = Some((at, Snapshot::Whole(item.pixels)));
            return Some(Page { source, sum: 0, size: (t.w, t.h), paired: false, sets: vec![item.value] });
        }
    }
    let snapshot = if paged { None } else { super::warm_cover(at, t.w, t.h, &t.rgba) };
    let source = pixels::enabled("page_batch").then(|| (at, Snapshot::Whole(snapshot.unwrap_or_else(|| Arc::new(t.rgba.clone())))));
    let sets = if paged { super::super::crowd::halves(t)?.par_iter().map(levels).collect() } else { vec![levels(t)] };
	Some(Page { sum: if source.is_some() { 0 } else { sum(t) }, source, size: (t.w, t.h), paired: false, sets })
}

/// The page as it is now, once. `paged` = colour and companion.
pub(in crate::viewer::studio::winner) fn take(key: u32, paged: bool, t: &Texture) -> Option<Vec<Arc<Levels>>> {
	let page = pages().remove(&(key, paged));
	let found = page.is_some();
	let valid = page.filter(|p| p.size == (t.w, t.h) && p.source.as_ref().map_or_else(|| p.sum == sum(t), |(stamp, src)| *stamp == pixels::epoch() && src.matches(t)));
	pair::lookup((key, paged), found, valid.is_some());
	valid.map(|p| p.sets)
}

/// The bodies of this picture are in.
pub(in crate::viewer::studio::winner) fn forget() {
	pages().clear();
}

fn select<'a>(want: &[Key], textures: &'a impl crate::viewer::gpu::plan64::TextureSet, wants: impl Fn(u32, bool) -> bool) -> Vec<Source<'a>> {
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
	pub(in crate::viewer) fn body_pages<'a>(&self, want: &[Key], textures: &'a impl crate::viewer::gpu::plan64::TextureSet) -> Option<pair::Batch<'a>> {
		let crowd = self.actors.as_ref()?.crowd.as_ref()?;
		pair::Batch::new(want, textures, |key, paged| crowd.wants(key, paged))
	}

	/// `want`: texture key, and whether its lower half is a companion page.
	pub(in crate::viewer) fn prepare_pages(&self, want: &[(u32, bool)], textures: &impl crate::viewer::gpu::plan64::TextureSet) {
		let Some(crowd) = self.actors.as_ref().and_then(|a| a.crowd.as_ref()).filter(|_| crate::devtune::f32("pages_early", 1.) > 0.5) else { return };
		let _s = crate::viewer::profile::span("page_early");
		let new = select(want, textures, |key, paged| crowd.wants(key, paged));
		// One alone gains nothing here.
		if !pixels::enabled("page_batch") && new.len() < 2 && !new.iter().any(|(at, _)| at.1) {
			if let Some(&(at, _)) = new.first() {
				pair::request(at, "page_alone");
			}
			return;
		}
		let made = if pixels::enabled("page_batch") {
            let Some(items) = pixels::attempt(|| build(&new, false)) else { return };
            items
        } else {
            new.par_iter().filter_map(|&(at, t)| Some((at, make(t, at.1)?))).collect()
        };
		publish(made);
	}
}

fn publish(made: Vec<(Key, Page)>) {
    if !pixels::enabled("page_batch") {
        pages().extend(made);
        return;
    }
    let bytes = |p: &Page| p.source.as_ref().map_or(0, |(_, src)| src.bytes()) + p.sets.len() * 1_400_000 + 256;
    let mut pending = pages();
    let mut used = pending.values().map(bytes).sum::<usize>();
    for (key, p) in made {
        if let Some(old) = pending.remove(&key) { used -= bytes(&old); }
        if p.source.as_ref().is_some_and(|(stamp, _)| *stamp == pixels::epoch()) && used + bytes(&p) <= 128 << 20 {
            used += bytes(&p);
            pending.insert(key, p);
        }
    }
}

// A shelf eviction or a private finish can leave a hole after grow.
impl super::super::Stage {
    pub(in crate::viewer) fn incoming_pages<'a>(&self, bodies: impl Iterator<Item = (usize, &'a Arc<rac_formats::mobies::MobyClass>, u64)>, textures: &impl crate::viewer::gpu::plan64::TextureSet) {
        let Some(crowd) = self.actors.as_ref().and_then(|a| a.crowd.as_ref()) else { return };
        // This is a speculative scan only. Draws still consume validated
        // early pages first and build any missing layers at assignment.
        if super::bank::demand() { return; }
        let _span = crate::viewer::profile::span("page_late");
        let scan = crate::viewer::profile::span("page_scan");
        let mut want = crowd.incoming(bodies);
        {
            let pending = pages();
            want.retain(|at| !pending.contains_key(at));
        }
        let todo = select(&want, textures, |_, _| true);
        drop(scan);
        if todo.is_empty() { return; }
        let stamp = pixels::epoch();
        if let Some(items) = pixels::attempt(|| build(&todo, true)) && stamp == pixels::epoch() {
            pair::publish_extra(items);
        }
    }
}

fn build(todo: &[Source<'_>], paired: bool) -> Vec<(Key, Page)> {
    let groups = pixels::groups(todo.iter().map(|(key, t)| (key.1, Some(*t))));
    let made: Vec<_> = groups.par_iter().map(|group| {
        let (key, t) = todo[group[0]];
        let mut page = make(t, key.1)?;
        page.paired = paired;
        Some(page)
    }).collect();
    let mut ordered = vec![None; todo.len()];
    for (indices, page) in groups.into_iter().zip(made) {
        if let Some(p) = page {
            for i in indices { ordered[i] = Some((todo[i].0, p.clone())); }
        }
    }
    ordered.into_iter().flatten().collect()
}

