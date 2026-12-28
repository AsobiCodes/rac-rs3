//! [PC] [b16 M2] R&C3's door to the PC Options page (the engine's `ui::menu_host` page, rows in modern_menu.rs). The retail
//! Options list has no free row (5 rows fill its box), so the door is a labelled entry "[Square] PC OPTIONS" in the empty middle of
//! the Options page's hint bar (modern_label.rs draws it): Square (the merged pad word, so a bound key too) or a left click on the
//! label opens the page. Square is eaten while the retail Options page is up; retail rows keep working.
//!
//! The Options page is found per level (our notes): page records {+0 active, +4..+0x14 handlers, +0x18 = 1} live in level data
//! and the handlers in level code, so nothing is hard-coded: (1) the Options handler H by a masked 24-word code signature (the Veldin
//! handler 0x491630, jump targets and 16-bit immediates masked), (2) records r in 0x1d0000..0x280000 with [r+4] = H, [r+0x18] = 1,
//! (3) each field: any record with [r+0] = 1. The finding is cached and checked every field (cheap); a miss rescans at most once
//! per 25 fields. The live pause stack can supply a newly allocated Options record at any time.
//!
//! Game thread: `field` before `m.set_pad` (game.rs). Window thread: `options_up`, `take_open`, `page_pad`, `request_open`
//! (host/screens.rs).
use rac_engine::ui::{self, menu_host};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;

/// Square in the merged pad word (byte-swapped PS2 layout: Start 0x800, Down 0x4000, Cross 0x40, Square 0x80, Triangle 0x10).
pub const SQUARE: u16 = 0x80;
/// Sticks at rest.
pub const CENTRE: [u8; 4] = [0x80; 4];
/// A missed finding rescans at most once per this many fields.
pub const RESCAN_FIELDS: u64 = 25;
/// Where the handler's code can be: level code (0x400000..0x1000000) and level 35's copy (0x1600000..0x1800000) [C runs m16_zl*].
pub const CODE_RANGES: [(u32, u32); 2] = [(0x40_0000, 0x100_0000), (0x160_0000, 0x180_0000)];
/// Where the page records are (level data) [C].
pub const RECORD_RANGE: (u32, u32) = (0x1d_0000, 0x28_0000);
/// Words of the signature checked again every field at the cached handler.
const QUICK_WORDS: usize = 4;

/// The Veldin Options handler 0x491630, 24 words (value, mask): j / jal targets and the 16-bit immediates of lui / addiu / ori /
/// loads / stores masked out.
pub const SIG: [(u32, u32); 24] = [
	(0x27bd0000, 0xffff0000),
	(0xaf800000, 0xffff0000),
	(0xe7b50000, 0xffff0000),
	(0x24040000, 0xffff0000),
	(0xe7b40000, 0xffff0000),
	(0x24030000, 0xffff0000),
	(0xffb00000, 0xffff0000),
	(0x3c020000, 0xffff0000),
	(0x24420000, 0xffff0000),
	(0xffbf0000, 0xffff0000),
	(0xe7b60000, 0xffff0000),
	(0x4480a800, 0xffffffff),
	(0x3c010000, 0xffff0000),
	(0x34210000, 0xffff0000),
	(0x4481a000, 0xffffffff),
	(0x00000000, 0xffffffff),
	(0xac440000, 0xffff0000),
	(0x24630000, 0xffff0000),
	(0x00000000, 0xffffffff),
	(0x00000000, 0xffffffff),
	(0x0461fffb, 0xffffffff),
	(0x24420000, 0xffff0000),
	(0x0c000000, 0xfc000000),
	(0x00000000, 0xffffffff),
];

#[inline]
fn rd(ram: &[u8], a: u32) -> Option<u32> {
	let a = a as usize;
	ram.get(a..a + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// The first `n` signature words match at `a`.
pub fn sig_at(ram: &[u8], a: u32, n: usize) -> bool {
	SIG.iter().take(n).enumerate().all(|(i, &(v, m))| rd(ram, a + 4 * i as u32).is_some_and(|w| w & m == v))
}

/// Every address in `ranges` (clipped to the RAM) where the whole signature matches. [b17 F, RV16 C m1] The first word is tested
/// on the aligned slice by `chunks_exact(4)` (no bounds check per word); the full signature only where it matches.
pub fn scan_sig(ram: &[u8], ranges: &[(u32, u32)]) -> Vec<u32> {
	let (v0, m0) = SIG[0];
	let mut out = Vec::new();
	for &(lo, hi) in ranges {
		let (lo, hi) = ((lo & !3) as usize, (hi as usize).min(ram.len()));
		let Some(last) = hi.checked_sub(4 * SIG.len()) else { continue };
		if lo > last {
			continue;
		}
		for (i, w) in ram[lo..last + 4].chunks_exact(4).enumerate() {
			if u32::from_le_bytes([w[0], w[1], w[2], w[3]]) & m0 == v0 {
				let a = (lo + 4 * i) as u32;
				if sig_at(ram, a, SIG.len()) {
					out.push(a);
				}
			}
		}
	}
	out
}

/// The page records of handler `h` in `range`: [r+4] = h and [r+0x18] = 1. [b17 F, RV16 C m2] The Options page is a pool of
/// instances 0x20 apart (our notes: 4 on Veldin): the longest run of candidates 0x20 apart is kept and strays outside it are
/// dropped (a level table that happens to hold H at +4 and 1 at +0x18 would eat Square in play); with no run (every candidate alone)
/// only a single candidate is taken, several lone ones are refused (empty).
pub fn find_records(ram: &[u8], h: u32, range: (u32, u32)) -> Vec<u32> {
	let hi = (range.1 as usize).min(ram.len()) as u32;
	let mut all = Vec::new();
	let mut r = range.0 & !3;
	while r + 0x1c <= hi {
		if rd(ram, r + 4) == Some(h) && rd(ram, r + 0x18) == Some(1) {
			all.push(r);
		}
		r += 4;
	}
	pool_of(&all)
}

/// The longest run of `cands` (ascending) spaced exactly 0x20 (the first such run on a tie); a lone candidate when it is the only
/// one; else none.
pub fn pool_of(cands: &[u32]) -> Vec<u32> {
	let (mut best, mut start) = ((0usize, 0usize), 0usize);
	for i in 0..cands.len() {
		let run_on = i > 0 && cands[i] == cands[i - 1] + 0x20;
		if !run_on {
			start = i;
		}
		if i + 1 - start > best.1 - best.0 {
			best = (start, i + 1);
		}
	}
	match best.1 - best.0 {
		0 => Vec::new(),
		1 if cands.len() > 1 => Vec::new(),
		_ => cands[best.0..best.1].to_vec(),
	}
}

/// [b17 F, RV16 C m1] Code loads seen (FlushCache, movie.rs `flushed` calls `code_changed`): a missed finding retries only
/// `MAX_TRIES` times per code load (or per lost finding), so the title screen and a level whose handler the signature misses do
/// not run the full scan twice a second forever.
static CODE_GEN: AtomicU64 = AtomicU64::new(0);
/// Scans of one miss streak (x RESCAN_FIELDS = 1000 fields, 20 s at 50 fields).
pub const MAX_TRIES: u32 = 40;

/// [b20 U] Code loads seen so far (pause_root.rs scans again after one).
pub fn code_gen() -> u64 {
	CODE_GEN.load(Ordering::Relaxed)
}

/// FlushCache: new code arrived (a level load); the next miss scans again.
pub fn code_changed() {
	CODE_GEN.fetch_add(1, Ordering::Relaxed);
}

/// The cached Options handler and its records.
#[derive(Default)]
pub struct Finder {
	handler: u32,
	records: Vec<u32>,
	last_scan: Option<u64>,
	code: Vec<(u32, u32)>,
	data: Option<(u32, u32)>,
	/// `CODE_GEN` at the last scan, and the scans of this miss streak.
	r#gen: u64,
	tries: u32,
	/// The finding was valid at the last field (a loss restarts the streak).
	had: bool,
}

impl Finder {
	/// A finder over other ranges (tests).
	#[cfg_attr(not(test), allow(dead_code))]
	pub fn with_ranges(code: &[(u32, u32)], data: (u32, u32)) -> Self {
		Finder { code: code.to_vec(), data: Some(data), ..Default::default() }
	}

	fn valid(&self, ram: &[u8]) -> bool {
		self.handler != 0 && !self.records.is_empty() && sig_at(ram, self.handler, QUICK_WORDS) && self.records.iter().all(|&r| {
			rd(ram, r + 4) == Some(self.handler) && rd(ram, r + 0x18) == Some(1)
		})
	}

	fn rescan(&mut self, ram: &[u8]) {
		let code: &[(u32, u32)] = if self.code.is_empty() { &CODE_RANGES } else { &self.code };
		let data = self.data.unwrap_or(RECORD_RANGE);
		self.handler = 0;
		self.records.clear();
		// Level 35 holds two copies: the one with records is the live one.
		for h in scan_sig(ram, code) {
			let recs = find_records(ram, h, data);
			if !recs.is_empty() {
				self.handler = h;
				self.records = recs;
				return;
			}
		}
	}

	/// A level may allocate the page only on first use, long after the broad search
	/// has stopped. Use the same live record the pause dispatcher is presenting.
	/// Validate the whole relocated handler before trusting a new record. Neither
	/// the highlighted tab nor a record on a previous level is evidence of a page.
	fn adopt_top(&mut self, ram: &[u8], field: u64, r: u32) {
		if !crate::pause_root::stack::is_rec(ram, r) || !matches!(rd(ram, r), Some(0 | 1)) {
			return;
		}
		let Some(h) = rd(ram, r + 4) else { return };
		if h & 3 != 0 || !sig_at(ram, h, SIG.len()) { return; }
		if self.handler == h && self.records.contains(&r) && self.valid(ram) { return; }
		self.handler = h;
		self.records.clear();
		self.records.push(r);
		self.last_scan = Some(field);
		self.tries = 0;
		if std::env::var_os("RAC3_LOG").is_some() {
			eprintln!("rac3: Options handler {h:#x} adopted live record {r:#x} at field {field}");
		}
	}

	/// Called once with this field's stack result, before the tab readers or
	/// input hand see it. The bounded scan remains available without a stack.
	pub(crate) fn sample(&mut self, ram: &[u8], field: u64, top: Option<u32>) {
		if let Some(r) = top.filter(|&p| p != 0) { self.adopt_top(ram, field, r); }
		let up = self.up(ram, field);
		OPT_HANDLER.store(self.handler(), Ordering::Relaxed);
		OPTIONS_UP.store(up, Ordering::Relaxed);
	}

	/// The Options page is up this field. A stale finding rescans when 25 fields passed since the last scan (or the field count
	/// went back: a quick load).
	pub fn up(&mut self, ram: &[u8], field: u64) -> bool {
		self.up_gen(ram, field, CODE_GEN.load(Ordering::Relaxed))
	}

	/// `up` with the code-load count `gen` (tests). [b17 F, RV16 C m1] A miss streak (from a code load, a lost finding or the start)
	/// scans at most MAX_TRIES times, then waits for the next code load; its end is logged once.
	pub fn up_gen(&mut self, ram: &[u8], field: u64, r#gen: u64) -> bool {
		if !self.valid(ram) {
			if std::mem::take(&mut self.had) || r#gen != self.r#gen {
				self.tries = 0;
			}
			let back = self.last_scan.is_some_and(|l| field < l);
			let due = back || (self.tries < MAX_TRIES && self.last_scan.is_none_or(|l| field >= l + RESCAN_FIELDS || r#gen != self.r#gen));
			if !due {
				return false;
			}
			if back {
				self.tries = 0;
			}
			self.last_scan = Some(field);
			self.r#gen = r#gen;
			self.tries += 1;
			self.rescan(ram);
			if !self.valid(ram) {
				if self.tries == MAX_TRIES && std::env::var_os("RAC3_LOG").is_some() {
					eprintln!("rac3: Options records absent at field {field}, waiting for the live pause page");
				}
				return false;
			}
			if std::env::var_os("RAC3_LOG").is_some() {
				eprintln!("rac3: PC options: Options handler {:#x}, {} page records from {:#x} (field {field})", self.handler, self.records.len(), self.records[0]);
			}
		}
		self.had = true;
		self.records.iter().any(|&r| rd(ram, r) == Some(1))
	}

	#[cfg_attr(not(test), allow(dead_code))]
	pub fn handler(&self) -> u32 {
		self.handler
	}

	#[cfg_attr(not(test), allow(dead_code))]
	pub fn records(&self) -> &[u32] {
		&self.records
	}
}

/// The pad side of the door, one call per field.
#[derive(Default)]
pub struct Door {
	/// Square is held since it opened the page (or since the Options page went away with it held): eaten until released.
	latched: bool,
	/// Buttons held while the page was up: eaten until released (the closing press never reaches the game).
	eat: u16,
}

impl Door {
	/// `up`: the retail Options page is up; `shut`: the PC page is up, opening or still eating its closing press (neutral pad).
	/// Returns true = request the page.
	pub fn field(&mut self, up: bool, shut: bool, buttons: &mut u16, sticks: &mut [u8; 4]) -> bool {
		if shut {
			self.eat |= *buttons;
			self.latched = false;
			*buttons = 0;
			*sticks = CENTRE;
			return false;
		}
		self.eat &= *buttons;
		*buttons &= !self.eat;
		let sq = *buttons & SQUARE != 0;
		if !sq {
			self.latched = false;
			return false;
		}
		*buttons &= !SQUARE; // on the Options page, or held since: never the game's
		if self.latched {
			return false;
		}
		if up {
			self.latched = true;
			return true;
		}
		*buttons |= SQUARE; // elsewhere Square is the game's
		false
	}
}

struct State {
	finder: Finder,
	door: Door,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
static OPTIONS_UP: AtomicBool = AtomicBool::new(false);
/// [b23 P1] The Options page handler found (0 = none): the pause stack's top page is the Options page when its +4 is this.
static OPT_HANDLER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// [b20 U] The pause root is up and is a door (style Modern / Original).
static ROOT_DOOR: AtomicBool = AtomicBool::new(false);
static REQUEST: AtomicBool = AtomicBool::new(false);
static GPU_REFUSED: AtomicBool = AtomicBool::new(false);
static PAGE_PAD: AtomicU64 = AtomicU64::new(0);

/// Game thread, once per field before `m.set_pad`: finds the Options page, turns Square there into a request for the PC page, and
/// gives the game a neutral pad while the PC page is up (the retail pause stays under it).
pub fn field(ram: &[u8], field: u64, buttons: &mut u16, sticks: &mut [u8; 4], native: bool) {
	// [b21 M] The page's pad is published only AFTER this field's door (end of fn): the window can close the PC page on a Triangle
	// only once this field already ate it as a shut field (the Door keeps it eaten until released). Published first (build 20), a
	// close between the store and `pad_filter` left EAT at the previous field's buttons and the Triangle reached the retail root
	// (back out = unpause; U's finding in run u20_b, not reproduced in 4 tries on build 20: runs m21_c / d / e / e2).
	let raw = crate::input::pack(*buttons, *sticks);
	if crate::orbit::enabled() { crate::orbit::axes(*sticks); }
	let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
	let st = g.get_or_insert_with(|| State { finder: Finder::default(), door: Door::default() });
	let refused = GPU_REFUSED.load(Ordering::Relaxed);
	// [UI-M] Start the field before even the first page finder runs.
	let style = crate::modern2_style::style();
	crate::pause_root::draw::begin(ram, field, native, style, refused);
	if refused {
		OPTIONS_UP.store(false, Ordering::Relaxed);
		OPT_HANDLER.store(0, Ordering::Relaxed);
	}
	let filter = menu_host::pad_filter(*buttons); // every field: it keeps the closing press eaten
	let mut shut = filter || ui::is_open() || REQUEST.load(Ordering::Relaxed) || crate::omni_pc::modal();
	// [P83] A shop that answers nothing gets its input back.
	let seen = *buttons;
	let owners = || format!("pc page {}, asked {}, closing press {filter}, mod panel {}, mod keys {}, mouse {}, box {}, pad {:#06x}", ui::is_open(), REQUEST.load(Ordering::Relaxed),
		crate::omni_pc::modal(), rac_engine::omni::input::keyboard_taken(), rac_engine::omni::input::mouse_owned(), rac_engine::achievements::is_open(), seen);
	// [P91] Only while somebody holds the input and shows nothing for it.
	let held = filter || REQUEST.load(Ordering::Relaxed) || crate::omni_pc::claims();
	let page = ui::is_open() || crate::mod_page::on_screen();
	if crate::vendor_net::field(field, crate::modern2_vendor::open(), held, page, *buttons, &owners) {
		menu_host::let_go();
		REQUEST.store(false, Ordering::Relaxed);
		st.door = Door::default();
		crate::modern2_vendor::restart();
	}
	if crate::vendor_net::free() {
		shut = ui::is_open();
	}
	// Keep the PC page open above the root in every style, including Classic.
	crate::modern2_vendor::field(ram, field, native && !refused && style.modern(), shut, buttons, sticks, &owners);
	let (root, saber_square) = if refused { (false, false) } else {
		crate::pause_root::field(ram, field, CODE_GEN.load(Ordering::Relaxed), style, shut, buttons, sticks, native, &mut st.finder)
	};
	ROOT_DOOR.store(root, Ordering::Relaxed);
	if st.door.field((options_up() || root) && !saber_square, shut, buttons, sticks) {
		REQUEST.store(true, Ordering::Relaxed);
	}
	if crate::retail_ui::active() { crate::retail_ui::screens::input(field, shut || refused, buttons); }
	PAGE_PAD.store(raw, Ordering::Relaxed);
}

/// [b20 U] The PC Options page may be up: the retail Options page or (Modern / Original style) the pause root is the page shown.
pub fn door_up() -> bool {
	options_up() || ROOT_DOOR.load(Ordering::Relaxed)
}

/// [b23 P1] The Options handler found (0 = none).
pub fn options_handler() -> u32 {
	OPT_HANDLER.load(Ordering::Relaxed)
}

/// The retail Options page is up (newest field).
pub fn options_up() -> bool {
	OPTIONS_UP.load(Ordering::Relaxed)
}

/// Window thread: a left click on the label, the Modern 2.0 root's PC Options tab or its key.
pub fn request_open() {
	if door_up() {
		request_from_root();
	}
}

// The field reader has already confirmed the root before it publishes ROOT_DOOR.
pub(crate) fn request_from_root() {
	if !GPU_REFUSED.load(Ordering::Relaxed) && !ui::is_open() {
		REQUEST.store(true, Ordering::Relaxed);
	}
}

/// [b29 T] Opened from the title page's PC Options row (game thread): the page opens in the title's front mode.
static FRONT_REQ: AtomicBool = AtomicBool::new(false);

/// [b29 T] The title page's PC Options row: asks for the PC Options pages (no retail Options page needed).
pub fn request_open_title() {
	if !GPU_REFUSED.load(Ordering::Relaxed) {
		FRONT_REQ.store(true, Ordering::Relaxed);
		REQUEST.store(true, Ordering::Relaxed);
	}
}

/// Window thread: the open request came from the title (once).
pub fn take_front() -> bool {
	FRONT_REQ.swap(false, Ordering::Relaxed)
}

/// Window thread: the tab to open, once per request.
pub fn take_open() -> Option<&'static str> {
	REQUEST.swap(false, Ordering::Relaxed).then_some("display")
}

/// The UI pipes are refused on this GPU: the door is shut (Square stays the game's).
pub fn set_gpu_refused(on: bool) {
	GPU_REFUSED.store(on, Ordering::Relaxed);
}

/// The merged pad of the newest field, before the door ate anything (the page reads it like the game would).
pub fn page_pad() -> (u16, [u8; 4]) {
	crate::input::unpack(PAGE_PAD.load(Ordering::Relaxed))
}

#[cfg(test)]
#[path = "modern_open_tests.rs"]
mod tests;

/// [b70 M1] One log line per distinct (page, reason): `rac3: modern: fallback <page> <reason>`. Every place where a modern page gives the
/// screen back to the retail page (or draws nothing) calls this, so a player log names the cause.
pub fn note_fallback(page: &str, reason: &str) {
	use std::sync::Mutex;
	static SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());
	let key = format!("{page} {reason}");
	let mut s = SEEN.lock().unwrap_or_else(|e| e.into_inner());
	if s.len() < 64 && !s.contains(&key) {
		eprintln!("rac3: modern: fallback {key}");
		s.push(key);
	}
}
