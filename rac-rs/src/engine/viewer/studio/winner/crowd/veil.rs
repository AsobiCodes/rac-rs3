//! Glass of live bodies. A page the game has half-transparent everywhere must never be written into the solid packet: its faces stay with the
//! ordered blend pass of the regular draw (depth tested, over the finished picture), the other faces stay in the packet.
//! A framed pane (an even sheet of glass with solid bars, `texpack/veil.rs` framed) is glass too: its bars are drawn solid by that same pass.
//! General rule by the page in use, no list of models. Switch: RAC_TUNE winner_veil=0.
use super::{Live, cover::{Pages, cover}, mixed::Materials, paged};
pub(in crate::viewer::studio::winner) use super::cover::Cover;
use rac_formats::{level::Texture, mobies::MobyClass};
use std::{collections::HashMap, sync::{Arc, Weak}};

/// Another picture of another cover (a stand-in, then the decoded one) opens the answers that were given for the old one. RAC_TUNE veil_fresh=0:
/// the first answer stays, also one given without the picture.
pub(in crate::viewer::studio::winner) fn fresh() -> bool {
	crate::devtune::f32("veil_fresh", 1.) > 0.5
}

pub(in crate::viewer::studio::winner) fn cover_of(t: &Texture) -> Cover {
	if let Some((kind, _)) = super::scan::one(t) { return kind; }
	if pane(t) { Cover::Soft } else { cover(&t.rgba) }
}

pub(super) fn pane(t: &Texture) -> bool {
	painted_pane(t) || crate::texpack::veil::framed(t)
}

/// A line of the log for an answer thrown away; the first 200 of a run.
pub(super) fn note(line: std::fmt::Arguments<'_>) {
	static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
	if N.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < 200 {
		eprintln!("winner: cover: {line}");
	}
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(in crate::viewer::studio::winner) enum Veil {
	None,
	/// Some materials: the body is split.
	Part,
	/// Every material: the whole body stays with the regular draw.
	All,
}

/// The tinted tail blends by the same alpha as the lit part (`moby_a`): its glass counts too (R&C3 map 8: the door panes). Else a solid plate
/// lay in the pane's own plane and the two flickered.
fn tails() -> bool {
	crate::devtune::f32("tail_glass", 1.) > 0.5
}

/// A painted pane: open over a third of the page at least, soft over a fifth, and only its thin lines solid. Not a cut-out (no soft part) and not
/// a coat whose alpha is its gloss (no open part). R&C3: 5 bodies of maps 1 to 28, among them the hall windows of map 8. The regular draw writes
/// the depth of the solid lines only.
fn painted_pane(t: &Texture) -> bool {
	if crate::devtune::f32("thin_pane", 0.) <= 0.5 {
		return false;
	}
	let count = |r: std::ops::RangeInclusive<u8>| t.rgba.iter().filter(|p| r.contains(&p[3])).count() * 100;
	let n = t.rgba.len();
	count(0..=15) >= n * 30 && count(16..=235) >= n * 20 && count(251..=255) < n * 10
}

/// The veiled materials of a body, and the pages that were asked. A page that is not there: no glass, and that page alone.
pub(super) fn keys(a: &Live<'_>) -> (Vec<u32>, Veil, Pages) {
	let ready = super::scan::batch(a);
    keys_by(a, |key, t| ready.iter().find(|p| p.0 == key).map_or_else(|| cover_of(t), |p| p.1.value.0))
}

pub(super) fn keys_by(a: &Live<'_>, mut read: impl FnMut(u32, &Texture) -> Cover) -> (Vec<u32>, Veil, Pages) {
	let mesh = &a.class.mesh;
	let mask = rac_formats::mobies::KEY_MASK;
	let mut seen: Vec<(u32, bool)> = Vec::new();
	let mut pages = Pages::default();
	let keep_tail = !tails() && a.tint.is_some();
	for &(material, face) in &mesh.faces {
		let key = material & mask;
		let tail = keep_tail && face.iter().all(|&i| i as usize >= a.class.colour_start);
		let at = match seen.iter().position(|s| s.0 == key) {
			Some(i) => i,
			None => {
				let Some(t) = a.textures.get(&key) else { return (Vec::new(), Veil::None, Pages(vec![(key, Cover::Missing)])) };
				let class = read(key, t);
				pages.0.push((key, class));
				seen.push((key, class == Cover::Soft));
				seen.len() - 1
			}
		};
		seen[at].1 &= !tail;
	}
	let all = seen.iter().all(|s| s.1);
	let veiled: Vec<u32> = seen.iter().filter(|s| s.1).map(|s| s.0).collect();
	let kind = if veiled.is_empty() { Veil::None } else if all { Veil::All } else { Veil::Part };
	(veiled, kind, pages)
}

/// Suits, detailed bodies, weapons and figures have pages of their own whose alpha is no cover.
pub(super) fn eligible(a: &Live<'_>) -> bool {
	eligible_with(a, || paged::has(&a.class.mesh))
}

pub(super) fn eligible_with(a: &Live<'_>, paged: impl FnOnce() -> bool) -> bool {
	let gear = a.class.mesh.uvs.first().is_some_and(|&[u, v]| (1105.0..1775.0).contains(&u) || (((1034.0..1069.0).contains(&u) || (10.0..45.0).contains(&u)) && (-45.0..-9.0).contains(&v)));
	a.costume_crc == 0 && !a.detailed && a.alpha == 128 && !a.additive && !gear && !paged() && crate::devtune::f32("winner_veil", 1.) > 0.5
}

/// A page of this body has holes the solid packet must leave open: the share of them. The same bodies as `split`; RAC_TUNE cast_holes=0: never.
/// Suits, weapons and detailed bodies keep something else in the fourth channel of their pages.
pub(super) fn holes(a: &Live<'_>, t: &Texture) -> f32 {
	if crate::devtune::f32("cast_holes", 1.) <= 0.5 || !eligible(a) { return 0.; }
    if let Some((_, gap)) = super::scan::one(t) { return gap; }
    if cover_of(t) == Cover::Cut { super::cover::open(&t.rgba) } else { 0. }
}

pub(super) fn split(a: &Live<'_>) -> (Option<Materials>, Pages) {
	if !eligible(a) {
		return Default::default();
	}
	let (veiled, kind, pages) = keys(a);
	((kind == Veil::Part).then(|| Materials::veiled(a, veiled)), pages)
}

struct Answer {
	veil: Veil,
	pages: Pages,
	class_id: u32,
	/// A page has another class since.
	old: bool,
	/// Holds the address in the key: a class built later never gets the answer of a dead one.
	_class: Weak<MobyClass>,
}

/// The answer per class, so that the pages are read once and not every field.
#[derive(Default)]
pub(in crate::viewer::studio::winner) struct Known(HashMap<(u64, usize, bool, bool), Answer>);

impl Known {
	pub(in crate::viewer::studio::winner) fn clear(&mut self) {
		self.0.clear();
	}
	pub(in crate::viewer::studio::winner) fn of(&mut self, a: &Live<'_>) -> Veil {
		if a.costume_crc != 0 || a.detailed || a.alpha != 128 || a.additive {
			return Veil::None;
		}
		let at = (a.id, Arc::as_ptr(a.class) as usize, a.tint.is_some(), tails());
		let before = self.0.get(&at);
		if let Some(k) = before && !k.old && !came(&k.pages, a) {
			return k.veil;
		}
		let (_, veil, pages) = if eligible(a) { keys(a) } else { (Vec::new(), Veil::None, Pages::default()) };
		if let Some(k) = before {
			note(format_args!("body class={:x} mesh={:016x} asked again: {:?} -> {veil:?} pages={:x?}", a.class_id, a.id, k.veil, pages.0));
		} else if let Some(key) = pages.missing() {
			note(format_args!("body class={:x} mesh={:016x} waits for key={key:08x}", a.class_id, a.id));
		}
		if veil != Veil::None {
			eprintln!("winner: see-through body class={:x} mesh={:016x} {}", a.class_id, a.id, if veil == Veil::All { "whole" } else { "part" });
		}
		let class = if fresh() { Arc::downgrade(a.class) } else { Weak::new() };
		self.0.insert(at, Answer { veil, pages, class_id: a.class_id, old: false, _class: class });
		veil
	}
	pub(in crate::viewer::studio::winner) fn uses(&self, key: u32) -> bool {
		self.0.values().any(|k| k.pages.uses(key))
	}
	/// Page `key` has the class `now`: the answers given for another one are asked again.
	pub(in crate::viewer::studio::winner) fn forget(&mut self, key: u32, now: Cover) {
		for (at, k) in self.0.iter_mut().filter(|(_, k)| !k.old) {
			if let Some(was) = k.pages.turned(key, now) {
				k.old = true;
				note(format_args!("answer {:?} thrown away: class={:x} mesh={:016x} key={key:08x} {was:?} -> {now:?}", k.veil, k.class_id, at.0));
			}
		}
	}
}

/// The page an answer had to do without is there now.
pub(super) fn came(pages: &Pages, a: &Live<'_>) -> bool {
	pages.missing().is_some_and(|k| a.textures.contains_key(&k)) && fresh()
}

impl super::Crowd {
	pub(in crate::viewer::studio::winner) fn uses(&self, key: u32) -> bool {
		self.slots.values().any(|e| e.pages.uses(key))
	}
	/// The bodies put in with another class of page `key` are put in again.
	pub(in crate::viewer::studio::winner) fn forget(&mut self, key: u32, now: Cover) {
		for (slot, e) in self.slots.iter_mut().filter(|(_, e)| !e.mesh.ptr_eq(&Weak::new())) {
			if let Some(was) = e.pages.turned(key, now) {
				e.mesh = Weak::new();
				note(format_args!("entry thrown away: slot={slot} mesh={:016x} key={key:08x} {was:?} -> {now:?}", e.signature.0));
			}
		}
	}
}
