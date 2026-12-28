//! [PC] The drive with the disc image stays awake while a game runs. Some drives sleep after 5 to 10 s without work and need more than a second for
//! the next read. The console's reads are answered
//! at once, on the game's own thread, so the whole world stood still for that time. A thread of its own reads 4 KB every 3 s, past the cache of the
//! system and each time from another place. RAC_TUNE=disc_awake=0: off.
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const EVERY: Duration = Duration::from_secs(3);
const PAGE: usize = 4096;

/// The thread ends when this is dropped.
pub struct Awake(Arc<AtomicBool>, Option<std::thread::Thread>);
impl Drop for Awake {
	fn drop(&mut self) {
		self.0.store(true, Ordering::Release);
		if let Some(t) = &self.1 {
			t.unpark();
		}
	}
}

/// The place of read `n` in a file of `len` bytes: far from the one before, a multiple of a page.
fn place(n: u64, len: u64) -> u64 {
	let pages = (len / PAGE as u64).max(1);
	n.wrapping_mul(0x9e37_79b9_7f4a_7c15) % pages * PAGE as u64
}

pub fn start(image: &Path) -> Awake {
	let over = Arc::new(AtomicBool::new(false));
	if crate::devtune::f32("disc_awake", 1.) < 0.5 {
		return Awake(over, None);
	}
	let (image, end) = (image.to_path_buf(), over.clone());
	let job = std::thread::Builder::new().name("disc-awake".into()).spawn(move || {
		let Some((file, len)) = open(&image) else { return };
		let mut n = 0;
		while !end.load(Ordering::Acquire) {
			n += 1;
			read(&file, place(n, len));
			std::thread::park_timeout(EVERY);
		}
	});
	Awake(over, job.ok().map(|j| j.thread().clone()))
}

fn open(p: &Path) -> Option<(std::fs::File, u64)> {
	let mut o = std::fs::OpenOptions::new();
	o.read(true);
	#[cfg(windows)]
	std::os::windows::fs::OpenOptionsExt::custom_flags(&mut o, 0x2000_0000); // FILE_FLAG_NO_BUFFERING: whole pages at whole pages only
	let f = o.open(p).ok()?;
	let len = f.metadata().ok()?.len();
	(len >= PAGE as u64).then_some((f, len))
}

fn read(mut f: &std::fs::File, at: u64) {
	use std::io::{Read, Seek, SeekFrom};
	// Room for a page that begins at a multiple of its size.
	let mut b = vec![0u8; 2 * PAGE];
	let from = b.as_ptr().align_offset(PAGE);
	if from <= PAGE && f.seek(SeekFrom::Start(at)).is_ok() {
		let _ = f.read(&mut b[from..from + PAGE]);
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn every_place_is_a_whole_page_inside_the_file() {
		let len = 4_464_115_712;
		for n in 1..2000 {
			let p = place(n, len);
			assert!(p % PAGE as u64 == 0 && p + PAGE as u64 <= len);
		}
		assert_eq!(place(7, 100), 0);
	}
}
