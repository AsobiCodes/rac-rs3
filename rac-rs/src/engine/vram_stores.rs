//! [PC] What a planet change leaves behind, on the card and in main memory (no retail counterpart).
//! Card: our copy of wgpu-hal (vulkan/rac_pools.rs) keeps what belongs to a level in blocks of its own. Here is the answer to "does it?": all that the
//! level's loader makes, all that the window makes while it takes the level in, and textures named "of-level ...". Before, small lasting things
//! lay between the level's and held 3.8 GB of empty 256 MB blocks open.
//! Main memory: Windows keeps the freed small pieces of the old level; `tidy_ram` hands them back.
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::*};

static LOADS: AtomicUsize = AtomicUsize::new(0);
static TAKES: AtomicBool = AtomicBool::new(false);
static PLAYING: AtomicBool = AtomicBool::new(false);

/// A level is loaded on this and other worker threads as long as this lives.
pub struct Loading;
impl Loading {
	pub fn begin() -> Loading {
		LOADS.fetch_add(1, AcqRel);
		Loading
	}
}
impl Drop for Loading {
	fn drop(&mut self) {
		LOADS.fetch_sub(1, AcqRel);
	}
}

/// The window takes a loaded level in (true) / is through with it.
pub fn taking(v: bool) {
	TAKES.store(v, Release);
	if !v { playing(true); }
}

/// A level is played (true): empty blocks of card memory stay ours, giving one back held the card for 7 to 36 ms in the middle of a turn. It is
/// left (false): they go back. RAC_TUNE vram_keep=0 = always at once.
pub fn playing(v: bool) {
	PLAYING.store(v, Release);
	wgpu::hal::vulkan::rac_pools::KEEP.store(v && crate::devtune::f32("vram_keep", 1.) != 0., Relaxed);
}

/// A scene is made or taken in: the old one lies beside it on the card.
pub fn changing() -> bool {
	TAKES.load(Acquire) || LOADS.load(Acquire) > 0
}

fn of_level() -> bool {
	let (takes, loads) = (TAKES.load(Acquire), LOADS.load(Acquire) > 0);
	(takes || loads)
		&& match std::thread::current().name() {
			// The window and its renderer: targets in the picture's size can be made while a level loads, they stay.
			Some("main" | "studio-render") => takes,
			Some("levelup" | "ui skin art") => false,
			_ => loads,
		}
}

/// Before the device is made.
pub fn on() {
	use wgpu::hal::vulkan::rac_pools as pools;
	pools::SMALL_BLOCKS.store(crate::devtune::f32("vram_blocks", 0.) > 0.5, Relaxed);
	pools::SHARED_UPLOADS.store(crate::devtune::f32("vram_uploads", 0.) > 0.5, Relaxed);
	pools::HOLD_UNTIL_LEAVE.store(crate::devtune::f32("vram_hold", 0.) > 0.5, Relaxed);
	let _ = wgpu::hal::vulkan::rac_pools::OF_LEVEL.set(of_level);
}

/// A streamed chunk also goes through the handover, while the level is playing.
pub(crate) fn before_play() -> bool {
	TAKES.load(Acquire) && !PLAYING.load(Acquire)
}

/// After `vram::kinds`: what still lies in the level's blocks (nothing of a level that was left should).
pub fn left_over() -> String {
	let Ok(r) = wgpu::hal::vulkan::rac_pools::REPORT.lock() else { return String::new() };
	let mut n = std::collections::BTreeMap::<&str, u32>::new();
	r.2.iter().for_each(|x| *n.entry(x.as_str()).or_default() += 1);
	let mut l: Vec<_> = n.into_iter().collect();
	l.sort_by_key(|x| std::cmp::Reverse(x.1));
	let names: Vec<String> = l.iter().take(12).map(|(k, c)| format!("{k} ({c})")).collect();
	format!(" | of a level still {} MB in blocks of {} MB: {}", r.0 / 1_000_000, r.1 / 1_000_000, names.join(", "))
}

/// The old level's data was dropped: the free pieces of the heaps go back to Windows, on a thread of its own (the loading page is up).
#[cfg(windows)]
pub fn tidy_ram() {
	use std::ffi::c_void;
	#[repr(C)]
	#[derive(Default)]
	struct Summary {
		cb: u32,
		allocated: usize,
		committed: usize,
		reserved: usize,
		max_reserve: usize,
	}
	#[link(name = "kernel32")]
	unsafe extern "system" {
		fn GetProcessHeaps(n: u32, heaps: *mut *mut c_void) -> u32;
		fn GetProcessHeap() -> *mut c_void;
		fn HeapSummary(heap: *mut c_void, flags: u32, s: *mut Summary) -> i32;
		fn HeapSetInformation(heap: *mut c_void, class: i32, info: *const c_void, len: usize) -> i32;
		fn HeapCompact(heap: *mut c_void, flags: u32) -> usize;
	}
	/// Only the heap our own allocations lie in. The others belong to the graphics driver and to libraries: they use them without a lock of
	/// Windows, and a look or a compaction from this thread while they work broke the game down at level changes.
	fn heaps(all: bool) -> Vec<*mut c_void> {
		let mut h = [std::ptr::null_mut(); 64];
		// SAFETY: the list has room for 64.
		let n = if all { unsafe { GetProcessHeaps(64, h.as_mut_ptr()) }.min(64) as usize } else { 0 };
		// SAFETY: no conditions.
		if all { h[..n].to_vec() } else { vec![unsafe { GetProcessHeap() }] }
	}
	fn sum(all: bool) -> (usize, usize) {
		heaps(all).into_iter().fold((0, 0), |t, h| {
			let mut s = Summary { cb: size_of::<Summary>() as u32, ..Default::default() };
			// SAFETY: a heap of this process, `s` is ours and says its size.
			if unsafe { HeapSummary(h, 0, &mut s) } == 0 { t } else { (t.0 + s.allocated, t.1 + s.committed) }
		})
	}
	// Proof only: RAC_TUNE tidy_old=N does it the old way with every heap, N times.
	let old = crate::devtune::f32("tidy_old", 0.).max(0.) as usize;
	let _ = std::thread::Builder::new().name("tidy-ram".into()).spawn(move || {
		let t = std::time::Instant::now();
		let how = [1u32, 0];
		for _ in 0..old.max(1) {
			let a = sum(old > 0);
			// SAFETY: class 3 = HeapOptimizeResources with its struct {version 1, flags 0}; HeapCompact only merges and gives back free pieces.
			unsafe {
				let own = if old > 0 { std::ptr::null_mut() } else { GetProcessHeap() };
				HeapSetInformation(own, 3, how.as_ptr().cast(), 8);
				heaps(old > 0).into_iter().for_each(|h| { HeapCompact(h, 0); });
			}
			let b = sum(old > 0);
			eprintln!("memory: main memory, small pieces: {} MB in use, {} MB held before, {} MB after, {} ms", a.0 >> 20, a.1 >> 20, b.1 >> 20, t.elapsed().as_millis());
		}
		crate::heap_who::list("level left");
	});
}
#[cfg(not(windows))]
pub fn tidy_ram() {}

/// Find-out for the test server (an order's `RAC_HEAP_LOG=1`, at its end, when the game stands still): every piece in use in the heaps by size. The
/// same save as first and as last order, planets between: what is more in the second list stays behind.
#[cfg(windows)]
pub fn heap_note() {
	use std::ffi::c_void;
	if !std::env::var("RAC_HEAP_LOG").is_ok_and(|v| v == "1") {
		return;
	}
	crate::heap_who::list("end of the order");
	#[repr(C)]
	struct Entry {
		data: *mut c_void,
		size: u32,
		overhead: u8,
		region: u8,
		flags: u16,
		rest: [u64; 3],
	}
	#[link(name = "kernel32")]
	unsafe extern "system" {
		fn GetProcessHeap() -> *mut c_void;
		fn HeapLock(h: *mut c_void) -> i32;
		fn HeapUnlock(h: *mut c_void) -> i32;
		fn HeapWalk(h: *mut c_void, e: *mut Entry) -> i32;
	}
	let t = std::time::Instant::now();
	// A fixed table: nothing may be taken from a heap that is being walked.
	const N: usize = 4096;
	let mut table = vec![(0u32, 0u32, 0u64); N];
	let mut lost = 0u64;
	// SAFETY: the heap of this process, locked while it is walked; `Entry` is PROCESS_HEAP_ENTRY; the table is not grown inside.
	unsafe {
		// Ours only, see `tidy_ram`.
		for heap in [GetProcessHeap()] {
			if HeapLock(heap) == 0 { continue; }
			let mut e: Entry = std::mem::zeroed();
			while HeapWalk(heap, &mut e) != 0 {
				if e.flags & 4 == 0 { continue; }
				// Up to 32 KB by the power of two, above by the exact size.
				let class = if e.size <= 32 << 10 { e.size.max(16).next_power_of_two() } else { e.size };
				let mut at = (class.wrapping_mul(0x9e37_79b1) >> 20) as usize % N;
				let mut left = N;
				while left > 0 && table[at].0 != class && table[at].0 != 0 {
					at = (at + 1) % N;
					left -= 1;
				}
				if left == 0 { lost += e.size as u64; continue; }
				table[at] = (class, table[at].1 + 1, table[at].2 + e.size as u64);
			}
			HeapUnlock(heap);
		}
	}
	table.retain(|x| x.0 != 0);
	table.sort_by_key(|x| std::cmp::Reverse(x.2));
	let all: u64 = table.iter().map(|x| x.2).sum::<u64>() + lost;
	eprintln!("heap: {} MB in use, {} MB in sizes beyond the table, {} ms", all >> 20, lost >> 20, t.elapsed().as_millis());
	for x in table.iter().filter(|x| x.2 >= 256 << 10) {
		eprintln!("heap: size {} x {} = {} KB", x.0, x.1, x.2 >> 10);
	}
}
#[cfg(not(windows))]
pub fn heap_note() {}
