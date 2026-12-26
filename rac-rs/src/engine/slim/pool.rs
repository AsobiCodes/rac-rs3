//! The threads that unpack: one set for the whole process, asleep while nothing is read. Four large files at a time were 4 x 12 threads before and
//! took the time from the map's other loaders; a small file paid for starting them.
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};

/// Work on numbered pieces. `work` points into the stack of `run`, which does not return while somebody is `inside`.
struct Job { work: *const (dyn Fn(usize) + Sync), all: usize, next: AtomicUsize, inside: AtomicUsize, broke: AtomicBool }
// SAFETY: `work` is Sync, and is only called between `join` and `leave`, for which `run` waits.
unsafe impl Send for Job {}
unsafe impl Sync for Job {}

struct Pool { jobs: Mutex<Vec<Arc<Job>>>, wake: Condvar, left: Condvar, threads: usize, news: AtomicUsize }

impl Pool {
	fn lock(&self) -> MutexGuard<'_, Vec<Arc<Job>>> { self.jobs.lock().unwrap_or_else(|e| e.into_inner()) }
}

/// Helpers beside the threads that ask: half the processor's threads, at most 12.
fn most() -> usize { super::test::set().threads.unwrap_or_else(|| std::thread::available_parallelism().map_or(4, |n| n.get().div_ceil(2)).min(12)).saturating_sub(1) }

fn pool() -> &'static Pool {
	static P: OnceLock<&'static Pool> = OnceLock::new();
	P.get_or_init(|| {
		let p: &'static Pool = Box::leak(Box::new(Pool { jobs: Mutex::default(), wake: Condvar::new(), left: Condvar::new(), threads: most(), news: AtomicUsize::new(0) }));
		for i in 0..p.threads { let _ = std::thread::Builder::new().name(format!("slim-{i}")).spawn(move || help(p)); }
		p
	})
}

/// Pieces of `j` until none is left or `go` says no.
fn drain(j: &Job, go: impl Fn() -> bool) {
	// SAFETY: see Job.
	let work = unsafe { &*j.work };
	while go() {
		let i = j.next.fetch_add(1, Relaxed);
		if i >= j.all { break }
		work(i);
	}
}

fn help(p: &'static Pool) {
	// a map may be loaded while the last one is still played (measured: loading is not slower for it)
	if !super::test::set().high { crate::hot::idle() }
	let mut jobs = p.lock();
	loop {
		// the smallest rest first, looked at again with every new file: somebody waits for a small one while hundreds of megabytes are on their way
		let j = jobs.iter().filter(|j| j.next.load(Relaxed) < j.all).min_by_key(|j| j.all - j.next.load(Relaxed).min(j.all)).cloned();
		let Some(j) = j else { jobs = p.wake.wait(jobs).unwrap_or_else(|e| e.into_inner()); continue };
		j.inside.fetch_add(1, Relaxed);
		let news = p.news.load(Relaxed);
		drop(jobs);
		if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| drain(&j, || p.news.load(Relaxed) == news))).is_err() { j.broke.store(true, Relaxed) }
		jobs = p.lock();
		if j.inside.fetch_sub(1, Relaxed) == 1 { p.left.notify_all() }
	}
}

/// `work(0..all)` on this thread and the helpers that are free. Comes back when all of it is done.
pub fn run(all: usize, work: &(dyn Fn(usize) + Sync)) {
	if all < 2 || most() == 0 { return (0..all).for_each(work) }
	let p = pool();
	// SAFETY: only the lifetime is taken off; End below waits until nobody uses it, also when `work` panics here.
	let work = unsafe { std::mem::transmute::<*const (dyn Fn(usize) + Sync), *const (dyn Fn(usize) + Sync + 'static)>(work) };
	let j = Arc::new(Job { work, all, next: AtomicUsize::new(0), inside: AtomicUsize::new(0), broke: AtomicBool::new(false) });
	struct End<'a>(&'a Pool, &'a Arc<Job>);
	impl Drop for End<'_> {
		fn drop(&mut self) {
			let mut jobs = self.0.lock();
			// out of the list first: from here on nobody can join
			jobs.retain(|j| !Arc::ptr_eq(j, self.1));
			while self.1.inside.load(Relaxed) > 0 { jobs = self.0.left.wait(jobs).unwrap_or_else(|e| e.into_inner()) }
		}
	}
	{ let mut jobs = p.lock(); jobs.push(j.clone()); p.news.fetch_add(1, Relaxed); }
	let end = End(p, &j);
	for _ in 0..p.threads.min(all - 1) { p.wake.notify_one() }
	drain(&j, || true);
	drop(end);
	assert!(!j.broke.load(Relaxed), "a helper of slim broke off");
}
