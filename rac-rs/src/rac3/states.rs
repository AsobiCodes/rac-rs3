//! Quick save (F5) and quick load (F9) for rac3-play: R&C2's design (rac2/states.rs) in one file per player.
//!
//! F5 copies the machine at the end of the current field (`Machine::snapshot_state`: RAM, scratchpad, VU0, hw regs, IOP RAM, CPU
//! regs, dyn.bin = cold kernel, field timer, sound driver model, RPC binds, card server, GS / VIF / DMA regs) and asks the GS pipe for
//! its share (GS local memory + VU1 after that field, `ovl_snap.rs`); a thread writes the oracle's state dir and packs it into
//! `<player dir>/quick.r3s` (magic, disc serial, field, named blobs, FNV-1a 64 of all of it). F9 starts this exe again from that file
//! (as R&C2: the GS pipe takes its memory only at its start, so a load is a restart at the saved field boundary; the old process ends,
//! with it its sound voices, its movie and its native world). The child waits for the parent to exit (window, sound, card file),
//! unpacks the file into `<player dir>/quick_load.d` and resumes it (`Machine::load_resume`). A file of another game, disc or format
//! is refused with a log line. Test switches: RAC3_QSAVE_AT=N (save after field N), RAC3_QLOAD_AT=N (load after field N),
//! RAC3_STATE=file (start from that file).
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

/// File magic (format 1).
const MAGIC: &[u8; 8] = b"RAC3QS01";
/// The quick save in the player folder.
pub const FILE: &str = "quick.r3s";
/// The dir a load unpacks into / a save writes the oracle's files to before packing.
const LOAD_DIR: &str = "quick_load.d";
#[path = "quick_resume.rs"]
mod quick_resume;
const WORK_DIR: &str = "quick_save.work";
/// The F9 child waits for this process id to end.
pub(crate) const PARENT_ENV: &str = "RAC3_PARENT_PID";
/// Fields (about 6 s) a quick save waits for the memory card server (a card file open = the card on disk is incomplete).
const SAVE_WAIT_MAX: u32 = 300;
/// Longest F9 wait for a pending F5.
const PENDING_WAIT_MS: u64 = 7000;
/// Longest wait of the child for its parent.
const PARENT_WAIT_MS: u32 = 20_000;

/// The writer thread of the save in flight.
static WRITER: Mutex<Option<std::thread::JoinHandle<()>>> = Mutex::new(None);
/// An F5 the game thread has not turned into a writer yet (F9 waits on it).
static PENDING: AtomicBool = AtomicBool::new(false);
/// The disc image of this run (`start_dir`), for the disc check of F9.
static ISO: OnceLock<String> = OnceLock::new();

pub(crate) fn disc_path() -> Option<&'static str> {
	ISO.get().map(String::as_str).filter(|p| !p.is_empty())
}
/// [b16 Q2] The last quick save / load notice for the window title (host.rs) and when it was set.
static NOTICE: Mutex<Option<(String, Option<std::time::Instant>)>> = Mutex::new(None);
/// How long a notice stays in the title.
pub const NOTICE_SECS: f32 = 4.0;

/// [b16 Q2] Sets the title notice (and logs it).
pub fn set_notice(msg: impl Into<String>) {
	let msg = msg.into();
	eprintln!("rac3-play: notice: {msg}");
	if let Ok(mut n) = NOTICE.lock() {
		*n = Some((msg, None)); // [b18 F3, RV16 C n4] the 4 s start at the first read (the window shows it)
	}
}

/// [b16 Q2] The notice to show now (None after `NOTICE_SECS`).
pub fn notice() -> Option<String> {
	let mut n = NOTICE.lock().ok()?;
	let (m, t) = n.as_mut()?;
	let t = *t.get_or_insert_with(std::time::Instant::now);
	(t.elapsed().as_secs_f32() < NOTICE_SECS).then(|| m.clone())
}

/// [b16 Q2] The game a disc serial belongs to (PAL / USA of the three games), for the refusal notice.
pub fn game_of(serial: &str) -> Option<&'static str> {
	match serial {
		"SCES-50916" | "SCUS-97199" => Some("Ratchet & Clank"),
		"SCES-51607" | "SCUS-97268" => Some("Ratchet & Clank 2"),
		"SCES-52456" | "SCUS-97353" => Some("Ratchet & Clank 3"),
		_ => None,
	}
}

/// `<player dir>/quick.r3s`.
pub fn quick_file() -> PathBuf {
	rac_engine::pcopts::player_dir().join(FILE)
}

/// The save asked for after a lost picture (rescue.rs): 0 none, 1 as F5, 2 only into a numbered file of its own.
static RESCUE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
/// `apart`: `quick.r3s` stays as it is.
pub(crate) fn mark_rescue(apart: bool) {
	RESCUE.store(if apart { 2 } else { 1 }, Ordering::SeqCst);
	mark_pending();
}

/// The F5 key, before it sets `save_req`.
pub fn mark_pending() {
	PENDING.store(true, Ordering::SeqCst);
}

fn env_field(name: &str) -> Option<u64> {
	std::env::var(name).ok().and_then(|v| v.trim().parse().ok())
}

/// RAC3_QSAVE_AT=N: a quick save at the end of field N.
pub fn save_at() -> Option<u64> {
	static F: OnceLock<Option<u64>> = OnceLock::new();
	*F.get_or_init(|| env_field("RAC3_QSAVE_AT"))
}

/// RAC3_QLOAD_AT=N: a quick load (restart) after field N.
pub fn load_at() -> Option<u64> {
	static F: OnceLock<Option<u64>> = OnceLock::new();
	*F.get_or_init(|| env_field("RAC3_QLOAD_AT"))
}

// ---- file format ----

/// A quick save file read back.
#[derive(Debug, PartialEq)]
pub struct Unpacked {
	pub serial: String,
	pub field: u64,
	pub files: Vec<(String, Vec<u8>)>,
}

fn fnv(b: &[u8]) -> u64 {
	b.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, &x| (h ^ x as u64).wrapping_mul(0x0100_0000_01b3))
}

/// A blob name that stays inside the unpack dir (plain file name).
fn safe_name(n: &str) -> bool {
	!n.is_empty() && n.len() < 64 && n != "." && n != ".." && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-')
}

/// The bytes of a quick save file.
pub fn pack(serial: &str, field: u64, files: &[(String, Vec<u8>)]) -> Vec<u8> {
	let mut b = Vec::with_capacity(files.iter().map(|f| f.1.len() + 80).sum::<usize>() + 64);
	b.extend_from_slice(MAGIC);
	b.push(serial.len() as u8);
	b.extend_from_slice(serial.as_bytes());
	b.extend_from_slice(&field.to_le_bytes());
	b.extend_from_slice(&(files.len() as u32).to_le_bytes());
	for (n, d) in files {
		b.push(n.len() as u8);
		b.extend_from_slice(n.as_bytes());
		b.extend_from_slice(&(d.len() as u64).to_le_bytes());
		b.extend_from_slice(d);
	}
	let h = fnv(&b);
	b.extend_from_slice(&h.to_le_bytes());
	b
}

/// Reads `n` bytes at `*at`.
fn take<'a>(b: &'a [u8], at: &mut usize, n: usize) -> Result<&'a [u8], String> {
	let end = at.checked_add(n).filter(|&e| e <= b.len()).ok_or("truncated")?;
	let s = &b[*at..end];
	*at = end;
	Ok(s)
}

/// Parses a quick save file: Err for another program's file, another format, a damaged or truncated file (never a panic).
pub fn unpack(b: &[u8]) -> Result<Unpacked, String> {
	if b.len() < 8 || &b[..8] != MAGIC {
		return Err(if b.len() >= 4 && &b[..4] == b"RAC3" { "a quick save of another format version".into() } else { "not an R&C3 quick save".into() });
	}
	if b.len() < 8 + 1 + 8 + 4 + 8 {
		return Err("truncated".into());
	}
	let n = b.len();
	if fnv(&b[..n - 8]) != u64::from_le_bytes(b[n - 8..].try_into().unwrap()) {
		return Err("checksum mismatch (truncated or damaged)".into());
	}
	let body = &b[..n - 8];
	let mut at = 8;
	let sl = take(body, &mut at, 1)?[0] as usize;
	let serial = String::from_utf8(take(body, &mut at, sl)?.to_vec()).map_err(|_| "bad disc serial")?;
	let field = u64::from_le_bytes(take(body, &mut at, 8)?.try_into().unwrap());
	let count = u32::from_le_bytes(take(body, &mut at, 4)?.try_into().unwrap()) as usize;
	if count > 64 {
		return Err(format!("{count} entries"));
	}
	let mut files = Vec::with_capacity(count);
	for _ in 0..count {
		let nl = take(body, &mut at, 1)?[0] as usize;
		let name = String::from_utf8(take(body, &mut at, nl)?.to_vec()).map_err(|_| "bad entry name")?;
		if !safe_name(&name) {
			return Err(format!("bad entry name {name:?}"));
		}
		let len = u64::from_le_bytes(take(body, &mut at, 8)?.try_into().unwrap());
		let d = take(body, &mut at, usize::try_from(len).map_err(|_| "entry too big")?)?;
		files.push((name, d.to_vec()));
	}
	if at != body.len() {
		return Err("bytes after the last entry".into());
	}
	Ok(Unpacked { serial, field, files })
}

/// The disc check: the file's serial must be the running disc's.
pub fn check_disc(u: &Unpacked, want: Option<&str>) -> Result<(), String> {
	match want {
		Some(w) if w == u.serial => Ok(()),
		Some(w) => Err(match game_of(&u.serial).filter(|g| game_of(w) != Some(*g)) {
			Some(g) => format!("a quick save of {g} (disc {}), this disc is {w}", u.serial),
			None => format!("saved on disc {}, this disc is {w}", u.serial),
		}),
		None => Err("the disc image is not a known disc".into()),
	}
}

/// The files `Machine::load_resume` and the GS pipe read from a state dir; the first one missing, if any.
fn missing(files: &[(String, Vec<u8>)]) -> Option<&'static str> {
	["eeMemory.bin", "Scratchpad.bin", "vu0Memory.bin", "vu0MicroMem.bin", "vu1Memory.bin", "vu1MicroMem.bin", "eeHwRegs.bin", "iopMemory.bin", "regs.bin", "dyn.bin", "GS.bin"]
		.into_iter()
		.find(|n| !files.iter().any(|f| f.0 == *n))
}

fn disc_serial(iso: &str) -> Option<&'static str> {
	ee_oracle::ver::detect(iso).map(|d| d.serial())
}

/// Reads and checks a quick save file against the disc image `iso`.
fn read_checked(path: &Path, iso: &str) -> Result<Unpacked, String> {
	let b = std::fs::read(path).map_err(|e| e.to_string())?;
	let u = unpack(&b)?;
	check_disc(&u, disc_serial(iso))?;
	if let Some(m) = missing(&u.files) {
		return Err(format!("{m} is missing"));
	}
	if quick_resume::saved(&u.files) {
		return Err("the game stalled before this save. Choose an earlier save".into());
	}
	Ok(u)
}

// ---- start from a file (RAC3_STATE, the F9 child) ----

/// RAC3_STATE=<file>: unpacks it into `<player dir>/quick_load.d` and returns that dir (None: cold boot; a refused file is logged).
/// Called once by lib.rs before the GS pipe starts (the pipe takes the GS memory from the dir).
pub fn start_dir(iso: &str) -> Option<String> {
	let _ = ISO.set(iso.to_string());
	let v = std::env::var("RAC3_STATE").ok().filter(|v| !v.trim().is_empty())?;
	let path = PathBuf::from(v.trim());
	let u = match read_checked(&path, iso) {
		Ok(u) => u,
		Err(e) => {
			eprintln!("rac3-play: quick load {}: refused: {e}; starting from the disc", path.display());
			set_notice(format!("Quick load refused: {e}"));
			return None;
		}
	};
	let dir = rac_engine::pcopts::player_dir().join(LOAD_DIR);
	let _ = std::fs::remove_dir_all(&dir);
	let w = std::fs::create_dir_all(&dir).map_err(|e| e.to_string()).and_then(|_| u.files.iter().try_for_each(|(n, d)| std::fs::write(dir.join(n), d).map_err(|e| format!("{n}: {e}"))));
	if let Err(e) = w {
		eprintln!("rac3-play: quick load {}: {e}; starting from the disc", path.display());
		return None;
	}
	eprintln!("rac3-play: quick load: {} (saved at field {}, ram hash {:016x})", path.display(), u.field, ram_hash(&u.files));
	Some(dir.to_string_lossy().into_owned())
}

fn ram_hash(files: &[(String, Vec<u8>)]) -> u64 {
	files.iter().find(|f| f.0 == "eeMemory.bin").map_or(0, |f| f.1.chunks_exact(8).fold(0xcbf29ce484222325u64, |h, c| (h ^ u64::from_le_bytes(c.try_into().unwrap())).wrapping_mul(0x100000001b3)))
}

// ---- save ----

/// Delays a quick save while a memory card file is open (R&C2's `SaveGate`); `poll` once per field end, true = save now.
#[derive(Default)]
pub struct SaveGate {
	pending: bool,
	waited: u32,
}

impl SaveGate {
	/// A save is asked for and waits for the memory card: the game has to go on until it is made.
	pub fn waiting(&self) -> bool {
		self.pending
	}

	pub fn poll(&mut self, request: bool, card_busy: bool, field: u64) -> bool {
		self.pending |= request;
		if !self.pending {
			return false;
		}
		PENDING.store(true, Ordering::SeqCst);
		if card_busy && self.waited < SAVE_WAIT_MAX {
			if self.waited == 0 {
				eprintln!("rac3-play: quick save waiting for the memory card (field {field})");
			}
			self.waited += 1;
			return false;
		}
		(self.pending, self.waited) = (false, 0);
		if card_busy {
			eprintln!("rac3-play: could not save: memory card busy (field {field})");
			set_notice("Quick save not made: the memory card is busy");
			PENDING.store(false, Ordering::SeqCst);
			return false;
		}
		true
	}
}

pub(crate) fn interactive_load_ready() -> bool {
    if crate::shared::review_waits() && (PENDING.load(Ordering::SeqCst) || saving()) {
        set_notice("Quick save in progress. Press F9 again when it finishes.");
        return false;
    }
    true
}

/// An F5 waits for the end of a field.
pub(crate) fn pending() -> bool {
	PENDING.load(Ordering::SeqCst)
}

/// A quick save is being written (one only asked for does not count: after the game thread is over none begins any more).
pub(crate) fn saving() -> bool {
	WRITER.lock().is_ok_and(|w| w.as_ref().is_some_and(|h| !h.is_finished()))
}

/// Waits for the save in flight (F9 and the end of the run).
pub fn wait_for_save() {
	let h = WRITER.lock().ok().and_then(|mut w| w.take());
	if let Some(h) = h {
		let _ = h.join();
	}
}

/// Game thread, at the end of `field` before it goes to the GS pipe: copies the machine and asks the pipe for its share; a thread
/// writes `quick.r3s`. False when nothing was started.
pub fn save(m: &mut ee_oracle::Machine, field: u64, gs: &std::sync::Arc<rac_engine::gsfull::ovl_pipe::GsPipe>) -> bool {
	let r = save_inner(m, field, gs);
	PENDING.store(false, Ordering::SeqCst);
	r
}

fn save_inner(m: &mut ee_oracle::Machine, field: u64, gs: &std::sync::Arc<rac_engine::gsfull::ovl_pipe::GsPipe>) -> bool {
	let rescue = RESCUE.load(Ordering::SeqCst);
	if rescue != 0 && crate::mods_omni::at_title() {
		eprintln!("rac3-play: at the title: nothing to save");
		return false;
	}
	if saving() {
		eprintln!("rac3-play: quick save: still saving the last one");
		set_notice("Quick save: still saving the last one");
		return false;
	}
	if quick_resume::live(m) {
		eprintln!("rac3-play: quick save skipped, callback did not return");
		set_notice("Game stalled. Your previous quick save was kept.");
		return false;
	}
	if rescue == 1 && !crate::rescue::before_save() { return false; }
	// A mod whose data cannot be stored does not stop the save, but it gets a file of its own: `quick.r3s` with the mod's progress stays what F9 loads.
	// Loaded again it holds none, and the card's slots keep theirs (omni/slot_keep.rs).
	let (mods, bare) = match rac_engine::omni::quick::capture(&mut m.cpu) {
		Ok(data) => (data, false),
		Err(e) => {
			eprintln!("rac3-play: quick save without the mod data: {e}");
			(None, true)
		}
	};
	let img = m.snapshot_state();
	rac_engine::omni::quick::resume(&mut m.cpu);
	let img = match img {
		Ok(i) => i,
		Err(e) => {
			eprintln!("rac3-play: quick save failed: {e}");
			set_notice("Quick save failed");
			return false;
		}
	};
	let serial = ee_oracle::ver::disc().serial();
	gs.snap.request(field);
	let kept = crate::quick_keep::begin(); // [b22] the numbered copy + screenshot (quick_keep.rs)
	eprintln!("rac3-play: quick save queued (field {field}{})", kept.as_deref().map(|n| format!(", {n}")).unwrap_or_default());
	let gs = gs.clone();
	let h = std::thread::Builder::new().name("qsave".into()).spawn(move || {
		let player = rac_engine::pcopts::player_dir();
		let work = player.join(WORK_DIR);
		let bare = bare && with_mods(&player.join(FILE));
		let out = if rescue == 2 || bare { kept.as_deref().map(crate::quick_keep::own_file).ok_or("there is no folder for a file of its own".to_string()) } else { Ok(player.join(FILE)) };
		let r = out.and_then(|out| match gs.snap.take(std::time::Duration::from_secs(10)) {
			Some((vram, vu1)) => img.write(&work, &vram, Some(vu1)).and_then(|_| write_file(&work, serial, field, &out, mods)).map(|h| (h, out)),
			None => Err("the GS pipe did not hand over its state".into()),
		});
		let _ = std::fs::remove_dir_all(&work);
		match r {
			Ok((h, out)) => {
				eprintln!("rac3-play: quick save saved: field {field} -> {} (ram hash {h:016x})", out.display());
				crate::quick_keep::wrote(out);
				match kept.as_deref() {
					_ if rescue == 2 => {}
					_ if bare => {
						set_notice("Quick save kept beside the last one: the mod's progress could not be stored in it. F9 loads the one before");
						rac_engine::omni::slot_keep::tell(rac_engine::omni::slot_keep::Told::Bare);
					}
					Some(n) => {
						match crate::quick_keep::keep(&player.join(FILE), n) {
							Some(n) => set_notice(&format!("Quick save {} saved (F9 loads the newest)", n.trim_start_matches("quick_"))),
							None => set_notice("Quick save saved (F9 loads it), but not kept under a number: is the disk full?"),
						}
					}
					None => set_notice("Quick save saved (F9 loads it)"),
				}
			}
			Err(e) => {
				eprintln!("rac3-play: quick save failed: {e}");
				set_notice("Quick save failed");
			}
		}
	});
	if let (Ok(h), Ok(mut w)) = (h, WRITER.lock()) {
		*w = Some(h);
	}
	true
}

/// The quick save at `p` is whole and holds the mods' data.
fn with_mods(p: &Path) -> bool {
	std::fs::read(p).ok().and_then(|b| unpack(&b).ok()).is_some_and(|u| u.files.iter().any(|f| f.0 == rac_engine::omni::quick::ENTRY))
}

/// Packs the state dir `work` into `out` (via `out.part` + rename, so a half-written file never replaces a good one). Ok: RAM hash.
fn write_file(work: &Path, serial: &str, field: u64, out: &Path, mods: Option<Vec<u8>>) -> Result<u64, String> {
	let mut files = Vec::new();
	for e in std::fs::read_dir(work).map_err(|e| e.to_string())?.flatten() {
		let n = e.file_name().to_string_lossy().into_owned();
		if safe_name(&n) && e.path().is_file() {
			files.push((n, std::fs::read(e.path()).map_err(|e| e.to_string())?));
		}
	}
	if let Some(data) = mods {
		files.push((rac_engine::omni::quick::ENTRY.into(), data));
	}
	files.sort();
	if let Some(m) = missing(&files) {
		return Err(format!("{m} was not written"));
	}
	let part = out.with_extension("r3s.part");
	let data = pack(serial, field, &files);
	std::fs::File::create(&part).and_then(|mut f| std::io::Write::write_all(&mut f, &data).and_then(|_| f.sync_all())).map_err(|e| {
		let _ = std::fs::remove_file(&part); // half a file on a full disk
		format!("{}: {e}", part.display())
	})?;
	let mut r = std::fs::rename(&part, out);
	for _ in 0..10 {
		if r.is_ok() {
			break;
		}
		std::thread::sleep(std::time::Duration::from_millis(50));
		r = std::fs::rename(&part, out);
	}
	r.map_err(|e| e.to_string())?;
	Ok(ram_hash(&files))
}

// ---- load (F9 / RAC3_QLOAD_AT): a restart from quick.r3s ----

/// Fields that do not advance for this long while F9 waits for a pending F5: the game is held (a movie the window plays waits for the
/// window thread that waits here), so F9 refuses instead of freezing the window.
const STALL_MS: u128 = 500;

/// Waits (bounded) while `flag` is set; true = clear in time. False also when `field` (the game's field counter) stalls for `STALL_MS`.
fn wait_clear(flag: &AtomicBool, ms: u64, field: &std::sync::atomic::AtomicU64) -> bool {
	let t = std::time::Instant::now();
	let (mut last, mut since) = (field.load(Ordering::Relaxed), std::time::Instant::now());
	while flag.load(Ordering::SeqCst) {
		if t.elapsed().as_millis() as u64 >= ms {
			return false;
		}
		let f = field.load(Ordering::Relaxed);
		if f != last {
			(last, since) = (f, std::time::Instant::now());
		} else if since.elapsed().as_millis() >= STALL_MS {
			return false;
		}
		std::thread::sleep(std::time::Duration::from_millis(10));
	}
	true
}

/// F9: starts this exe again from `quick.r3s` (same arguments). True: started; the caller ends this process (window exit / quit).
/// Refused (false, a log line): a pending F5 the game cannot finish now (held by a movie, the card), no file, a file of another
/// game / disc / format. `field` = `Shared::field`.
pub fn restart_into_quick(field: &std::sync::atomic::AtomicU64) -> bool {
	if !wait_clear(&PENDING, PENDING_WAIT_MS, field) {
		eprintln!("rac3-play: quick load: the quick save just asked for is not written yet (a movie or the memory card holds it); press F9 again");
		set_notice("Quick save not written yet: press F9 again");
		return false;
	}
	wait_for_save();
	let path = quick_file();
	if !path.is_file() {
		eprintln!("rac3-play: quick load: no quick save at {} (F5 saves one)", path.display());
		set_notice("No quick save yet (F5 saves one)");
		return false;
	}
	let iso = ISO.get().cloned().unwrap_or_default();
	if let Err(e) = read_checked(&path, &iso) {
		eprintln!("rac3-play: quick load {}: refused: {e}", path.display());
		set_notice(format!("Quick load refused: {e}"));
		return false;
	}
	let Ok(exe) = std::env::current_exe() else { return false };
	let mut c = std::process::Command::new(exe);
	c.args(std::env::args().skip(1)).env("RAC3_STATE", &path).env(PARENT_ENV, std::process::id().to_string());
	// The child must not save / load again by the test switches of this run.
	c.env_remove("RAC3_QLOAD_AT").env_remove("RAC3_QSAVE_AT");
	match c.spawn() {
		Ok(_) => {
			eprintln!("rac3-play: quick load: restarting from {}", path.display());
			rac_engine::closing::hand_over();
			true
		}
		Err(e) => {
			eprintln!("rac3-play: quick load: {e}");
			false
		}
	}
}

/// The child of an F9 restart waits here, first thing, until its parent has exited (window, sound device, card file). Max 20 s.
pub fn wait_for_parent() -> bool {
	let Some(pid) = std::env::var(PARENT_ENV).ok().and_then(|v| v.trim().parse::<u32>().ok()).filter(|&p| p != 0 && p != std::process::id()) else {
		return false;
	};
	// SAFETY: called first thing in `run`, before any other thread of this process reads the environment.
	unsafe { std::env::remove_var(PARENT_ENV) };
	let t = std::time::Instant::now();
	let ok = wait_pid_exit(pid, PARENT_WAIT_MS);
	eprintln!("rac3-play: quick load: waited {} ms for the old process {pid} ({})", t.elapsed().as_millis(), if ok { "exited" } else { "timeout" });
	true
}

#[cfg(windows)]
fn wait_pid_exit(pid: u32, ms: u32) -> bool {
	unsafe extern "system" {
		fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut core::ffi::c_void;
		fn WaitForSingleObject(h: *mut core::ffi::c_void, ms: u32) -> u32;
		fn CloseHandle(h: *mut core::ffi::c_void) -> i32;
	}
	const SYNCHRONIZE: u32 = 0x0010_0000;
	// SAFETY: plain kernel32 calls on a handle this function opens and closes.
	unsafe {
		let h = OpenProcess(SYNCHRONIZE, 0, pid);
		if h.is_null() {
			return true;
		}
		let r = WaitForSingleObject(h, ms);
		CloseHandle(h);
		r == 0
	}
}

#[cfg(not(windows))]
fn wait_pid_exit(pid: u32, ms: u32) -> bool {
	let t = std::time::Instant::now();
	while Path::new(&format!("/proc/{pid}")).exists() {
		if t.elapsed().as_millis() as u32 >= ms {
			return false;
		}
		std::thread::sleep(std::time::Duration::from_millis(20));
	}
	true
}

#[cfg(test)]
mod tests {
	use super::*;

	fn sample() -> Vec<(String, Vec<u8>)> {
		vec![("eeMemory.bin".into(), vec![1, 2, 3, 4, 5, 6, 7, 8]), ("GS.bin".into(), vec![9; 17]), ("dyn.bin".into(), vec![])]
	}

	#[test]
	fn a_file_round_trips() {
		let b = pack("SCES-52456", 1234, &sample());
		let u = unpack(&b).unwrap();
		assert_eq!(u, Unpacked { serial: "SCES-52456".into(), field: 1234, files: sample() });
		assert!(check_disc(&u, Some("SCES-52456")).is_ok());
	}

	#[test]
	fn another_disc_is_refused() {
		let u = unpack(&pack("SCES-51607", 1, &sample())).unwrap();
		assert!(check_disc(&u, Some("SCES-52456")).unwrap_err().contains("SCES-51607"));
		assert!(check_disc(&u, None).is_err(), "unknown disc image");
	}

	#[test]
	fn refusal_names_the_other_game() {
		let e = check_disc(&unpack(&pack("SCES-51607", 1, &sample())).unwrap(), Some("SCES-52456")).unwrap_err();
		assert!(e.contains("Ratchet & Clank 2") && e.contains("SCES-51607"), "{e}");
		let e = check_disc(&unpack(&pack("SCUS-97199", 1, &sample())).unwrap(), Some("SCES-52456")).unwrap_err();
		assert!(e.contains("Ratchet & Clank (disc SCUS-97199)"), "{e}");
		// The same game on another region's disc: named by disc only.
		let e = check_disc(&unpack(&pack("SCUS-97353", 1, &sample())).unwrap(), Some("SCES-52456")).unwrap_err();
		assert_eq!(e, "saved on disc SCUS-97353, this disc is SCES-52456");
		assert_eq!(game_of("SLES-00000"), None);
	}

	#[test]
	fn notice_shows_then_expires() {
		set_notice("Quick save saved (F9 loads it)");
		assert_eq!(notice().as_deref(), Some("Quick save saved (F9 loads it)"));
		*NOTICE.lock().unwrap() = Some(("old".into(), Some(std::time::Instant::now() - std::time::Duration::from_secs(5))));
		assert_eq!(notice(), None);
	}

	#[test]
	fn foreign_damaged_and_truncated_files_are_refused_without_a_panic() {
		let b = pack("SCES-52456", 7, &sample());
		assert!(unpack(b"").is_err());
		assert!(unpack(b"RC2DYN03xxxxxxxxxxxxxxxxxxxxxxxx").unwrap_err().contains("not an R&C3"));
		let mut v = b.clone();
		v[..8].copy_from_slice(b"RAC3QS99");
		assert!(unpack(&v).unwrap_err().contains("format"));
		for n in [9, 20, b.len() / 2, b.len() - 1] {
			assert!(unpack(&b[..n]).is_err(), "truncated at {n}");
		}
		let mut d = b.clone();
		d[30] ^= 0x40;
		assert!(unpack(&d).unwrap_err().contains("checksum"));
	}

	#[test]
	fn a_hash_valid_file_with_bad_inner_lengths_or_names_is_refused() {
		// A huge entry length behind a correct checksum.
		let mut b = pack("SCES-52456", 7, &[("a.bin".into(), vec![1, 2])]);
		b.truncate(b.len() - 8);
		let at = 8 + 1 + 10 + 8 + 4 + 1 + 5;
		b[at..at + 8].copy_from_slice(&u64::MAX.to_le_bytes());
		let h = fnv(&b);
		b.extend_from_slice(&h.to_le_bytes());
		assert!(unpack(&b).is_err());
		// A name that would leave the unpack dir.
		let p = pack("SCES-52456", 7, &[("../x.bin".into(), vec![1])]);
		assert!(unpack(&p).unwrap_err().contains("name"));
	}

	#[test]
	fn a_state_without_its_files_names_the_first_missing_one() {
		assert_eq!(missing(&sample()), Some("Scratchpad.bin"));
		let all: Vec<(String, Vec<u8>)> = ["eeMemory.bin", "Scratchpad.bin", "vu0Memory.bin", "vu0MicroMem.bin", "vu1Memory.bin", "vu1MicroMem.bin", "eeHwRegs.bin", "iopMemory.bin", "regs.bin", "dyn.bin", "GS.bin"].iter().map(|n| (n.to_string(), vec![])).collect();
		assert_eq!(missing(&all), None);
	}

	#[test]
	fn the_gate_waits_for_the_card() {
		let mut g = SaveGate::default();
		assert!(!g.poll(false, false, 1));
		assert!(!g.poll(true, true, 2));
		assert!(g.poll(false, false, 3));
		assert!(!g.poll(false, false, 4), "once");
		PENDING.store(false, Ordering::SeqCst);
	}

	#[test]
	fn f9_does_not_wait_on_a_held_game() {
		static F: AtomicBool = AtomicBool::new(true);
		let field = std::sync::atomic::AtomicU64::new(5);
		let t = std::time::Instant::now();
		assert!(!wait_clear(&F, 5000, &field), "a stalled field counter refuses");
		assert!(t.elapsed().as_millis() < 2000);
		F.store(false, Ordering::SeqCst);
		assert!(wait_clear(&F, 0, &field), "clear: at once");
	}
}

#[cfg(test)]
pub(crate) fn player_ram(slot: u32) -> Option<Vec<u8>> {
	let batch = if slot < 50 { "b50" } else { "b52" };
	let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../../{batch}/player/quick_{slot:04}.r3s"));
	let bytes = std::fs::read(path).ok()?;
	let save = crate::states::unpack(&bytes).unwrap();
	Some(save.files.into_iter().find(|f| f.0 == "eeMemory.bin").unwrap().1)
}
