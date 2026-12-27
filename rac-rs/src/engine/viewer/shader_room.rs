//! AMD's Windows driver needs gigabytes of main memory while it builds ONE of the large shaders with rays, also after few_rays.rs, and gives
//! them back afterwards: 2 to 3.5 GB each (measured, driver 25.10). The start builds them on many threads: 55 GB asked for on this PC. So on
//! AMD only as many of them are built at a time as the free memory holds, at least one. The render thread never waits here.
//! AMD's newer compiler (driver text with "LLPC") takes half a GB for the same ones: there it is a matter of many threads only.
use std::collections::HashSet;
use std::sync::{Condvar, Mutex, OnceLock};

/// What stays free for the game and Windows (GB), and the most one of them takes, by the driver's compiler.
const KEEP: f64 = 4.;
static ONE: OnceLock<f64> = OnceLock::new();

static LARGE: Mutex<Option<HashSet<wgpu::ShaderModule>>> = Mutex::new(None);
static BUILT: Mutex<usize> = Mutex::new(0);
static DONE: Condvar = Condvar::new();

/// This card's driver is AMD's own of Windows.
pub(super) fn amd(d: &wgpu::Device) -> bool { cfg!(windows) && d.adapter_info().vendor == 0x1002 }

/// The text of a large shader with rays: its pipelines wait for room (`note`).
pub(super) fn large(d: &wgpu::Device, text: &str) -> bool {
	let large = text.len() > 100_000 && text.contains("rayQueryInitialize(");
	if large { ONE.get_or_init(|| if d.adapter_info().driver_info.contains("LLPC") { 0.8 } else { 4. }); }
	large
}
pub(super) fn note(m: &wgpu::ShaderModule) {
	LARGE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default().insert(m.clone());
}

/// How many at a time: RAC_TUNE=shader_room=N, else after the memory that is free at the first one.
fn places() -> usize {
	static N: OnceLock<usize> = OnceLock::new();
	*N.get_or_init(|| {
		let free = free();
		let n = match crate::devtune::f32("shader_room", 0.) { n if n >= 1. => n as usize, _ => ((free - KEEP) / ONE.get().unwrap_or(&4.)).max(1.) as usize };
		eprintln!("large shaders: {free:.1} GB free, {n} at a time on this driver");
		n
	})
}

/// Free main memory in GB.
#[cfg(windows)]
fn free() -> f64 {
	#[link(name = "kernel32")]
	unsafe extern "system" { fn GlobalMemoryStatusEx(m: *mut [u64; 8]) -> i32; }
	let mut m = [64u64, 0, 0, 0, 0, 0, 0, 0]; // MEMORYSTATUSEX: its length and the load, all, free, ..
	// SAFETY: 64 bytes, aligned, the length set.
	unsafe { GlobalMemoryStatusEx(&mut m) };
	m[2] as f64 / (1u64 << 30) as f64
}
#[cfg(not(windows))]
fn free() -> f64 { f64::MAX }

/// Held while the driver builds a pipeline of `m`.
pub(super) struct Room;
pub(super) fn wait(m: &wgpu::ShaderModule) -> Option<Room> {
	if !LARGE.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|l| l.contains(m)) || std::thread::current().name() == Some("studio-render") { return None; }
	let n = places();
	let mut b = DONE.wait_while(BUILT.lock().unwrap_or_else(|e| e.into_inner()), |b| *b >= n).unwrap_or_else(|e| e.into_inner());
	*b += 1;
	Some(Room)
}
impl Drop for Room {
	fn drop(&mut self) {
		*BUILT.lock().unwrap_or_else(|e| e.into_inner()) -= 1;
		DONE.notify_one();
	}
}
