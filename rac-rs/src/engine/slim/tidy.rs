//! Puts the files of an installed game into their smaller form (slim.rs), one after the other: the new file is on the drive under its
//! name before the old one goes, so a stop or a power cut at any moment leaves every file readable in one of the two forms.
use super::{END, LARGEST, encode, small, test};
use std::collections::BTreeMap;
use std::io::{Error, ErrorKind, Read, Result, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::time::SystemTime;

/// Every reader of these goes through slim.rs. Texts stay as they are.
const KINDS: [&str; 8] = ["bin", "dds", "rt", "p5s", "mesh", "rskin", "lod", "hull"];
const LEAST: u64 = 4096;

pub struct Sum { pub files: usize, pub before: u64, pub after: u64, pub failed: Vec<(PathBuf, String)> }

/// The files below `d` that would be packed, each with its size and what makes it the same file under another name.
fn found(d: &Path, out: &mut Vec<(PathBuf, u64)>) {
	for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
		let (p, Ok(t)) = (e.path(), e.file_type()) else { continue };
		if t.is_dir() { found(&p, out); continue }
		let Ok(m) = e.metadata() else { continue };
		let ours = p.extension().and_then(|x| x.to_str()).is_some_and(|x| KINDS.contains(&x));
		if !t.is_file() { continue }
		// a half written one of a run that was stopped
		if p.to_string_lossy().ends_with(&format!(".{END}.new")) { let _ = std::fs::remove_file(&p); continue }
		if ours && (LEAST..=LARGEST).contains(&m.len()) { out.push((p, m.len())) }
	}
}

#[cfg(windows)]
fn identity(f: &std::fs::File) -> Option<(u64, u64)> {
	use std::os::windows::io::AsRawHandle;
	#[link(name = "kernel32")]
	unsafe extern "system" { fn GetFileInformationByHandle(file: *mut std::ffi::c_void, info: *mut [u32; 13]) -> i32; }
	let mut i = [0u32; 13]; // attributes, three times, volume (7), size, names, index (11, 12)
	// SAFETY: BY_HANDLE_FILE_INFORMATION is thirteen 32 bit words.
	(unsafe { GetFileInformationByHandle(f.as_raw_handle().cast(), &mut i) } != 0).then_some((u64::from(i[7]), u64::from(i[11]) << 32 | u64::from(i[12])))
}
#[cfg(unix)]
fn identity(f: &std::fs::File) -> Option<(u64, u64)> { use std::os::unix::fs::MetadataExt; f.metadata().ok().map(|m| (m.dev(), m.ino())) }

/// What must stay free on the drive while there is still something smaller to pack, and at the very end.
const FREE: u64 = 200 << 20;
const LAST: u64 = 16 << 20;

/// Free bytes on the drive of `p`; unknown = as much as you like.
fn room(p: &Path) -> u64 {
	if let Some(r) = &test::set().room { return r.load(Relaxed).max(0) as u64 }
	#[cfg(windows)]
	{
		use std::os::windows::ffi::OsStrExt;
		#[link(name = "kernel32")]
		unsafe extern "system" { fn GetDiskFreeSpaceExW(dir: *const u16, mine: *mut u64, all: *mut u64, free: *mut u64) -> i32; }
		let d: Vec<u16> = p.parent().unwrap_or(p).as_os_str().encode_wide().chain([0]).collect();
		let mut n = 0u64;
		// SAFETY: a path that ends with 0 and one u64 to write; the other two may be null.
		if unsafe { GetDiskFreeSpaceExW(d.as_ptr(), &mut n, std::ptr::null_mut(), std::ptr::null_mut()) } != 0 { return n }
	}
	let _ = p;
	u64::MAX
}
/// Somebody wants the files now; nothing half made is left.
fn halted() -> Error { Error::new(ErrorKind::Interrupted, "asked to stop") }
fn full() -> Error { Error::new(ErrorKind::StorageFull, "not enough room on the drive to write the smaller form beside it") }

/// Somebody else (a virus scanner, the game) has the file open for a moment: up to 1.3 s of patience.
fn again<T>(mut f: impl FnMut() -> Result<T>) -> Result<T> {
	for wait in [10, 40, 100, 250, 400, 500] {
		match f() {
			Err(e) if e.kind() == ErrorKind::PermissionDenied || matches!(e.raw_os_error(), Some(32 | 33 | 303)) => std::thread::sleep(std::time::Duration::from_millis(wait)),
			r => return r,
		}
	}
	f()
}
/// Also a file that is marked read only.
#[allow(clippy::permissions_set_readonly_false)]
fn remove(p: &Path) -> Result<()> { remove_if(p, || Ok(())) }
/// `look` is asked right before every try: up to 1.3 s lie between the first and the last.
#[allow(clippy::permissions_set_readonly_false)]
fn remove_if(p: &Path, look: impl Fn() -> Result<()>) -> Result<()> {
	look()?;
	let old = std::fs::metadata(p)?.permissions();
	if old.readonly() { let mut now = old.clone(); now.set_readonly(false); let _ = std::fs::set_permissions(p, now); }
	let r = again(|| { look()?; std::fs::remove_file(p) });
	if r.is_err() && old.readonly() { let _ = std::fs::set_permissions(p, old); }
	r
}
/// Puts a finished file under its name.
fn place(new: &Path, to: &Path) -> Result<()> {
	if std::fs::metadata(to).is_ok_and(|m| m.permissions().readonly()) { remove(to)? }
	again(|| std::fs::rename(new, to))
}
fn half(p: &Path) -> PathBuf { PathBuf::from(format!("{}.new", small(p).display())) }

/// Size, time and identity: is `p` still the file that was packed?
type Mark = (u64, Option<SystemTime>, Option<(u64, u64)>);
fn mark(p: &Path) -> Result<Mark> { again(|| glance(p)) }
fn glance(p: &Path) -> Result<Mark> {
	let f = std::fs::File::open(p)?;
	let m = f.metadata()?;
	Ok((m.len(), m.modified().ok(), identity(&f)))
}

/// Writes the smaller form beside `p`. Gives its size, or `size` when it is not worth it.
fn one(p: &Path, size: u64, threads: usize, last: bool, stop: &(dyn Fn() -> bool + Sync)) -> Result<(u64, Mark)> {
	if room(p) < if last { LAST + size / 20 } else { FREE + size / 2 } { return Err(full()) }
	let was = mark(p)?;
	if was.0 != size { return Err(Error::other("somebody else is writing it")) }
	let files: Vec<Mutex<Option<std::fs::File>>> = (0..threads + 1).map(|_| Mutex::default()).collect();
	let get = |at: usize, n: usize| {
		// between two pieces of a megabyte
		if stop() { return None }
		// a handle of its own for every thread at work
		let mut slot = files.iter().find_map(|f| f.try_lock().ok())?;
		if slot.is_none() { *slot = Some(std::fs::File::open(p).ok()?) }
		let f = slot.as_mut()?;
		f.seek(SeekFrom::Start(at as u64)).ok()?;
		let mut v = vec![0; n];
		f.read_exact(&mut v).ok()?;
		Some(v)
	};
	let name = p.file_name().unwrap_or_default().to_string_lossy();
	let Some(d) = encode(&name, size as usize, threads, &get) else { return Err(if stop() { halted() } else { Error::other("could not be read or did not come back the same") }) };
	drop(files);
	if d.len() as u64 > size / 100 * 97 { return Ok((size, was)) }
	if room(p) < d.len() as u64 + LAST { return Err(full()) }
	let new = half(p);
	let to = new.clone();
	let write = move || {
		let mut o = again(|| std::fs::File::create(&to))?;
		if !test::room(d.len() as i64) { o.write_all(&d[..d.len() / 2])?; return Err(full()) }
		for part in d.chunks(8 << 20) { if stop() { return Err(halted()) } o.write_all(part)? }
		if let Some(t) = was.1 { o.set_modified(t)? }
		// every byte is on the drive before the file gets its name, and has its name before the old one goes
		o.sync_all()?;
		drop(o);
		// every piece was unpacked and compared with the old file (encode); now the game's own reader over what is on the drive
		let n = d.len() as u64;
		drop(d);
		if stop() { return Err(halted()) }
		again(|| super::whole(&to)).map_err(|e| Error::new(e.kind(), format!("the packed file could not be read back: {e}")))?;
		place(&to, &small(p)).map(|()| n)
	};
	let n = write().inspect_err(|_| { let _ = again(|| std::fs::remove_file(&new)); })?;
	Ok((n, was))
}

/// The other names of the file `first`: the smaller form gets them too.
fn link(first: &Path, p: &Path) -> Result<()> {
	let (new, from) = (half(p), small(first));
	let _ = std::fs::remove_file(&new);
	let put = again(|| std::fs::hard_link(&from, &new)).or_else(|_| {
		if room(p) < std::fs::metadata(&from)?.len() + LAST { return Err(full()) }
		std::fs::copy(&from, &new)?;
		std::fs::OpenOptions::new().write(true).open(&new)?.sync_all()?;
		super::whole(&new)
	});
	put.and_then(|()| place(&new, &small(p))).inspect_err(|_| { let _ = again(|| std::fs::remove_file(&new)); })
}

/// `threads` = how many at most; `stop` is asked before every file and every piece of one; `say` gets (bytes done, bytes in all).
pub fn tidy(dirs: &[PathBuf], threads: usize, stop: &(dyn Fn() -> bool + Sync), say: &(dyn Fn(u64, u64) + Sync)) -> Sum {
	let mut list = Vec::new();
	dirs.iter().for_each(|d| found(d, &mut list));
	// several names of one file are packed once
	let mut same: BTreeMap<(u64, u64), Vec<(PathBuf, u64)>> = BTreeMap::new();
	// opening a new file takes milliseconds where a virus scanner looks at it first, so many at once
	let ids: Vec<Mutex<(u64, u64)>> = (0..list.len()).map(|n| Mutex::new((u64::MAX, n as u64))).collect();
	super::team(list.len(), 2 * threads, |n| {
		if stop() { return }
		if let Some(id) = std::fs::File::open(&list[n].0).ok().and_then(|f| identity(&f)) { *ids[n].lock().unwrap() = id }
	});
	for (x, id) in list.into_iter().zip(ids) {
		if stop() { break }
		same.entry(id.into_inner().unwrap()).or_default().push(x);
	}
	let mut jobs: Vec<Vec<(PathBuf, u64)>> = same.into_values().collect();
	jobs.sort_by_key(|j| std::cmp::Reverse(j[0].1));
	let all: u64 = jobs.iter().map(|j| j[0].1).sum();
	let (done, after, files) = (AtomicU64::new(0), AtomicU64::new(0), AtomicUsize::new(0));
	let failed = Mutex::new(Vec::new());
	// no room for them yet; packed already, but somebody had the old one open
	let (later, held) = (Mutex::new(Vec::new()), Mutex::new(Vec::new()));
	let away = |p: &Path, was: &Mark| {
		let other = std::cell::Cell::new(false);
		let r = remove_if(p, || { if glance(p)? == *was { return Ok(()) } other.set(true); Err(Error::other("changed while it was packed")) });
		// put there by somebody else meanwhile: it is newer than what was packed and wins
		if other.get() { let _ = remove(&small(p)); }
		r.inspect(|()| { test::room(-(was.0 as i64)); })
	};
	let work = |n: usize, threads: usize, last: bool| {
		if stop() { return }
		let j = &jobs[n];
		let (first, size) = &j[0];
		match one(first, *size, threads, last, stop) {
			Ok((n, was)) if n < *size => {
				for (p, _) in j[1..].iter().chain(&j[..1]) {
					if p != first {
						if !mark(p).is_ok_and(|m| m == was) { failed.lock().unwrap().push((p.clone(), "changed while it was packed".into())); continue }
						if let Err(e) = link(first, p) { failed.lock().unwrap().push((p.clone(), e.to_string())); continue }
					}
					if let Err(e) = away(p, &was) { if small(p).is_file() { held.lock().unwrap().push((p.clone(), was)) } else { failed.lock().unwrap().push((p.clone(), e.to_string())) } }
				}
				after.fetch_add(n, Relaxed);
				files.fetch_add(j.len(), Relaxed);
			}
			Ok((n, _)) => { after.fetch_add(n, Relaxed); }
			Err(e) if e.kind() == ErrorKind::Interrupted => return,
			Err(e) if !last && e.kind() == ErrorKind::StorageFull => { later.lock().unwrap().push(n); return }
			Err(e) => { after.fetch_add(*size, Relaxed); failed.lock().unwrap().push((first.clone(), e.to_string())) }
		}
		say(done.fetch_add(*size, Relaxed) + size, all);
	};
	// the large ones a few at a time with several threads on the pieces of each (one alone leaves the others waiting while it is written and read back), the small ones side by side
	let split = jobs.partition_point(|j| j[0].1 > 32 << 20);
	let next = AtomicUsize::new(0);
	// a file is read back whole: what is open at the same time stays below 1.5 GB, a larger one waits until it is alone
	const MOST: u64 = 3 << 29;
	let (used, less) = (Mutex::new(0u64), Condvar::new());
	struct Back<'a>(u64, &'a Mutex<u64>, &'a Condvar);
	impl Drop for Back<'_> { fn drop(&mut self) { *self.1.lock().unwrap() -= self.0; self.2.notify_all() } }
	std::thread::scope(|s| for _ in 0..threads.div_ceil(3) { s.spawn(|| loop {
		let n = next.fetch_add(1, Relaxed);
		if n >= split { break }
		let size = jobs[n][0].1;
		{ let mut u = less.wait_while(used.lock().unwrap(), |u| *u > 0 && *u + size > MOST).unwrap(); *u += size; }
		let _back = Back(size, &used, &less);
		work(n, threads.div_ceil(2), false);
	}); });
	let next = AtomicUsize::new(split);
	std::thread::scope(|s| for _ in 0..threads { s.spawn(|| loop { let n = next.fetch_add(1, Relaxed); if n >= jobs.len() { break } work(n, 1, false) }); });
	// a nearly full drive: every packed file makes room, so the smallest first
	let mut rest = std::mem::take(&mut *later.lock().unwrap());
	rest.sort_by_key(|&n| jobs[n][0].1);
	rest.into_iter().for_each(|n| work(n, threads, true));
	for (p, was) in std::mem::take(&mut *held.lock().unwrap()) {
		// both forms are there and good: the plain one is used, the next run tries again
		if let Err(e) = away(&p, &was) { failed.lock().unwrap().push((p, format!("packed, but the old file is still in use: {e}"))) }
	}
	Sum { files: files.into_inner(), before: done.into_inner(), after: after.into_inner(), failed: failed.into_inner().unwrap() }
}
