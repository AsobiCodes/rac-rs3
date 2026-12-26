//! R&C3 movies (our notes): retail's player FUN_003afc48(a0 = absolute disc sector of the PSS, a1 = stream bytes,
//! a2 = allocator, a3 = PSS audio track byte, t0 = GS flag) returns v0 1 when the pad skipped the movie and 0 when it played out,
//! as R&C2's. Its body drives the IPU with a decode thread the oracle never schedules, so it is replaced: the hook queues a
//! `Request`, the window plays the stream with the engine's player (host_movie.rs) and the game thread waits in the hook for the
//! verdict. The front end (0x3afc48) and EVERY level carry their own copy of the player at their own address, so there is no
//! address list: at each FlushCache (oracle rc3/movie.rs) code_sites revalidates the player's head (`HEAD`, words without
//! absolute addresses), and each copy found gets the hook twice: a Hand (recompiled callers; its hash read from RAM) and a host
//! stub (interpreted callers; it applies only while RAM holds the head). RAC3_MOVIES=0: every movie reports "skipped" at once.

use ee_oracle::cpu::Cpu;
use std::collections::HashSet;
use std::sync::{Condvar, Mutex};

/// The player's first words, the same in every copy (our own tool SIG): addiu sp,-0x40; sd s5; sd s6; move s5,a0; sd s0;
/// move s6,a1.
pub const HEAD: [u32; 6] = [0x27bd_ffc0, 0xffb5_0028, 0xffb6_0030, 0x0080_a82d, 0xffb0_0000, 0x00a0_b02d];
/// The player's length (0x71 words: 0x3afc48..0x3afe0c).
pub const LEN: u32 = 0x1c4;
/// The front end's copy (traced: run m1).
pub const FRONT: u32 = 0x3afc48;
/// Where code images lie: the front end and the level images (their ends reach 0x575cc8, rec/mod.rs `Table::build`).
pub const SCAN: (u32, u32) = (0x2f_0000, 0x70_0000);
/// Mode word ([gp-0x7b70]); its bit 0x80 is cleared by the player at its end.
pub const MODE: u32 = 0x1d4d40;

/// What ends a movie early ([C] the loop's test at 0x3afe80..0x3afef8).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Skip {
	/// Mode bit 0x80, or mode with only bits 0xc1 besides 2: nothing skips.
	Never,
	/// Start newly pressed.
	Start,
	/// [P87] Any button of the pad or key bound to one: the start films.
	Any,
}

impl Skip {
	pub fn from_mode(m: u32) -> Skip {
		if m & 0x80 != 0 || m & !0xc1 == 2 { Skip::Never } else { Skip::Start }
	}
}

/// The skip test for one poll of the pad: the pad released once first (retail arms the test only after decoding started).
pub struct Skipper {
	rule: Skip,
	released: bool,
	prev: u16,
}

impl Skipper {
	pub fn new(rule: Skip) -> Skipper {
		Skipper { rule, released: false, prev: 0 }
	}

	/// `now` = buttons held this poll (PS2 bits, Start 0x800). True = skip the movie.
	pub fn poll(&mut self, now: u16) -> bool {
		let new = now & !self.prev;
		self.prev = now;
		if now == 0 {
			self.released = true;
		}
		self.released
			&& match self.rule {
				Skip::Never => false,
				Skip::Start => new & 0x800 != 0,
				Skip::Any => new != 0,
			}
	}
}

/// One movie the game asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Request {
	/// First disc sector (2048 bytes) of the PSS.
	pub lba: u32,
	pub bytes: u32,
	/// PSS audio track byte (0, 2, 3, 4, 5).
	pub track: u8,
	pub skip: Skip,
}

/// The movie's 512 x 416 frame sits full width in a 4:3 frame of 448 rows (R&C2's TV frame, same player).
pub const TV_LINES: u32 = 448;

impl Request {
	/// The engine player's language index (track 0 -> 0, 2..5 -> 1..4).
	pub fn lang(&self) -> u8 {
		[0u8, 0, 1, 2, 3, 4].get(self.track as usize).copied().unwrap_or(0)
	}

	/// PAL PSS at 25 fps (MPEG frame_rate_code 3, our own tool).
	pub fn movie(&self) -> rac_engine::fmv::Movie {
		rac_engine::fmv::Movie { lba: self.lba, bytes: self.bytes as u64, fps: 25.0 }
	}
}

#[derive(Default)]
struct State {
	serviced: bool,
	abort: bool,
	req: Option<Request>,
	playing: bool,
	skipped_by_pad: bool,
	played: u32,
	skipped: u32,
}

static ST: Mutex<State> = Mutex::new(State { serviced: false, abort: false, req: None, playing: false, skipped_by_pad: false, played: 0, skipped: 0 });
static CV: Condvar = Condvar::new();

fn st() -> std::sync::MutexGuard<'static, State> {
	ST.lock().unwrap_or_else(|e| e.into_inner())
}

/// RAC3_MOVIES=0: every movie is skipped at once (scripted feeds are timed so).
pub fn movies_on() -> bool {
	static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
	*ON.get_or_init(|| !std::env::var("RAC3_MOVIES").is_ok_and(|v| v.trim() == "0"))
}

/// The search at every FlushCache (idempotent).
pub fn register() {
	ee_oracle::rc3::movie::on_flush(flushed);
}

/// The window can play movies (and will call `finish`).
pub fn set_serviced(on: bool) {
	st().serviced = on && movies_on();
}

/// A movie the game is waiting for, once.
pub fn take_request() -> Option<Request> {
	st().req.take()
}

/// The game thread, before it steps a field: while the game waits in the hook, wait until the movie ended. False when `quit` was
/// set meanwhile.
pub fn wait_idle(quit: &std::sync::atomic::AtomicBool) -> bool {
	let mut s = st();
	while s.playing && !s.abort {
		if quit.load(std::sync::atomic::Ordering::Relaxed) {
			return false;
		}
		s = CV.wait_timeout(s, std::time::Duration::from_millis(100)).map_or_else(|e| e.into_inner().0, |r| r.0);
	}
	true
}

/// The window plays a movie (any thread): no field runs, so what the game thread last said about its pages stands still.
pub fn playing() -> bool {
	st().playing
}

/// The movie ended (`skipped` false) or the pad skipped it (true): the game thread returns from the player.
pub fn finish(skipped: bool) {
	let mut s = st();
	s.playing = false;
	s.req = None;
	s.skipped_by_pad = skipped;
	s.played += 1;
	CV.notify_all();
}

/// The window is going away: release the game thread and skip every later movie.
pub fn abort() {
	let mut s = st();
	s.abort = true;
	s.playing = false;
	s.req = None;
	s.skipped_by_pad = true;
	CV.notify_all();
}

/// The test server's next save: an order that was stopped in a film does not skip the films after it.
pub fn rearm() {
	let mut s = st();
	(s.abort, s.playing, s.req, s.skipped_by_pad) = (false, false, None, false);
}

/// (played through the window, skipped without it).
pub fn counts() -> (u32, u32) {
	let s = st();
	(s.played, s.skipped)
}

fn queue(r: Request) -> bool {
	let mut s = st();
	if !s.serviced || s.abort {
		s.skipped += 1;
		return false;
	}
	s.req = Some(r);
	s.playing = true;
	true
}

fn wait_finish() -> bool {
	let mut s = st();
	while s.playing && !s.abort {
		s = CV.wait(s).unwrap_or_else(|e| e.into_inner());
	}
	s.skipped_by_pad
}

/// Word-aligned addresses in `lo..hi` of `ram` where `HEAD` starts.
pub fn find(ram: &[u8], lo: u32, hi: u32) -> Vec<u32> {
	let hi = hi.min(ram.len() as u32).saturating_sub(4 * HEAD.len() as u32);
	let w = |a: u32| u32::from_le_bytes(ram[a as usize..a as usize + 4].try_into().unwrap());
	let mut out = Vec::new();
	let mut a = lo & !3;
	while a < hi {
		if w(a) == HEAD[0] && (1..HEAD.len()).all(|k| w(a + 4 * k as u32) == HEAD[k]) {
			out.push(a);
		}
		a += 4;
	}
	out
}

/// Copies hooked so far: (entry, hash of its words) for the Hands, entries for the host stubs.
static KNOWN: Mutex<Option<(HashSet<(u32, u64)>, HashSet<u32>)>> = Mutex::new(None);

/// FlushCache: hook every copy of the player in the code RAM (before the oracle rebuilds its table, so a new Hand is installed with
/// the code that just arrived).
pub(crate) fn flushed(c: &mut Cpu) {
	crate::level_gate::flushed(c); // [P84 GATE]
	let sites = crate::code_sites::current(&c.mem.ram);
	crate::vendor_native::flushed(c, sites.vendor);
	crate::battle_menu::flushed(c, &sites.roots);
	crate::kbm_prompts::tips::flushed(c, &sites.roots);
	crate::nm1_native::flushed(c, &sites); // [b33 NM1] hands on the front end's menu input handlers (native title actions)
	crate::modern_open::code_changed(); // [b17 F, RV16 C m1] the Options-handler finder scans again only after a code load
	let found = &sites.movies;
	if found.is_empty() {
		return;
	}
	let mut k = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
	let (hands, stubs) = k.get_or_insert_with(Default::default);
	for &a in found {
		let h = ee_oracle::rec::hash(&c.mem, a, a + LEN);
		if hands.insert((a, h)) {
			let set: &'static [ee_oracle::rec::Hand] = Box::leak(Box::new([ee_oracle::rec::Hand { entry: a, end: a + LEN, hash: h, est: 0, f: movie_call }]));
			ee_oracle::rec::register_hand(set);
			if std::env::var_os("RAC3_LOG").is_some() {
				eprintln!("rac3-play: movie player copy at {a:08x} (hash {h:016x})");
			}
		}
		if stubs.insert(a) {
			c.add_host_stub(a, "rc3_movie", [HEAD[0], HEAD[1], HEAD[2], HEAD[3]], movie_call);
		}
	}
}

/// The hook (Hand and host stub): v0 = 1 when movies are off or the pad skipped it, 0 when it played to the end. While the window
/// plays the movie the game thread first completes the current field through the vblank callback, then waits for `finish`.
pub fn movie_call(c: &mut Cpu) -> bool {
	// [b16 Q2] skip.rs: the mode word this copy clears at its end (retail's), the PC skip rules.
	let mode_at = crate::skip::mode_addr(&c.mem.ram, c.pc);
	let opts = crate::options::get();
	let retail = Skip::from_mode(c.mem.rd32(mode_at.unwrap_or(MODE)));
	let mut r = Request { lba: c.g(4) as u32, bytes: c.g(5) as u32, track: c.g(7) as u8, skip: crate::skip::rule(retail, opts.skipcut_on()) };
	// [P87] The original plays its two start films in turn until somebody presses Start, without a word about it. A new player (no `intro=` yet)
	// sees each once, any button ends them, then the title menu comes by itself, the way a pressed Start takes, and `intro=skip` is remembered:
	// the next start goes straight to the menu. `intro=play` (the options row) = each once at every start.
	static SHOWN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
	let start_film = crate::skip::intro_call(&c.mem.ram, c.g(31) as u32);
	let intro = start_film
		&& (opts.intro_skip() || SHOWN.fetch_add(1, std::sync::atomic::Ordering::Relaxed) >= crate::skip::INTRO_FILMS);
	if std::env::var_os("RAC3_LOG").is_some() {
		eprintln!("rac3-play: movie hook at {:08x} ra {:08x}: sector {} bytes {} track {} skip {:?} on {} intro skip {intro}", c.pc, c.g(31) as u32, r.lba, r.bytes, r.track, r.skip, movies_on());
	}
	let mut v0 = 1;
	if start_film {
		r.skip = Skip::Any;
	}
	if !intro && movies_on() && queue(r) {
		window_vblank(c);
		v0 = wait_finish() as u64;
	}
	if start_film && opts.intro.is_none() && (v0 == 1 || SHOWN.load(std::sync::atomic::Ordering::Relaxed) >= crate::skip::INTRO_FILMS) {
		if let Err(e) = crate::options::change(|o| o.intro = Some(true)) {
			eprintln!("rac3-play: intro=skip not remembered: {e}");
		}
	}
	// Retail's player clears mode bit 0x80 on both return paths (changes RAM vs build 15 on purpose; skip.rs).
	if let Some(a) = mode_at {
		let m = c.mem.rd32(a);
		c.mem.wr32(a, crate::skip::cleared(m));
	}
	c.s(2, v0);
	true
}

/// The current field ends through the vblank callback (the window keeps presenting; no field runs during the movie).
fn window_vblank(c: &mut Cpu) {
	if let Some(mut f) = c.vblank_cb.take() {
		f(c);
		if c.vblank_cb.is_none() {
			c.vblank_cb = Some(f);
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn skip_rule_of_mode() {
		assert_eq!(Skip::from_mode(0x80), Skip::Never);
		assert_eq!(Skip::from_mode(0x2), Skip::Never);
		assert_eq!(Skip::from_mode(0x43), Skip::Never);
		assert_eq!(Skip::from_mode(0), Skip::Start);
		assert_eq!(Skip::from_mode(0x4), Skip::Start);
	}

	#[test]
	fn start_skips_after_a_release() {
		let mut s = Skipper::new(Skip::Start);
		assert!(!s.poll(0x800), "held from before the movie");
		assert!(!s.poll(0));
		assert!(s.poll(0x800));
		let mut a = Skipper::new(Skip::Any);
		assert!(!a.poll(0x40) && !a.poll(0) && a.poll(0x40), "a held button first has to be let go");
		let mut n = Skipper::new(Skip::Never);
		assert!(!n.poll(0) && !n.poll(0x800));
	}

	#[test]
	fn finds_every_head() {
		let mut ram = vec![0u8; 0x1000];
		for base in [0x100u32, 0x804] {
			for (k, w) in HEAD.iter().enumerate() {
				ram[base as usize + 4 * k..][..4].copy_from_slice(&w.to_le_bytes());
			}
		}
		assert_eq!(find(&ram, 0, 0x1000), vec![0x100, 0x804]);
		assert_eq!(find(&ram, 0x200, 0x1000), vec![0x804]);
	}

	#[test]
	fn track_to_language() {
		let r = |t| Request { lba: 0, bytes: 0, track: t, skip: Skip::Start }.lang();
		assert_eq!((r(0), r(2), r(5)), (0, 1, 4));
	}
}
