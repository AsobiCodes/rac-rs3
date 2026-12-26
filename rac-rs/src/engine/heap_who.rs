//! Find-out (`RAC_HEAP_WHO=1` at the start of the program): who holds the main memory? Every large piece and a sample of the small ones is kept
//! with the way it was asked for; `list` prints them by that way, as places in the program (offsets, read with the linker's map). Off: one look
//! at a flag per piece.
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering::*};

pub struct Heap;
#[global_allocator]
static HEAP: Heap = Heap;
static ON: AtomicBool = AtomicBool::new(false);
static BUSY: AtomicBool = AtomicBool::new(false);
static TABLE: AtomicPtr<Piece> = AtomicPtr::new(std::ptr::null_mut());
const SLOTS: usize = 1 << 20;
const WAY: usize = 14;

#[repr(C)]
#[derive(Clone, Copy)]
struct Piece {
	at: usize,
	size: usize,
	way: [u32; WAY],
}

/// So many pieces one of the kept ones stands for; 0 = this one is not kept. By its address, so that giving it back finds the same answer.
fn weight(p: usize, size: usize) -> usize {
	let every = if size >= 64 << 10 { 1 } else if size >= 4 << 10 { 8 } else { 64 };
	if (p >> 4).wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 40 & (every - 1) == 0 { every } else { 0 }
}
struct Turn;
impl Turn {
	fn take() -> Turn {
		while BUSY.swap(true, Acquire) { std::hint::spin_loop(); }
		Turn
	}
}
impl Drop for Turn {
	fn drop(&mut self) { BUSY.store(false, Release); }
}
fn first_slot(p: usize) -> usize { (p >> 4).wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 44 }

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
	fn RtlCaptureStackBackTrace(skip: u32, n: u32, out: *mut usize, hash: *mut u32) -> u16;
	fn GetModuleHandleW(name: *const u16) -> usize;
}

#[cold]
fn kept(p: usize, size: usize) {
	let table = TABLE.load(Acquire);
	if p == 0 || table.is_null() || weight(p, size) == 0 { return; }
	let mut way = [0u32; WAY];
	#[cfg(windows)]
	{
		let mut raw = [0usize; WAY];
		// SAFETY: room for WAY addresses; the call takes nothing from the heap.
		let base = unsafe {
			RtlCaptureStackBackTrace(2, WAY as u32, raw.as_mut_ptr(), std::ptr::null_mut());
			GetModuleHandleW(std::ptr::null())
		};
		// Places outside the program (drivers, system) become 1.
		for (w, r) in way.iter_mut().zip(raw) { *w = if r == 0 { 0 } else { r.checked_sub(base).filter(|v| *v < 1 << 30).map_or(1, |v| v as u32) }; }
	}
	let _t = Turn::take();
	let mut i = first_slot(p);
	for _ in 0..4096 {
		// SAFETY: `i` < SLOTS, the table has SLOTS rows and is only touched under the turn.
		let s = unsafe { &mut *table.add(i) };
		if s.at <= 1 {
			*s = Piece { at: p, size, way };
			return;
		}
		i = (i + 1) % SLOTS;
	}
}
#[cold]
fn gone(p: usize, size: usize) {
	let table = TABLE.load(Acquire);
	if table.is_null() || weight(p, size) == 0 { return; }
	let _t = Turn::take();
	let mut i = first_slot(p);
	for _ in 0..4096 {
		// SAFETY: as in `kept`.
		let s = unsafe { &mut *table.add(i) };
		if s.at == p { s.at = 1; return; }
		if s.at == 0 { return; }
		i = (i + 1) % SLOTS;
	}
}

// SAFETY: every call goes on to the system's allocator unchanged; the notes take nothing from the heap.
unsafe impl GlobalAlloc for Heap {
	unsafe fn alloc(&self, l: Layout) -> *mut u8 {
		let p = unsafe { System.alloc(l) };
		if ON.load(Relaxed) { kept(p as usize, l.size()); }
		p
	}
	unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
		let p = unsafe { System.alloc_zeroed(l) };
		if ON.load(Relaxed) { kept(p as usize, l.size()); }
		p
	}
	unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
		if ON.load(Relaxed) { gone(p as usize, l.size()); }
		unsafe { System.dealloc(p, l) }
	}
	unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
		if ON.load(Relaxed) { gone(p as usize, l.size()); }
		let q = unsafe { System.realloc(p, l, n) };
		if ON.load(Relaxed) { if q.is_null() { kept(p as usize, l.size()) } else { kept(q as usize, n) } }
		q
	}
}

/// First thing of the program.
pub fn start() {
	if std::env::var("RAC_HEAP_WHO").is_ok_and(|v| v == "1") {
		// SAFETY: plain numbers, zero = free; it lives as long as the program.
		TABLE.store(unsafe { System.alloc_zeroed(Layout::array::<Piece>(SLOTS).expect("table")) }.cast(), Release);
		ON.store(true, Release);
	}
}

/// What is held now, by the way it was asked for.
pub fn list(when: &str) {
	let table = TABLE.load(Acquire);
	if table.is_null() { return; }
	let mut all: Vec<Piece> = Vec::with_capacity(SLOTS);
	{
		let _t = Turn::take();
		// SAFETY: as in `kept`; `all` has room for every row, so nothing is asked for under the turn.
		all.extend((0..SLOTS).map(|i| unsafe { *table.add(i) }).filter(|s| s.at > 1));
	}
	let mut by = std::collections::HashMap::<[u32; WAY], (usize, usize)>::new();
	for s in &all {
		let (w, e) = (weight(s.at, s.size), by.entry(s.way).or_default());
		e.0 += s.size * w;
		e.1 += w;
	}
	let mut l: Vec<_> = by.into_iter().collect();
	l.sort_by_key(|x| std::cmp::Reverse(x.1.0));
	eprintln!("heapwho: {when}: {} MB in {} ways, {} pieces kept", l.iter().map(|x| x.1.0).sum::<usize>() >> 20, l.len(), all.len());
	for (way, (size, n)) in l.iter().take(120).filter(|x| x.1.0 >= 1 << 20) {
		eprintln!("heapwho: {} KB x {n}: {}", size >> 10, way.iter().take_while(|w| **w != 0).map(|w| format!("{w:x}")).collect::<Vec<_>>().join(" "));
	}
}
