//! The existing slot reader already owns a strong image handle while it
//! works. Retain the completed products, never the source allocation. A
//! replacement gets a new Arc. Even Arc::make_mut dissociates weak readers.
use super::{Levels, Page, Snapshot, Texture, pixels};
use crate::viewer::gpu::slot_pixels::Base;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, Weak};

const ROOM: usize = 32 << 20;
const LIMIT: usize = 24;
type Pair = [Arc<Levels>; 2];

struct Entry {
    at: pixels::Epoch,
    owner: Weak<Texture>,
    smooth: bool,
    slot: Base,
    whole: Arc<Levels>,
    planes: Option<Pair>,
    bytes: usize,
}

static READY: Mutex<VecDeque<Entry>> = Mutex::new(VecDeque::new());

fn enabled() -> bool {
    crate::devtune::f32("page_flight", 0.) > 0.5 && super::super::bank::arrive()
}

fn smooth() -> bool {
    crate::devtune::f32("smooth_pages", 1.) > 0.5
}

fn bytes(levels: &Levels) -> usize {
    levels.capacity() * size_of::<pixels::Pixels>()
        + levels.iter().map(|p| p.capacity() * 4).sum::<usize>() + 64
}

fn lookup<T>(at: pixels::Epoch, t: &Texture, get: impl FnOnce(&Entry) -> Option<T>) -> Option<T> {
    if t.rgba.len() < 65536 || !enabled() || at != pixels::epoch() { return None; }
    let smooth = smooth();
    let ready = READY.try_lock().ok()?;
    let item = ready.iter().rev().find(|e| e.at == at && e.smooth == smooth
        && std::ptr::eq(e.owner.as_ptr(), t))?;
    // A weak pointer alone is not a cache hit. Upgrade before reading,
    // so an expired owner or a copy-on-write mutation cannot match.
    let live = item.owner.upgrade()?;
    if !std::ptr::eq(live.as_ref(), t) || at != pixels::epoch() { return None; }
    get(item)
}

pub(in crate::viewer) fn slot(at: pixels::Epoch, t: &Texture) -> Option<Base> {
    lookup(at, t, |entry| Some(entry.slot.clone()))
}

pub(super) fn planes(at: pixels::Epoch, t: &Texture) -> Option<Pair> {
    lookup(at, t, |entry| entry.planes.clone())
}

pub(super) fn page(at: pixels::Epoch, t: &Texture, paged: bool) -> Option<Page> {
    lookup(at, t, |entry| {
        let sets = if paged { Vec::from(entry.planes.clone()?) } else { vec![entry.whole.clone()] };
        Some(Page {
            // Keep the normal per-picture source budget even on a hit.
            source: Some((at, Snapshot::Live(entry.owner.clone(), t.rgba.len() * 4))),
            sum: 0, size: (t.w, t.h), paired: false, sets,
        })
    })
}

// Only the idle slot reader calls this. Use the same serial integer
// converter as private_levels. No Rayon join, publication or GPU work.
pub(in crate::viewer) fn prepare(at: pixels::Epoch, t: &Arc<Texture>, slot: Base) {
    if !enabled() || at != pixels::epoch() || t.w == 0 || t.w > 2048
        || t.w.checked_mul(t.h) != Some(t.rgba.len())
        || (t.h != t.w && t.h != 2 * t.w) || lookup(at, t, |_| Some(())).is_some()
    { return; }
    let smooth = smooth();
    let convert = |src: &[[u8; 4]], h: usize, data: bool| {
        Arc::new(super::super::bank::private(src, t.w, h, data, smooth))
    };
    let planes = if t.h == 2 * t.w {
        let (top, low) = t.rgba.split_at(t.w * t.w);
        Some([convert(top, t.w, false), convert(low, t.w, true)])
    } else { None };
    if at != pixels::epoch() { return; }
    let whole = convert(&t.rgba, t.h, false);
    let bytes = 512 + slot.bytes() + bytes(&whole)
        + planes.iter().flatten().map(|p| bytes(p)).sum::<usize>();
    if bytes > ROOM || at != pixels::epoch() { return; }
    let Ok(mut ready) = READY.try_lock() else { return };
    if at != pixels::epoch() { return; }
    ready.retain(|e| e.at == at && e.owner.strong_count() > 0 && !std::ptr::eq(e.owner.as_ptr(), t.as_ref()));
    let mut used = ready.iter().map(|e| e.bytes).sum::<usize>();
    while used + bytes > ROOM || ready.len() >= LIMIT {
        let Some(old) = ready.pop_front() else { return };
        used -= old.bytes;
    }
    ready.push_back(Entry { at, owner: Arc::downgrade(t), smooth, slot, whole, planes, bytes });
    drop(ready);
    // Normal early pages prepare the same fallback cover. Do it only
    // after publishing, without a flight lock or a pending slot entry.
    if at == pixels::epoch() && t.w == t.h {
        let _ = super::super::warm_cover(at, t.w, t.h, &t.rgba);
    }
}
