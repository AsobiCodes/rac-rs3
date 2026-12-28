//! Prepare the first slot batch and the missing bank pages together.
use super::{Key, Page, Source, make, pages, select};
#[cfg(test)]
use super::Texture;
use crate::viewer::{framecsv, profile};
use rayon::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

static FAILED: AtomicBool = AtomicBool::new(false);

pub(in crate::viewer) fn enabled() -> bool {
	cfg!(panic = "unwind")
		&& crate::devtune::f32("tex_pair", 0.) > 0.5
		&& !FAILED.load(Ordering::Relaxed)
		&& crate::viewer::bgpool::local_frame_threads() >= 2
		&& crate::devtune::f32("tex_ready", 1.) > 0.5
		&& crate::devtune::f32("pages_early", 1.) > 0.5
}

pub(in crate::viewer) fn current(generation: u64) -> bool {
	crate::serve::generation() == generation && !crate::viewer::metalpipe::boot::groups::stopped()
}

pub(in crate::viewer) struct Batch<'a> {
	sources: Vec<Source<'a>>,
	generation: u64,
}

pub(in crate::viewer) struct Made {
	items: Vec<(Key, Page)>,
	generation: u64,
}

impl<'a> Batch<'a> {
	pub(in crate::viewer) fn new(want: &[Key], textures: &'a impl crate::viewer::gpu::plan64::TextureSet, wants: impl Fn(u32, bool) -> bool) -> Option<Self> {
		let generation = crate::serve::generation();
		let sources = select(want, textures, wants);
		(!sources.is_empty() && current(generation)).then_some(Self { sources, generation })
	}

	fn build(&self) -> Made {
		let generation = self.generation;
		if super::pixels::enabled("page_batch") && current(generation) {
            let items = super::pixels::attempt(|| super::build(&self.sources, true)).unwrap_or_default();
            return Made { items, generation };
        }
        let items = self
            .sources
			.par_iter()
			.filter_map(|&(at, t)| {
				if !current(generation) {
					return None;
				}
				let mut page = make(t, at.1)?;
				page.paired = true;
				Some((at, page))
			})
			.collect();
		Made { items, generation }
	}

	pub(in crate::viewer) fn join<S: Send>(&self, count: usize, slots: impl Fn() -> S + Sync) -> (S, Made) {
		let cpu = profile::span("tex_pair_cpu");
		let start = Instant::now();
		let [mut a, mut b] = [Timing { start, end: start }; 2];
		let (result, retry) = together(&FAILED, || a.run(&slots), || b.run(|| self.build()));
		let end = Instant::now();
		drop(cpu);
		if profile::on() {
			a.report("tex_ready");
			b.report("page_early");
			if crate::devtune::f32("page_flight", 0.) > 0.5 {
				// Logical input texels, counting each requested key once.
				let requested = self.sources.iter().map(|(_, t)| t.rgba.len()).sum::<usize>();
				let reused = result.1.items.iter()
					.filter(|(_, p)| matches!(p.source.as_ref(), Some((_, super::Snapshot::Live(..)))))
					.map(|(_, p)| p.size.0 * p.size.1).sum::<usize>();
				profile::span_add("page_n_source", requested as f32 * 1e-3);
				profile::span_add("page_n_flight", reused as f32 * 1e-3);
			}
			if !retry {
				profile::span_add("tex_pair_join", end.duration_since(a.end).as_secs_f32() * 1000.);
			}
		}
		if framecsv::events::enabled() {
			let n = self.sources.len();
			let companions = self.sources.iter().filter(|((_, paged), _)| *paged).count();
			let us = |t: Instant| t.duration_since(start).as_micros();
			let detail = format!(
				"{} slots={count} pages={n} companions={companions} slots_us={}-{} pages_us={}-{} last_us={} total_us={} retry={retry}",
				stamp(),
				us(a.start),
				us(a.end),
				us(b.start),
				us(b.end),
				us(a.end.max(b.end)),
				us(end)
			);
			drop(framecsv::events::event("tex_pair", &detail, count + n + companions));
		}
		result
	}
}

// Join unwinds only after both branches have stopped. Retry before any upload.
fn together<S: Send, P: Send>(failed: &AtomicBool, mut slots: impl FnMut() -> S + Send, mut build: impl FnMut() -> P + Send) -> ((S, P), bool) {
	match catch_unwind(AssertUnwindSafe(|| rayon::join(&mut slots, &mut build))) {
		Ok(result) => (result, false),
		Err(_) => {
			failed.store(true, Ordering::Relaxed);
			let _retry = profile::span("tex_pair_retry");
			((slots(), build()), true)
		}
	}
}

#[derive(Clone, Copy)]
struct Timing {
	start: Instant,
	end: Instant,
}

impl Timing {
	fn run<T>(&mut self, work: impl FnOnce() -> T) -> T {
		self.start = Instant::now();
		let result = work();
		self.end = Instant::now();
		result
	}

	fn report(&self, name: &'static str) {
		profile::span_add(name, self.end.duration_since(self.start).as_secs_f32() * 1000.);
	}
}

thread_local! {
	static PUBLISHED: Cell<bool> = const { Cell::new(false) };
	static REDRAW: Cell<u64> = const { Cell::new(1) };
	static STATS: RefCell<Stats> = RefCell::new(Stats::default());
}

pub(super) fn publish_extra(items: Vec<(Key, Page)>) {
    if !items.is_empty() {
        super::publish(items);
        PUBLISHED.set(true);
    }
}

impl Made {
	pub(in crate::viewer) fn publish(self) {
		if self.items.is_empty() || !current(self.generation) {
			return;
		}
		super::publish(self.items);
		PUBLISHED.set(true);
	}
}

pub(in crate::viewer) fn finish() {
	if PUBLISHED.replace(false) {
		// Startup pages may still be waiting for their first draw.
		pages().retain(|_, page| !page.paired);
	}
	if profile::on() {
		STATS.with_borrow_mut(Stats::flush);
		REDRAW.set(REDRAW.get().wrapping_add(1));
	}
}

fn stamp() -> String {
	let field = framecsv::FIELD.load(Ordering::Relaxed);
	format!("field={field} redraw={} stamp={}", REDRAW.get(), crate::viewer::frame_clock::stamp())
}

#[derive(Default)]
struct Stats {
	requests: HashMap<Key, &'static str>,
	counts: HashMap<&'static str, usize>,
}

impl Stats {
	fn count(&mut self, name: &'static str) {
		*self.counts.entry(name).or_default() += 1;
	}

	fn lookup(&mut self, at: Key, found: bool, valid: bool) {
		let reason = self.requests.remove(&at).unwrap_or("page_no_request");
		if valid {
			self.count("page_hit");
			self.count(if at.1 { "page_hit_companion" } else { "page_hit_single" });
		} else {
			self.count("page_miss");
			self.count(if at.1 { "page_miss_companion" } else { "page_miss_single" });
			self.count(if found { "page_changed" } else { reason });
		}
	}

	fn flush(&mut self) {
		self.requests.clear();
		if self.counts.is_empty() {
			return;
		}
		for (&name, &count) in &self.counts {
			profile::span_add(name, count as f32 * 1e-3);
		}
		if framecsv::events::enabled() {
			let detail = format!("{} {:?}", stamp(), self.counts);
			let total = self.counts.get("page_hit").copied().unwrap_or(0) + self.counts.get("page_miss").copied().unwrap_or(0);
			drop(framecsv::events::event("page_lookup", &detail, total));
		}
		self.counts.clear();
	}
}

pub(super) fn request(at: Key, reason: &'static str) {
	if profile::on() {
		STATS.with_borrow_mut(|s| {
			if s.requests.insert(at, reason) != Some(reason) && reason == "page_limit" {
				s.count("page_reject_limit");
			}
		});
	}
}

pub(super) fn lookup(at: Key, found: bool, valid: bool) {
	if profile::on() {
		STATS.with_borrow_mut(|s| s.lookup(at, found, valid));
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::viewer::studio::winner::pages::{early, generate};

	fn image(w: usize, h: usize) -> Texture {
		let rgba = (0..w * h).map(|i| [i as u8, 193, (i * 13) as u8, (i * 37 + 1) as u8]).collect();
		Texture { w, h, rgba }
	}

	#[test]
	fn misses_distinguish_the_limit_changed_content_and_absent_requests() {
		let mut stats = Stats::default();
		stats.requests.insert((1, true), "page_limit");
		stats.lookup((1, true), false, false);
		stats.lookup((2, false), true, false);
		stats.lookup((3, false), false, false);
		stats.lookup((4, true), true, true);
		assert_eq!(stats.counts["page_miss"], 3);
		assert_eq!(stats.counts["page_miss_single"], 2);
		for name in ["page_limit", "page_changed", "page_no_request", "page_miss_companion", "page_hit", "page_hit_companion"] {
			assert_eq!(stats.counts[name], 1);
		}
	}

	#[test]
	fn selection_keeps_the_prefix_and_counts_both_layers() {
		let textures: HashMap<_, _> = (0..52).map(|key| (key, image(1, 2))).collect();
		let mut want = vec![(99, false), (0, false)];
		assert!(Batch::new(&want, &textures, |key, _| key != 0).is_none());
		want.extend((1..=47).map(|key| (key, false)));
		want.extend([(48, true), (49, false)]);
		let batch = Batch::new(&want, &textures, |key, _| key != 0).unwrap();
		assert_eq!(batch.sources.len(), 47);
		assert_eq!(batch.sources.last().unwrap().0, (47, false));
		let pairs: Vec<_> = (0..25).map(|key| (key, true)).collect();
		let batch = Batch::new(&pairs, &textures, |_, _| true).unwrap();
		assert_eq!(batch.sources.iter().map(|s| s.0).collect::<Vec<_>>(), pairs[..24]);
	}

	#[test]
	fn every_bank_mip_matches_immediate_generation() {
		let textures = HashMap::from([(1, image(1, 7)), (2, image(3, 6))]);
		let want = [(1, false), (2, true)];
		let batch = Batch::new(&want, &textures, |_, _| true).unwrap();
		let (_, made) = batch.join(1, || 1);
		assert_eq!(made.items.len(), 2);
		for ((key, page), expected) in made.items.iter().zip(want) {
			assert_eq!(*key, expected);
			let t = &textures[&key.0];
			let height = if key.1 { t.h / 2 } else { t.h };
			assert_eq!(page.sets.len(), 1 + usize::from(key.1));
			for (i, levels) in page.sets.iter().enumerate() {
				let mut pixels = t.rgba.chunks_exact(t.w * height).nth(i).unwrap().to_vec();
				if i == 1 {
					for pixel in &mut pixels {
						pixel[3] /= 2;
					}
				}
				assert_eq!(levels.len(), 8);
				generate(&pixels, t.w, height, |k, px| {
					assert!(levels[k as usize].as_slice() == px, "page {key:?}, half {i}, mip {k}");
				});
			}
		}
	}

	#[test]
	fn take_checks_pixels_once_and_skipped_frame_keeps_only_startup_pages() {
		let mut textures = HashMap::from([(71, image(1, 3))]);
		let at = (71, false);
		let startup = (72, false);
		let batch = Batch::new(&[at], &textures, |_, _| true).unwrap();
		let (_, made) = batch.join(1, || 1);
		assert!(!pages().contains_key(&at));
		let page = &made.items[0].1;
		let copy = |paired| Page { source: page.source.clone(), sum: page.sum, size: page.size, paired, sets: page.sets.clone() };
		let initial = copy(false);
		let skipped = copy(true);
		let changed = copy(true);
		let stale = copy(true);
		made.publish();
		assert!(early::take(71, false, &textures[&71]).is_some());
		assert!(early::take(71, false, &textures[&71]).is_none());
		pages().insert(at, changed);
		textures.get_mut(&71).unwrap().rgba[1][3] ^= 1;
		assert!(early::take(71, false, &textures[&71]).is_none());
		assert!(!pages().contains_key(&at));
		pages().insert(startup, initial);
		Made { items: vec![(at, skipped)], generation: crate::serve::generation() }.publish();
		finish();
		assert!(!pages().contains_key(&at));
		assert!(pages().remove(&startup).is_some());
		Made { items: vec![(at, stale)], generation: crate::serve::generation().wrapping_add(1) }.publish();
		assert!(!pages().contains_key(&at));
	}

	#[cfg(panic = "unwind")]
	#[test]
	fn either_panic_joins_and_recomputes_both_private_results_once() {
		for fail_slots in [true, false] {
			let failed = AtomicBool::new(false);
			let (mut a, mut b) = (0, 0);
			let (result, retry) = together(
				&failed,
				|| {
					a += 1;
					assert!(!fail_slots || a > 1);
					vec![a]
				},
				|| {
					b += 1;
					assert!(fail_slots || b > 1);
					vec![b]
				},
			);
			assert!(retry && failed.load(Ordering::Relaxed));
			assert_eq!((a, b), (2, 2));
			assert_eq!(result, (vec![2], vec![2]));
		}
	}
}
