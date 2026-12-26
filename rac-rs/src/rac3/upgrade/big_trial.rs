//! `RAC3_LEVELUP_TEST=FROM-TO[.vN],...` (hidden runs): the big scenes of these pairs of model classes (hexadecimal, as the clip is
//! called) one after the other, some fields after the start of any save, without experience, a threshold or the weapon in the bag.
//! `.vN` = the change to level N; `.bare` behind it = without the card. With more than one, a film (`RAC_LEVELUP_FILM`) has a folder for each.
use super::{class_of, STEADY};
use crate::arsenal::ALL;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::OnceLock;

struct Wish {
	name: String,
	from: u16,
	to: u16,
	level: Option<u8>,
	bare: bool,
}

/// How many have begun.
static BEGUN: AtomicUsize = AtomicUsize::new(0);

fn wishes() -> &'static [Wish] {
	static W: OnceLock<Vec<Wish>> = OnceLock::new();
	W.get_or_init(|| {
		let one = |name: &str| {
			let (v, bare) = name.strip_suffix(".bare").map_or((name, false), |v| (v, true));
			let (pair, level) = v.split_once(".v").map_or((v, None), |(p, l)| (p, l.parse().ok()));
			let (a, b) = pair.split_once('-')?;
			Some(Wish { bare, name: name.into(), from: u16::from_str_radix(a, 16).ok()?, to: u16::from_str_radix(b, 16).ok()?, level })
		};
		std::env::var("RAC3_LEVELUP_TEST").map(|v| v.split(',').filter_map(|v| one(v.trim())).collect()).unwrap_or_default()
	})
}

/// The scene that plays was wished without its card.
pub(super) fn bare() -> bool {
	BEGUN.load(Relaxed).checked_sub(1).and_then(|i| wishes().get(i)).is_some_and(|w| w.bare)
}

/// The folder of the film of the scene that plays, when there are several.
pub(super) fn folder() -> Option<&'static str> {
	let w = wishes();
	(w.len() > 1).then(|| w.get(BEGUN.load(Relaxed).checked_sub(1)?).map(|w| w.name.as_str())).flatten()
}

/// The family and its two levels, each wish once. Asked only while no scene is on.
pub(super) fn due(ram: &[u8], steady: u32, cached: &mut u32) -> Option<(usize, [u8; 2])> {
	let w = wishes().get(BEGUN.load(Relaxed)).filter(|_| steady >= STEADY)?;
	super::table(ram, cached)?;
	BEGUN.fetch_add(1, Relaxed);
	for (i, f) in ALL.iter().enumerate() {
		for v in 1..f.records.len() as u8 {
			let there = f.records[usize::from(v)] != 0 && w.level.is_none_or(|l| l == v + 1);
			if there && class_of(ram, cached, i, v) == Some(w.from) && class_of(ram, cached, i, v + 1) == Some(w.to) {
				return Some((i, [v, v + 1]));
			}
		}
	}
	eprintln!("upgrade: test {}: no weapon changes like this", w.name);
	None
}
