//! [PC] Death at the first start, read from the record of the second one.
//! With the segment heap (our manifest asks for it) Windows gives a thread that waits for others in the heap a table of its own. When the thread
//! ends, `LdrShutdownThread` gives that table back, but leaves the thread's pointer to it, and then takes the lock of the process block (PEB). The
//! FIRST wait on that lock in the whole run asks the heap for a 48 byte note about the lock, through the table given back: the heap breaks.
//! It needs a thread that ends while another one holds the lock: the shader threads, which end while the driver makes and drops heaps.
//!
//! The cure: that first wait takes place here, at the start of the program, on a thread that goes on living. The note then stands for the rest of the
//! run, so no thread that ends asks for one, neither ours nor the driver's. `RAC_EXIT_LOCK=0` leaves it out (for the comparison).

/// The first line of `main`, before any thread.
#[cfg(windows)]
pub fn prepare() {
	if std::env::var("RAC_EXIT_LOCK").is_ok_and(|v| v == "0") {
		return;
	}
	let t = std::time::Instant::now();
	let note = match win::first_wait() {
		Some(true) => "ready",
		Some(false) => "NOT ready",
		None => return,
	};
	eprintln!("start: Windows' lock for ending threads is {note}, {} us", t.elapsed().as_micros());
}
#[cfg(not(windows))]
pub fn prepare() {}

#[cfg(windows)]
mod win {
	use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering::*};
	use std::time::{Duration, Instant};

	#[link(name = "ntdll")]
	unsafe extern "system" {
		fn RtlAcquirePebLock();
		fn RtlReleasePebLock();
		fn RtlGetCurrentPeb() -> *const u8;
	}

	/// The lock's pointer to its note: the first word of `PEB.FastPebLock` (x64: at 0x38); -1 = no note yet.
	#[cfg(target_arch = "x86_64")]
	fn note() -> Option<&'static AtomicIsize> {
		// SAFETY: the process block and its lock live as long as the process; both words are aligned.
		unsafe { (*RtlGetCurrentPeb().add(0x38).cast::<*const AtomicIsize>()).as_ref() }
	}
	#[cfg(not(target_arch = "x86_64"))]
	fn note() -> Option<&'static AtomicIsize> {
		None
	}

	/// One thread waits for the lock while this one holds it, until the note is there (at most 50 ms). None = nothing to do.
	pub fn first_wait() -> Option<bool> {
		let note = note()?;
		if note.load(Acquire) != -1 {
			return None;
		}
		// 0 = the thread is not there yet, 1 = it is, 2 = the lock is held
		static STEP: AtomicU32 = AtomicU32::new(0);
		let waiter = std::thread::Builder::new().name("exit-lock".into()).spawn(|| {
			STEP.store(1, Release);
			while STEP.load(Acquire) != 2 {
				std::thread::yield_now();
			}
			// SAFETY: taken and given back by the same thread.
			unsafe {
				RtlAcquirePebLock();
				RtlReleasePebLock();
			}
		});
		let Ok(waiter) = waiter else { return Some(false) };
		while STEP.load(Acquire) != 1 {
			std::thread::yield_now();
		}
		// SAFETY: held only while the other thread runs into it; nothing in between takes memory or another lock.
		unsafe { RtlAcquirePebLock() };
		let t = Instant::now();
		STEP.store(2, Release);
		while note.load(Acquire) == -1 && t.elapsed() < Duration::from_millis(50) {
			std::thread::yield_now();
		}
		// SAFETY: taken above, by this thread.
		unsafe { RtlReleasePebLock() };
		let _ = waiter.join();
		Some(note.load(Acquire) != -1)
	}
}
