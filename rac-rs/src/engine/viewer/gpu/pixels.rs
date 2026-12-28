//! Immutable CPU results. A checksum narrows the search, never decides equality.
mod probe;
use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{
	Arc, Mutex, Weak,
	atomic::{AtomicU64, Ordering},
};

static LEVEL: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Epoch(u64, u64);

pub(crate) fn epoch() -> Epoch {
	Epoch(crate::serve::generation(), LEVEL.load(Ordering::Acquire))
}

pub(crate) fn reset() {
	LEVEL.fetch_add(1, Ordering::AcqRel);
}

pub(crate) fn enabled(name: &str) -> bool {
	cfg!(panic = "unwind") && crate::devtune::f32(name, 1.) > 0.5
}

pub(crate) fn local() -> bool {
	crate::viewer::bgpool::local_frame_threads() >= 2
}

pub(crate) fn attempt<T>(work: impl FnOnce() -> T) -> Option<T> {
	catch_unwind(AssertUnwindSafe(work)).ok()
}

pub(crate) type Pixels = Vec<[u8; 4]>;

// Keep aliases on one worker so a cold image has only one producer.
pub(crate) fn groups<'a>(images: impl Iterator<Item = (bool, Option<&'a rac_formats::level::Texture>)>) -> Vec<Vec<usize>> {
	let mut groups: Vec<Vec<usize>> = Vec::new();
	let mut seen = std::collections::HashMap::<_, Vec<(&rac_formats::level::Texture, usize)>>::new();
	for (i, (paired, image)) in images.enumerate() {
		let Some(t) = image else {
			groups.push(vec![i]);
			continue;
		};
		let sample: [_; 8] = std::array::from_fn(|j| t.rgba.get(j * t.rgba.len() / 8).copied().unwrap_or_default());
		let bucket = seen.entry((paired, t.w, t.h, sample)).or_default();
		if let Some((_, group)) = bucket.iter().find(|(old, _)| old.rgba == t.rgba) {
			groups[*group].push(i);
		} else {
			bucket.push((t, groups.len()));
			groups.push(vec![i]);
		}
	}
	groups
}

pub(crate) struct Entry<T> {
	pub pixels: Arc<Pixels>,
	pub value: T,
	key: (usize, usize, u32),
	bytes: usize,
}

pub(crate) struct Store<T> {
	limit: usize,
	inner: Mutex<Shelf<T>>,
}

struct Shelf<T> {
	epoch: Epoch,
	used: usize,
	items: VecDeque<Arc<Entry<T>>>,
	pending: Vec<Arc<Pending<T>>>,
}

type Key = (usize, usize, u32);

struct Pending<T> {
	key: Key,
	pixels: Arc<Pixels>,
	result: std::sync::OnceLock<Option<Arc<Entry<T>>>>,
}

// Skip only allocations already compared by this lookup. Pending and ready
// entries share their immutable source Arc. A weak reference prevents address
// recycling across unlocks without keeping evicted images resident.
fn retry_probe(misses: &mut Vec<Weak<Pixels>>, pixels: &Arc<Pixels>) -> bool {
	if crate::devtune::f32("slot_ticket", 0.) <= 0.5 { return false; }
	misses.push(Arc::downgrade(pixels));
	true
}

impl<T> Store<T> {
	pub const fn new(limit: usize) -> Self {
		Self {
			limit,
			inner: Mutex::new(Shelf {
				epoch: Epoch(0, 0),
				used: 0,
				items: VecDeque::new(),
				pending: Vec::new(),
			}),
		}
	}

	pub fn get(&self, stamp: Epoch, w: usize, h: usize, src: &[[u8; 4]], make: impl FnOnce() -> (T, usize)) -> Arc<Entry<T>> {
		let key = (w, h, probe::bucket(src));
		let mut own: Option<Arc<Pending<T>>> = None;
		let mut misses = Vec::<Weak<Pixels>>::new();
		let mut skip_lookup = false;
		loop {
			let mut s = self.inner.lock().unwrap_or_else(|e| e.into_inner());
			if s.epoch != stamp && stamp == epoch() {
				s.items.clear();
				s.pending.clear();
				s.used = 0;
				s.epoch = stamp;
			}
			if !skip_lookup && s.epoch == stamp {
				let unseen = |image: &Arc<Pixels>| misses.iter().all(|m| m.as_ptr() != Arc::as_ptr(image));
				if let Some(p) = s.items.iter().rev().find(|p| p.key == key && unseen(&p.pixels)).cloned() {
					drop(s);
					if p.pixels.as_slice() == src {
						return p;
					}
					skip_lookup = !retry_probe(&mut misses, &p.pixels);
					continue;
				}
				if let Some(p) = s.pending.iter().find(|p| p.key == key && unseen(&p.pixels)).cloned() {
					drop(s);
					// A producer never depends on another image. Aliased halves run as leaf jobs.
					if p.pixels.as_slice() == src {
						if let Some(item) = p.result.wait() {
							return item.clone();
						}
					}
					skip_lookup = !retry_probe(&mut misses, &p.pixels);
					continue;
				}
			}
			if let Some(p) = own.as_ref() {
				if s.epoch == stamp {
					s.pending.push(Arc::clone(p));
				}
				break;
			}
			drop(s);
			own = Some(Arc::new(Pending {
				key,
				pixels: Arc::new(src.to_vec()),
				result: std::sync::OnceLock::new(),
			}));
		}
		let own = own.unwrap();
		let made = catch_unwind(AssertUnwindSafe(|| {
			let (value, extra) = make();
			let bytes = 128 + std::mem::size_of::<T>() + src.len() * 4 + extra;
			Arc::new(Entry {
				pixels: own.pixels.clone(),
				value,
				key,
				bytes,
			})
		}));
		let _ = own.result.set(made.as_ref().ok().cloned());
		let mut s = self.inner.lock().unwrap_or_else(|e| e.into_inner());
		s.pending.retain(|p| !Arc::ptr_eq(p, &own));
		if let Ok(item) = &made
			&& item.bytes <= self.limit
			&& s.epoch == stamp
			&& stamp == epoch()
		{
			while s.used + item.bytes > self.limit || s.items.len() >= 512 {
				let old = s.items.pop_front().unwrap();
				s.used -= old.bytes;
			}
			s.used += item.bytes;
			s.items.push_back(item.clone());
		}
		drop(s);
		match made {
			Ok(item) => item,
			Err(panic) => std::panic::resume_unwind(panic),
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	#[test]
	fn aliases_check_the_unsampled_bytes_and_the_layout() {
		use rac_formats::level::Texture;
		let a = Texture {
			w: 16,
			h: 1,
			rgba: vec![[0; 4]; 16],
		};
		let mut b = Texture {
			w: 16,
			h: 1,
			rgba: a.rgba.clone(),
		};
		b.rgba[15][3] = 9;
		let jobs = [(false, &a), (false, &b), (true, &a), (false, &a)];
		assert_eq!(groups(jobs.into_iter().map(|(p, t)| (p, Some(t)))), vec![vec![0, 3], vec![1], vec![2]]);
	}

	#[test]
	fn exact_shape_and_pixels_with_a_byte_limit() {
		let s = Store::new(200);
		let at = epoch();
		let a = [[0; 4], [255; 4]];
		let p = s.get(at, 1, 2, &a, || (1, 0));
		assert!(Arc::ptr_eq(&p, &s.get(at, 1, 2, &a, || panic!())));
		assert_eq!(s.get(at, 2, 1, &a, || (2, 0)).value, 2);
		assert_eq!(s.get(at, 2, 1, &[[1; 4]; 2], || (3, 0)).value, 3);
		assert_eq!(s.inner.lock().unwrap().items.len(), 1);
		assert_eq!(s.get(at, 1, 2, &a, || (4, 201)).value, 4);
		assert_eq!(s.inner.lock().unwrap().items.len(), 1);
	}

	#[test]
	fn one_producer_for_a_cold_image() {
		let s = Store::new(1024);
		let at = epoch();
		let calls = std::sync::atomic::AtomicUsize::new(0);
		let read = || {
			s.get(at, 1, 1, &[[1; 4]], || {
				calls.fetch_add(1, Ordering::Relaxed);
				(17, 0)
			})
		};
		let (a, b) = rayon::join(read, read);
		assert!(Arc::ptr_eq(&a, &b));
		assert_eq!(calls.load(Ordering::Relaxed), 1);
	}

	#[cfg(panic = "unwind")]
	#[test]
	fn failed_work_publishes_nothing() {
		let s = Store::<()>::new(200);
		assert!(attempt(|| s.get(epoch(), 1, 1, &[[0; 4]], || panic!())).is_none());
		assert!(s.inner.lock().unwrap().items.is_empty());
		assert!(s.inner.lock().unwrap().pending.is_empty());
		let _ = s.get(epoch(), 1, 1, &[[0; 4]], || ((), 0));
	}
}
