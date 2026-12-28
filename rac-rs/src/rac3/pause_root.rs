//! [PC] [b20 U] R&C3's pause ROOT for the Modern 2.0 pause screen, GAME-THREAD side (R&C2's `modern_screen.rs` way): whether the
//! retail pause root is the page shown, its rows (text ids, enabled flags), the game's cursor, the game's own row texts, and the pad
//! pulses that bring the cursor to a row and pick it (`Drive`; [b34 NM2] the ROOT no longer uses it: nm2_pause.rs). The page is drawn by host/screens.rs from modern2_pause.rs. The
//! retail root keeps running underneath: choosing a row sends D-pad / Cross pulses, so retail's code does the work; nothing is
//! written to game RAM. Every sub page (Missions, Weapons, Gadgets, Quick Select, Items, Options, Help, Special) is the retail one.
//!
//! - The root page is a page record {+0 active, +4 handler, ..., +0x18 = 1} like the Options page; one record per level (Veldin
//!   0x1e0668), allocated at the first pause. Its handler (Veldin 0x47f520, level 14 0x469e38, 28 0x447408, ...) matches the masked
//!   24-word `SIG` once per level (m16_c5 / zl14 / zl18 / zl20 / zl22 / zl28 / xl12 / xl16 / xl29; level 35 twice, the live copy has
//!   the record). Root up <=> its record has +0 = 1 (c5 / b5 = 1; Options o0, Weapons w1 = 0).
//! - The handler keeps a list widget W in its small data (gp-relative; Veldin 0x1d82e0, level 14 0x1d8260, 22 0x1d81a0, 28
//!   0x1d8160): [W] = row table, [W+4] = W - 0x18 or W - 0x10 (challenge), [W+8] = cursor, [W+0xc] = rows (8, or 9 on some levels: an extra first row,
//!   text 0x1663). The row table: 20-byte rows {+0 0xd000c + i, +4 text id, +8 enabled, +0xc action fn, +0x10 ?}; Veldin's 8:
//!   0x174 Missions, 0x102 Weapons, 0x103 Gadgets, 0x104 Quick Select, 0x105 Items, 0x107 Options, 0x106 Help, 0x522 Special.
//! - Texts: one table per level of 16-byte records {+0 string pointer, +4 id, +8 -1, +0xc 0xffff} (3488 records; Veldin
//!   0x1c35440, level 14 0x1a70c00), found by the records of 0x102 "WEAPONS" and 0x103 next to each other.
//! - Pad: Down 0x4000 / Up 0x1000 move the cursor one row, Cross 0x40 picks, Triangle 0x10 backs out (our notes).
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

pub const UP: u16 = 0x1000;
pub const DOWN: u16 = 0x4000;
pub const CROSS: u16 = 0x40;
pub const TRIANGLE: u16 = 0x10;

/// The Veldin root handler 0x47f520, 24 words (value, mask), masked as modern_open.rs `SIG`.
pub const SIG: [(u32, u32); 24] = [
	(0x27bd0000, 0xffff0000),
	(0x3c040000, 0xffff0000),
	(0x8c840000, 0xffff0000),
	(0xffb00000, 0xffff0000),
	(0x24020000, 0xffff0000),
	(0xffb10000, 0xffff0000),
	(0xffb20000, 0xffff0000),
	(0xffb30000, 0xffff0000),
	(0xffb40000, 0xffff0000),
	(0xffbf0000, 0xffff0000),
	(0xe7b70000, 0xffff0000),
	(0xe7b60000, 0xffff0000),
	(0xe7b50000, 0xffff0000),
	(0x1082000c, 0xffffffff),
	(0xe7b40000, 0xffff0000),
	(0x24020000, 0xffff0000),
	(0x10820009, 0xffffffff),
	(0x24020000, 0xffff0000),
	(0x10820007, 0xffffffff),
	(0x24020000, 0xffff0000),
	(0x10820005, 0xffffffff),
	(0x24020000, 0xffff0000),
	(0x10820003, 0xffffffff),
	(0x24020000, 0xffff0000),
];
/// The first row key of every root row table [C].
pub const ROW_KEY0: u32 = 0xd000c;
pub const ROW_SIZE: u32 = 20;
/// Text ids of the two anchor records.
pub const ANCHOR_IDS: (u32, u32) = (0x102, 0x103);
/// Where the text table can be [C: 0x1a70c00..0x1c42e30 seen].
pub const TEXT_RANGE: (u32, u32) = (0x10_0000, 0x200_0000);
const QUICK_WORDS: usize = 4;
/// Fields between two searches while something is missing.
pub const RESCAN_FIELDS: u64 = 25;
/// Handler scans per code load (as modern_open.rs).
pub const MAX_TRIES: u32 = 40;

#[inline]
pub fn rd(ram: &[u8], a: u32) -> Option<u32> {
	let a = a as usize;
	ram.get(a..a + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

pub(crate) fn sig_at(ram: &[u8], a: u32, n: usize) -> bool {
	SIG.iter().take(n).enumerate().all(|(i, &(v, m))| rd(ram, a + 4 * i as u32).is_some_and(|w| w & m == v))
}

/// Every address in `ranges` where the whole root signature matches.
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

/// The page records of handler `h` in `range` ([r+4] = h, [r+0x18] = 1), kept by modern_open.rs `pool_of`.
pub fn find_records(ram: &[u8], h: u32, range: (u32, u32)) -> Vec<u32> {
	let (lo, hi) = ((range.0 & !3) as usize, (range.1 as usize).min(ram.len()));
	let mut all = Vec::new();
	if hi >= lo + 0x1c {
		for (i, w) in ram[lo + 4..hi - 0x18].chunks_exact(4).enumerate() {
			if u32::from_le_bytes([w[0], w[1], w[2], w[3]]) == h {
				let r = (lo + 4 * i) as u32;
				if rd(ram, r + 0x18) == Some(1) {
					all.push(r);
				}
			}
		}
	}
	crate::modern_open::pool_of(&all)
}

// The pointer selects one of three consecutive position pairs preceding W.
// A mission prepends End Challenge and uses the second pair. Validate the
// complete row sequence instead of guessing the page from the level.
fn root_anchor(w: u32, back: u32) -> bool {
	matches!(w.checked_sub(back), Some(0x18 | 0x10 | 8))
}

/// The root widget at `w`: (row table, cursor, rows) when its shape holds.
pub fn widget_at(ram: &[u8], w: u32) -> Option<(u32, u32, u32)> {
	let (t, back, cur, n) = (rd(ram, w)?, rd(ram, w + 4)?, rd(ram, w + 8)?, rd(ram, w + 12)?);
	let ok = root_anchor(w, back) && matches!(n, 8 | 9) && cur < n && (0x10_0000..0x200_0000).contains(&t)
		&& (0..n).all(|i| rd(ram, t + i * ROW_SIZE) == Some(ROW_KEY0 + i));
	ok.then_some((t, cur, n))
}

/// The first root widget in `range`.
pub fn find_widget(ram: &[u8], range: (u32, u32)) -> Option<u32> {
	let (lo, hi) = ((range.0 & !3) as usize, (range.1 as usize).min(ram.len()));
	if hi < lo + 16 {
		return None;
	}
	ram[lo + 4..hi - 8].chunks_exact(4).enumerate().find_map(|(i, b)| {
		let w = (lo + 4 * i) as u32;
		(root_anchor(w, u32::from_le_bytes([b[0], b[1], b[2], b[3]])) && widget_at(ram, w).is_some()).then_some(w)
	})
}

/// One root row: its text id and whether retail lets it be picked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
	pub text: u32,
	pub live: bool,
}

/// The `n` rows of the table at `t`.
pub fn rows(ram: &[u8], t: u32, n: u32) -> Vec<Row> {
	(0..n).filter_map(|i| Some(Row { text: rd(ram, t + ROW_SIZE * i + 4)?, live: rd(ram, t + ROW_SIZE * i + 8)? != 0 })).collect()
}

fn text_rec_ok(ram: &[u8], a: u32) -> bool {
	rd(ram, a + 8) == Some(u32::MAX) && rd(ram, a).is_some_and(|p| (0x10_0000..0x200_0000).contains(&(p & 0x1ff_ffff)))
}

/// The anchor record (id 0x102 followed by 0x103) in `range`.
pub fn find_text_anchor(ram: &[u8], range: (u32, u32)) -> Option<u32> {
	let (lo, hi) = ((range.0 & !3) as usize, (range.1 as usize).min(ram.len()));
	if hi < lo + 40 {
		return None;
	}
	ram[lo + 4..hi - 32].chunks_exact(4).enumerate().find_map(|(i, b)| {
		let a = (lo + 4 * i) as u32;
		(u32::from_le_bytes([b[0], b[1], b[2], b[3]]) == ANCHOR_IDS.0 && rd(ram, a + 20) == Some(ANCHOR_IDS.1) && text_rec_ok(ram, a) && text_rec_ok(ram, a + 16)).then_some(a)
	})
}

/// The text table around `anchor`: (first record, records).
pub fn text_table(ram: &[u8], anchor: u32) -> (u32, u32) {
	let (mut s, mut e) = (anchor, anchor);
	while s >= 16 && text_rec_ok(ram, s - 16) {
		s -= 16;
	}
	while text_rec_ok(ram, e + 16) {
		e += 16;
	}
	(s, (e - s) / 16 + 1)
}

/// A game string as the PC font shows it: printable bytes, R&C2's font glyph bytes, control bytes dropped; trimmed.
pub fn decode(bytes: &[u8]) -> String {
	// [b31 LA] The PAL text bank writes an accented letter as 0x80 + a code byte (l10n::accent). [b73 M2] One reader with
	// l10n::text (`l10n::chars`): a run of 0x01 (the bank's sentence break) is a space (the Weapons page joined "enabledThe").
	crate::l10n::chars(bytes, true).trim().to_string()
}

/// The text of `id` in the table (`start`, `n`).
pub fn text(ram: &[u8], start: u32, n: u32, id: u32) -> Option<String> {
	let a = (0..n).map(|k| start + 16 * k).find(|&a| rd(ram, a + 4) == Some(id))?;
	let p = rd(ram,a)? as usize;
	if p < 0x10_0000 || p >= ram.len() { return None; }
	let s = decode(ram.get(p..(p + 64).min(ram.len()))?);
	(!s.is_empty()).then_some(s)
}

/// What the modern root shows this field.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Facts {
	pub cur: usize,
	pub rows: Vec<Row>,
	/// The game's text per row (None: not found, the page shows the PC word).
	pub texts: Vec<Option<String>>,
	pub level: u32,
	pub site: Option<String>,
	pub bolts: u32,
}

/// The cached finding: handler, record, widget, text table.
#[derive(Default)]
pub struct Finder {
	handler: u32,
	records: Vec<u32>,
	widget: u32,
	texts: Option<(u32, u32, u32)>,
	handler_scan: Option<u64>,
	record_scan: Option<u64>,
	widget_scan: Option<u64>,
	text_scan: Option<u64>,
	r#gen: u64,
	tries: u32,
	/// The texts of the last facts (rows' ids + table) so a field without change does not walk the table.
	cache: Option<(Vec<u32>, u32, Vec<Option<String>>)>,
}

fn due(last: Option<u64>, field: u64, every: u64) -> bool {
	last.is_none_or(|l| field < l || field >= l + every)
}

impl Finder {
	/// Whether the root is the page shown (finding the handler and its record on the way).
	pub fn up(&mut self, ram: &[u8], field: u64, code_gen: u64) -> bool {
		if code_gen != self.r#gen {
			self.r#gen = code_gen;
			self.cache = None;
			self.texts = None;
			self.text_scan = None;
			self.tries = 0;
			self.handler_scan = None;
		}
		if self.handler == 0 || !sig_at(ram, self.handler, QUICK_WORDS) {
			self.handler = 0;
			self.records.clear();
			if self.tries >= MAX_TRIES || !due(self.handler_scan, field, RESCAN_FIELDS) {
				return false;
			}
			self.tries += 1;
			self.handler_scan = Some(field);
			// Level 35 holds two copies: the one with a record wins, else the first.
			let hs = scan_sig(ram, &crate::modern_open::CODE_RANGES);
			let Some(&first) = hs.first() else { return false };
			self.handler = hs.iter().copied().find(|&h| !find_records(ram, h, crate::modern_open::RECORD_RANGE).is_empty()).unwrap_or(first);
			self.tries = 0;
		}
		if self.records.is_empty() || !self.records.iter().all(|&r| rd(ram, r + 4) == Some(self.handler)) {
			self.records.clear();
			if !due(self.record_scan, field, RESCAN_FIELDS) {
				return false;
			}
			self.record_scan = Some(field);
			self.records = find_records(ram, self.handler, crate::modern_open::RECORD_RANGE);
		}
		self.records.iter().any(|&r| rd(ram, r) == Some(1))
	}

	/// The root's facts (call only while `up`).
	/// [b21 M] The top page of the pause stack is the root's record while the records are not found yet (the level's first pause
	/// allocates it in the Start field; the 25-field record rescan missed the opening for up to 19 fields): take it at once.
	pub fn adopt(&mut self, ram: &[u8], top: u32) {
		if self.handler != 0 && self.records.is_empty() && top != 0 && rd(ram, top + 4) == Some(self.handler) && rd(ram, top + 0x18) == Some(1) {
			self.records = vec![top];
		}
	}

	/// The root record is active (+0 = 1).
	pub fn active(&self, ram: &[u8]) -> bool {
		self.records.iter().any(|&r| rd(ram, r) == Some(1))
	}

	/// The root handler found (0 = none).
	pub fn handler(&self) -> u32 {
		self.handler
	}

	/// The root's facts (the root up, or [b21 M] a picture the modern root owns: the widget keeps the last cursor).
	pub fn facts(&mut self, ram: &[u8], field: u64) -> Option<Facts> {
		if self.widget == 0 || widget_at(ram, self.widget).is_none() {
			self.widget = 0;
			if !due(self.widget_scan, field, 5) {
				return None;
			}
			self.widget_scan = Some(field);
			self.widget = find_widget(ram, crate::modern_open::RECORD_RANGE)?;
		}
		let (t, cur, n) = widget_at(ram, self.widget)?;
		let rows = rows(ram, t, n);
		let live = crate::menu_sites::text_bank(ram,self.handler);
		if live.is_none() && self.texts.is_none_or(|(a, _, _)| rd(ram, a + 4) != Some(ANCHOR_IDS.0) || !text_rec_ok(ram, a)) {
			self.texts = None;
			if due(self.text_scan, field, RESCAN_FIELDS) {
				self.text_scan = Some(field);
				self.texts = find_text_anchor(ram, TEXT_RANGE).map(|a| {
					let (s, n) = text_table(ram, a);
					(a, s, n)
				});
			}
		}
		let ids: Vec<u32> = rows.iter().map(|r| r.text).collect();
		let bank = live.or_else(|| self.texts.map(|(_,s,n)| (s,n)));
		let start = bank.map_or(0, |(s, _)| s);
		let texts = match &self.cache {
			Some((i, s, tx)) if *i == ids && *s == start => tx.clone(),
			_ => {
				let tx: Vec<Option<String>> = ids.iter().map(|&id| bank.and_then(|(s, n)| text(ram, s, n, id))).collect();
				self.cache = Some((ids, start, tx.clone()));
				tx
			}
		};
		let level = rd(ram, crate::addrs::CUR_LEVEL).unwrap_or(0);
		let site = crate::sk_desc::Tables::read(ram,self.handler).and_then(|t|t.location(ram,level));
		Some(Facts { cur: cur as usize, rows, texts, bolts: rd(ram, crate::modern2_vendor::BOLTS).unwrap_or_default(), level, site })
	}
}

/// The pulses that bring the game's cursor to a row (and pick it): two fields pressed, two released, so every press is a new edge
/// (R&C2's `Drive`). The cursor is not assumed to wrap: it walks the straight way, and gives up after `n + 2` presses.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Drive {
	pub target: Option<usize>,
	pub confirm: bool,
	pub back: bool,
	phase: u8,
	held: u16,
	walked: u8,
}

impl Drive {
	/// A new request (replaces the one running).
	pub fn request(&mut self, target: Option<usize>, confirm: bool, back: bool) {
		*self = Drive { target, confirm, back, ..Default::default() };
	}

	pub fn idle(&self) -> bool {
		self.target.is_none() && !self.back && self.phase == 0
	}

	/// One field: the menu buttons to press. `cur` = the game's row, `n` = rows.
	pub fn step(&mut self, cur: usize, n: usize) -> u16 {
		if self.phase == 0 {
			self.held = self.next(cur, n);
			if self.held == 0 {
				return 0;
			}
		}
		let out = if self.phase < 2 { self.held } else { 0 };
		self.phase = (self.phase + 1) % 4;
		if self.phase == 0 && self.held & (CROSS | TRIANGLE) != 0 {
			(self.confirm, self.back, self.target) = (false, false, None);
		}
		out
	}

	fn next(&mut self, cur: usize, n: usize) -> u16 {
		if self.back {
			return TRIANGLE;
		}
		let Some(t) = self.target.filter(|&t| t < n) else {
			self.target = None;
			return 0;
		};
		if t != cur {
			if self.walked as usize >= n + 2 {
				(self.target, self.confirm, self.walked) = (None, false, 0);
				return 0;
			}
			self.walked = self.walked.saturating_add(1);
			return if t > cur { DOWN } else { UP };
		}
		if self.confirm {
			return CROSS;
		}
		self.target = None;
		0
	}
}

struct State {
	finder: Finder,
	/// [b34 NM2] the native root: our cursor; picks / backs are the game's own code (nm2_pause.rs hand). No Drive.
	root: crate::nm2_pause::Root,
	seq: u32,
	/// [b21 M] The pause stack and the pictures the modern root owns (pause_stack.rs).
	stack: stack::Finder,
	own: stack::Own,
	last: stack::LastTab,
}

#[path = "pause_stack.rs"]
pub mod stack;

/// [b21 M] Per field: the picture drawn from the state before it belongs to the modern root (`owned_picture`).
static RING: Mutex<Option<stack::Ring>> = Mutex::new(None);
static OWNED_NOW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

static STATE: Mutex<Option<State>> = Mutex::new(None);
static FACTS: Mutex<Option<(Facts, bool, Option<String>)>> = Mutex::new(None);
static REQ: Mutex<Option<(u32, crate::nm2_pause::Ask)>> = Mutex::new(None);
static SEQ: AtomicU32 = AtomicU32::new(0);
static ROOT_UP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// [P90 UI] The root row (text id) of the tab page on top; None: another page.
fn tab_id(ram: &[u8], top: u32, root_h: u32, missions: bool, options: bool) -> Option<u32> {
	use crate::modern2_grid::Kind;
	if missions || options {
		return Some(if missions { 0x174 } else { 0x107 });
	}
	let grid = crate::modern2_grid::page_kind(ram, top, root_h).map(|k| match k {
		Kind::Weapons => 0x102,
		Kind::Gadgets => 0x103,
		Kind::Quick => 0x104,
		Kind::Items => 0x105,
	});
	grid.or_else(|| crate::modern2_help::kind_of(ram, top, root_h).map(|k| k.tab_id()))
}

fn dispatch_root_action(a: crate::nm2_pause::Act, classic: bool, rows: usize) {
	use crate::nm2_pause as np;
	use rac_engine::ui::kit::pause_tabs::Extra;
	let extra = match a {
		np::Act::Row(i) if classic && i as usize == rows => Some(Extra::Pc),
		np::Act::Row(i) => Extra::at(i as usize, rows),
		_ => None,
	};
	match extra {
		Some(Extra::Pc) => crate::modern_open::request_from_root(),
		Some(Extra::Achievements) => rac_engine::achievements::open(),
		None => np::queue(a),
	}
}

/// Game thread, once per field after the PC Options door (modern_open.rs `field`): finds the root, publishes its facts while the
/// root is up and the style redraws it, and adds the drive's pulses to the game's pad. `shut`: the PC page holds the pad (no drive).
/// [b21 M] Also classes the pause page from the stack's top and notes whether the picture drawn from this field's state belongs to
/// the modern root (the opening / closing dims, the root while it closes or hands over to a sub page). Returns (root up, Square reserved by the retail code reader).
pub fn field(ram: &[u8], field: u64, code_gen: u64, style: crate::modern2_style::Style, shut: bool, buttons: &mut u16, sticks:&mut [u8;4], native:bool, options:&mut crate::modern_open::Finder) -> (bool, bool) {
	let mut saber_square = false;
	let modern = style.modern();
	crate::l10n::sample(ram); // [b31 L10N] the game language for the Modern pages
	let before_eat = *buttons;
	crate::nm2_pause::eat(buttons); // [b34 NM2] a press a native page took stays eaten until released
	crate::comic_pause::field(ram,field,native && modern,shut,buttons,sticks);
	let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
	let st = g.get_or_insert_with(|| State { finder: Finder::default(), root: Default::default(), seq: 0, stack: stack::Finder::default(), own: stack::Own::default(), last: Default::default() });
	let mut up = st.finder.up(ram, field, code_gen);
	let top = draw::live_top(ram).or_else(|| st.stack.top(ram, field, code_gen));
	if let Some(t) = top {
		st.finder.adopt(ram, t);
		up = up || st.finder.active(ram);
	}
	crate::cue_keys::field(ram, field, st.finder.handler(), !shut && !up);
	let hs = st.stack.handlers(ram, st.finder.handler());
	let class = stack::class(ram, top, up, hs);
	// [b23 P1] The Options page (retail Options record active, or the top page while it opens / closes) is the modern Options list's.
	options.sample(ram, field, top);
	let oh = crate::modern_open::options_handler();
	let top_opts = oh != 0 && top.is_some_and(|t| t != 0 && rd(ram, t + 4) == Some(oh));
	let opt = crate::modern2_optlist::field(ram, field, top_opts, modern, shut, buttons);
	let av = crate::modern2_audio::field(ram, field, top.unwrap_or(0), st.finder.handler(), modern, shut, buttons); // [b23 P1] Audio / Visual
	let hp = crate::modern2_help::field(ram, field, top.unwrap_or(0), st.finder.handler(), modern, shut, buttons); // [b23 P2] Help / Special
	let gr = crate::modern2_grid::field(ram, field, top.unwrap_or(0), st.finder.handler(), modern, shut, buttons); // [b23 P2c] Weapons grid
	crate::story_menu::card::field(ram,field,top.unwrap_or(0),st.finder.handler(),modern && !shut,before_eat,buttons);
	let sv = crate::modern2_save::field(ram, field, top.unwrap_or(0), st.finder.handler(), modern, shut, buttons); // [b25 P1b] Save / Load
	let ms = crate::modern2_ms::field(ram, field, top.unwrap_or(0), st.finder.handler(), modern, shut, buttons); // [b26 P2f] Missions
	let ct = crate::modern2_ctl::field(ram, field, top.unwrap_or(0), st.finder.handler(), modern, shut, buttons); // [b26 P2f] Controls / Camera
	let sp = crate::modern2_sp::field(ram, field, top.unwrap_or(0), st.finder.handler(), modern, shut, buttons); // [b28 P2i] Moves / Skill Points
	// [UI-M] The title reader still runs, but it does not authorize skips.
	crate::modern2_title::field(ram, field, modern && crate::modern2_title::enabled(), buttons); // [b27 P2g] title screen (front end)
	let story = crate::story_menu::field(ram, field, top.unwrap_or(0), st.finder.handler(), modern && native, shut, buttons);
	let battle = crate::battle_menu::field(ram, field, top.unwrap_or(0), modern, shut, buttons);
	// Only these pages take L2/R2 to change tabs. The map, nested
	// dialogs and PC pages keep their own keyboard contexts.
	let tabs = native && modern && !shut && (gr || ms || hp || (opt && top_opts));
	let quick = gr && crate::modern2_grid::page_kind(ram, top.unwrap_or(0), st.finder.handler()) == Some(crate::modern2_grid::Kind::Quick);
	crate::branch_keys::publish(tabs, quick);
	st.last.field(up, top.unwrap_or(0), if modern { tab_id(ram, top.unwrap_or(0), st.finder.handler(), ms, top_opts) } else { None });
	let handled = opt || av || hp || gr || sv || ms || ct || sp || story!=crate::story_menu::Coverage::None || battle || crate::comic_pause::active();
	// Cropped pages own their transitions but need the current overlay. The
	// host otherwise discards both source planes before drawing the UI.
	let owned = st.own.page(class, handled) && story!=crate::story_menu::Coverage::Crop;
	// [b73 M, R3-OLD-UI] A retail pause page that no modern reader claims this field (the window shows retail's own page unless
	// host/screens.rs `guard` covers a short run): name its handler once per handler (the real misses; modern2_grid.rs no longer
	// logs every non-grid page).
	if modern && !shut && class == stack::Class::Sub && !handled {
		if let Some(h) = top.and_then(|t| rd(ram, t + 4)) {
			let d = h.wrapping_sub(st.finder.handler());
			crate::modern_open::note_fallback("pause-page", &format!("handler {h:#x} (root+{d:#x}): retail page, no modern reader"));
		}
	}
	// [UI-M] With the gate on, the live dispatcher owns the picture token.
	if !modern || !draw::enabled() {
		RING.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Default::default).put(field, owned);
	}
	OWNED_NOW.store(owned, Ordering::Relaxed);
	// The opener can arrive before retail allocates the widget. Retry at the
	// root edge instead of spending five fields waiting for a failed scan.
	if !ROOT_UP.swap(up, Ordering::Relaxed) && up {
		st.finder.widget_scan = None;
	}
	if style == crate::modern2_style::Style::Modern3 { crate::orbit::capture_suit(ram,up,st.finder.handler()); }
	PAUSED.store(up || crate::comic_pause::active() || top.is_some_and(|t| t != 0), Ordering::Relaxed);
	FIELD.store(field, Ordering::Relaxed);

	// [b34 NM2] The root is NATIVE: our own cursor and ticks; the root's pad bits never reach retail; a pick / back is the game's own
	// code called from inside its root input handler (nm2_pause.rs). No pad pulses.
	// [b35 NM3] native only while the root's input handler carries our hand (else retail keeps its input: no dead page)
	let hooked = crate::nm3_hand::hooked(st.finder.handler().wrapping_add(crate::nm2_pause::INPUT_OFF));
	// The Classic row exists only in host space. A missing input hook
	// leaves the original list completely in charge.
	let classic = style.pc_row() && up && hooked;
	let mut facts = (classic || (up || owned) && modern).then(|| st.finder.facts(ram, field)).flatten();
	let mut asking = false;
	if let Some(f) = facts.as_mut().filter(|_| !shut && up && hooked) {
		use crate::nm2_pause::{self as np, Ask};
		np::set_up(true);
		crate::nm1_hush::hold(2);
		let mut ask = crate::modern2_optlist::take_tab().filter(|_| modern).map(|t| Ask::Row(t, true));
		if let Some((seq, request)) = REQ.lock().unwrap_or_else(|e| e.into_inner()).take() {
			if seq != st.seq {
				st.seq = seq;
				ask = ask.or(Some(request));
			}
		}
		let busy = np::pending();
		let ask = ask.filter(|_| !busy);
		asking = f.rows.first().is_some_and(|r| r.text == 0x1663)
			&& np::challenge::up(ram, st.finder.handler() + np::INPUT_OFF, st.finder.widget);
		let act = if let Some(eat) = rac_engine::ui::kit::ach_page::pad::field(!asking, *buttons, *sticks, TRIANGLE | 0x20 | np::START) {
			np::hold_eat(eat);
			*buttons = 0;
			*sticks = [0x80; 4];
			None
		} else if asking {
			st.root.question(buttons, ask)
		} else {
			// Only actual pad input can reach the code reader, before the
			// Classic menu translates stick movement to cursor steps.
			let pass = if !busy && ask.is_none() && st.root.up {
				crate::cheats::saber::pass(ram, st.finder.handler(), st.finder.widget, *buttons)
			} else { 0 };
			let mut on: Vec<bool> = f.rows.iter().map(|r| r.live).collect();
			if classic {
				on.push(true);
				if sticks[3] < 48 { *buttons |= UP; }
				if sticks[3] > 208 { *buttons |= DOWN; }
				*sticks = [0x80; 4];
			} else {
				on.extend(rac_engine::ui::kit::pause_tabs::ORDER.map(|t|
					t == rac_engine::ui::kit::pause_tabs::Extra::Pc || crate::ach::enabled()));
			}
			if st.root.sel >= on.len() { st.root.sel = f.cur; }
			if !st.root.up && let Some(i) = st.last.take(f.rows.iter().map(|r| r.text)) { f.cur = i; } // [P90 UI]
			let a = st.root.field(&on, f.cur, buttons, ask, crate::nm1_hush::tick);
			if a.is_none() && pass != 0 {
				*buttons |= pass;
				saber_square = pass == crate::modern_open::SQUARE;
				if saber_square { np::hold_eat(pass); }
			}
			f.cur = st.root.sel;
			a
		};
		if let Some(a) = act.filter(|_| !busy) {
			dispatch_root_action(a, classic, f.rows.len());
		}
	} else {
		st.root = Default::default();
		crate::nm2_pause::set_up(false);
		REQ.lock().unwrap_or_else(|e| e.into_inner()).take();
	}
    crate::c09_menu::capture(ram, field, st.finder.handler(), facts.as_ref().filter(|_| !shut && up && hooked), asking);
	*FACTS.lock().unwrap_or_else(|e| e.into_inner()) = facts.map(|f| {
		let question = if asking && draw::enabled() {
			draw::active_bank(ram).and_then(|(a, n)| text(ram, a, n, 0x1031))
		} else { None };
		(f, asking, question)
	});
	// The stack reader describes the submitted picture. A later paint may
	// already be building the next page, and can still refuse its own skip.
	draw::sample(ram, battle, owned && (matches!(class, stack::Class::Root |
		stack::Class::Trans | stack::Class::None) || gr || ms || hp || opt));
	(up, saber_square) // keep the mouse free even while the dialog owns input
}

static FIELD: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The newest field the game thread ran (the window's test feed counts in it).
pub(crate) fn strict_root(ram:&[u8],handler:u32,pic:u64)->Option<Facts> {
    let mut reader=Finder{handler,..Default::default()};
    reader.facts(ram,pic)
}

pub fn field_now() -> u64 {
	FIELD.load(Ordering::Relaxed)
}

/// [b33 OM2] Any pause page is up (the stack's top page is not 0, or the root is active), newest field.
pub fn paused() -> bool {
	PAUSED.load(Ordering::Relaxed)
}

static PAUSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The retail pause root is the page shown (newest field).
pub fn up() -> bool {
	ROOT_UP.load(Ordering::Relaxed)
}

/// [UI-M] [b21 M] Window thread: the picture of GS field `pic` (drawn from the state before field `pic - 1`) belongs to the modern root:
/// the retail pause drawing is left out of it. Only the legacy path guesses on a ring miss.
pub fn owned_picture(pic: u64) -> bool {
	let ring = RING.lock().unwrap_or_else(|e| e.into_inner());
	ring.as_ref().and_then(|r| r.get(pic.wrapping_sub(1))).unwrap_or_else(|| {
		if draw::enabled() && crate::modern2_style::style().modern() { return false; }
		OWNED_NOW.load(Ordering::Relaxed)
	})
}

/// Window thread: the newest field's facts (None: no modern root this field).
pub fn facts() -> Option<Facts> {
	screen_facts().map(|(f, _)| f)
}

/// Only an active root without a confirmation can lend input to another page.
pub fn ready_for_extra() -> bool {
	crate::nm2_pause::ready() && FACTS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|(_, asking, _)| !asking)
}

/// Read the root and dialog in one snapshot so mouse hit testing follows the picture.
pub fn screen_facts() -> Option<(Facts, bool)> {
	root_dialog().map(|(f, asking, _)| (f, asking))
}

pub(crate) fn root_dialog() -> Option<(Facts, bool, Option<String>)> {
	FACTS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Window thread: bring the game's cursor to `row` (`confirm`: and pick it); `back`: back out of the pause.
pub fn request(row: Option<usize>, confirm: bool, back: bool) {
	use crate::nm2_pause::Ask;
	if back {
		send(Ask::Back);
	} else if let Some(i) = row {
		send(Ask::Row(i, confirm));
	}
}

pub fn answer(yes: bool) {
	send(crate::nm2_pause::Ask::Answer(yes));
}

fn send(ask: crate::nm2_pause::Ask) {
	let seq = SEQ.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
	let mut pending = REQ.lock().unwrap_or_else(|e| e.into_inner());
	post(&mut pending, seq, ask, |r| matches!(r, crate::nm2_pause::Ask::Row(_, false)));
}

/// A redraw can produce multiple window events before the next game field.
/// Coalesce motion, but never let a trailing hover erase a click or Back.
pub(crate) fn post<T>(slot: &mut Option<(u32, T)>, seq: u32, next: T, motion: impl Fn(&T) -> bool) {
	if motion(&next) && slot.as_ref().is_some_and(|(_, prev)| !motion(prev)) { return; }
	*slot = Some((seq, next));
}

#[cfg(test)]
#[path = "pause_root_tests.rs"]
mod tests;

// [UI-M] PAL draw entries and the game-thread claim for this step.
// Keep this beside the readers so the dispatch hand never has to lock their state.
pub(crate) mod draw {
	use super::{rd, stack, RING};
	use ee_oracle::cpu::Cpu;
	use rac_engine::draw_gate::{self, Row};
	use std::{cell::Cell, sync::{Mutex, OnceLock}};

	pub fn enabled() -> bool {
		crate::retail_ui::active() || configured() && crate::modern2_style::orbit()
			&& crate::modern2_style::style() == crate::modern2_style::Style::Modern3
	}

	pub fn configured() -> bool {
        if crate::retail_ui::active() { return true; }
		static ON: OnceLock<bool> = OnceLock::new();
		*ON.get_or_init(|| std::env::var("RAC3_UI_DRAW_GATE").is_ok_and(|v| v == "1"))
	}

	include!("menu_gate.rs");

	static RETAIL: Mutex<Option<stack::Ring>> = Mutex::new(None);

	fn record(field: u64, pause: bool, retail: bool) {
		RING.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Default::default).put(field, pause);
		RETAIL.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Default::default).put(field, retail);
	}

	pub fn retail_picture(pic: u64) -> bool {
        if crate::retail_ui::locked(pic) {return false}
		RETAIL.lock().unwrap_or_else(|e| e.into_inner()).as_ref()
			.and_then(|r| r.get(pic.wrapping_sub(1))).unwrap_or(false)
	}

	// Mirror the stack stores of the panel wrapper so the next box still has its arguments.
	pub(crate) fn world_args(c: &mut Cpu) {
		let sp = (c.g(29) as u32).wrapping_sub(0x50);
		for (reg, off) in [(16, 0x20), (17, 0x30), (31, 0x40)] {
			c.mem.wr128(sp + off, c.r[reg]);
		}
		let hi = c.mem.rd32(c.pc + 4) << 16;
		let lo = c.mem.rd32(c.pc + 8) as i16 as i32 as u32;
		if c.mem.rd32(hi.wrapping_add(lo)) != 0 {
			let arg = c.g(11) as u32;
			let word = c.mem.rd32(sp + 0x50);
			let byte = c.mem.rd8(sp + 0x58);
			c.mem.wr32(sp, arg);
			c.mem.wr32(sp + 8, word);
			c.mem.wr32(sp + 0x10, byte as u32);
		}
	}

	// Preserve the final six font stores (L1 40fb70, front 38e530).
	fn box_font(c: &mut Cpu) {
		let gp = c.g(28) as u32;
		let read = |a| word(&c.mem.ram, a);
		let at_gp = |a| gp.wrapping_add(crate::nm2_pause::imm(read(a)));
		let (call, index) = if read(c.pc) == 0x27bdffb0 {
			if read(at_gp(c.pc+4)) == 1 { return; }
			(c.pc + 0x1c, 1u32)
		} else {
			let draw = if c.pc == 0x3b82e8 {
				if read(crate::nm1_slots::BOX) == 0 { return; }
				0x3b8390
			} else { c.pc };
			let msg = read(crate::nm1_native::MSG_W);
			(draw + 0x30, u32::from(matches!(msg, 3..=10 | 12..=17 | 19..=27 | 29..=33)))
		};
		let f = crate::nm3_hand::jal_of(&read, call);
		let a = crate::nm3_hand::hi_lo(&read, f+0x34, f+0x48) + index*64;
		let b = crate::nm3_hand::hi_lo(&read, f+0x2c, f+0x38) + index*64;
		let dst = [at_gp(f+0x68), at_gp(f+0x6c), at_gp(f+0x74)];
		for i in 0..3 {
			let value = c.mem.rd32(0x1d55d0 + 8*i + index*4);
			c.mem.wr32(0x1d55c0 + 4*i, value);
		}
		for (ptr, value) in dst.into_iter().zip([a, b, index]) { c.mem.wr32(ptr, value); }
	}

	type Span = (u32, u64);
	fn leaf(rows: &mut Vec<Row>, (entry, hash): Span, len: u32, from: Option<u32>, kind: &'static str) {
		let logic: Option<fn(&mut Cpu)> = match kind {
			"front-box" | "pause-box" => Some(box_font),
			_ => None,
		};
		rows.push(Row { entry, len, hash, from, kind, owned, logic });
	}

	pub fn register() {
		let mut rows = Vec::new();
		crate::retail_ui::register(&mut rows);
		if configured() || crate::retail_ui::requested() {
			menu_rows(&mut rows);
			crate::orbit_passage::register(&mut rows);
			crate::orbit_c13::register(&mut rows, owned);
			crate::orbit_c11::museum::register(&mut rows, owned);
		}
		if crate::native_hud::enabled() || crate::retail_ui::requested() {
			for &(entry, hash) in crate::native_hud::PAINT {
				rows.push(Row { entry, hash, len: 0xe4, from: Some(entry - 0x778),
					kind: "hud-group", owned: crate::native_hud::owned, logic: None });
			}
            use crate::native_hud::{sites,owned,review};
            if review::REVIEW {
                for &(entry,len,hash,ra) in review::OBSERVE {
                    rows.push(Row {entry,hash,len,from:Some(ra),kind:"hud-observe",owned,logic:None});
                }
            }
            for &(_, entry, hash) in sites::COMIC {
                rows.push(Row { entry, hash, len: 0xe4, from: Some(entry-0x778),
                    kind: "hud-group", owned, logic: None });
            }
            for &(_, entry, hash) in sites::MESSAGE {
                // A page may already own the same PAL message paint.
                if rows.iter().any(|r| r.entry == entry && r.hash == hash && r.from == Some(entry+0x6bc)) {
                    continue;
                }
                rows.push(Row { entry, hash, len: 0x634, from: Some(entry+0x6bc),
                    kind: "hud-notice", owned, logic: None });
            }
            for &(_, entry, len, hash) in sites::GRAPHIC {
                rows.push(Row { entry, hash, len, from: Some(entry-0x3970-0x778),
                    kind: "hud-boss", owned, logic: None });
            }
		}
		if !rows.is_empty() { draw_gate::register(rows); }
	}

	fn menu_rows(rows: &mut Vec<Row>) {
		leaf(rows, (0x38fdf8, 0x323a5b73ce78337b), 0x970, Some(0x382320), "c11-demo");
		leaf(rows, (0x3ee038, 0x0fee3e7e0b24a937), 0x70, Some(0x3e652c), "front-tree");
		leaf(rows, (0x3b82e8, 0xcf7c35910a6183cb), 0x4c, None, "front-box");
		leaf(rows, (0x3b9c58, 0x05b5980fdaadfc09), 0x1ec, None, "front-box");
		// [UI-M] 3e17b8 is a recgen boundary. The mixed body starts at
		// 3e17d0. Leave the switch, string assembly, writes and timers live.
		leaf(rows, (0x38b200, 0x1b60d127762734ba), 0x10c, Some(0x3e1824), "front-modal");
		rows.push(Row { entry: 0x3af7c0, hash: 0xae8dde0cce8d0cb0, len: 0x8c,
			from: Some(0x3e2524), kind: "front-modal", owned, logic: Some(world_args) });
		for &(entry, len, hash, weapon, armor) in SHOP_BARS {
			for ra in [weapon, weapon + 0x70] { leaf(rows, (entry,hash), len, Some(ra), "shop-offer"); }
			for ra in [armor, armor + 0x78] { leaf(rows, (entry,hash), len, Some(ra), "shop-armor"); }
		}
		for &(entry, len, hash, kind, callers) in PAINTS {
			for &ra in callers {
				leaf(rows, (entry, hash), len, Some(ra), kind);
			}
		}
		for &(pass, widget, backdrop, prompt, message, text, dim, panel, world, sub, special) in PAL {
			leaf(rows, widget, 0x70, Some(pass + 0xac), "page-tree");
			leaf(rows, backdrop, 0x60, None, "pause-backdrop");
			leaf(rows, prompt, 0x1f0, None, "pause-box");
			leaf(rows, message, 0x458, None, "pause-box");
			leaf(rows, text, 0x240, None, "pause-text");
			leaf(rows, dim, 0x10c, Some(sub + 0x38), "pause-dim");
			leaf(rows, dim, 0x10c, Some(special + 0xcc), "pause-dim");
			leaf(rows, dim, 0x10c, Some(world + 0x54), "world-dim");
			rows.push(Row { entry: panel.0, hash: panel.1, len: 0x8c, from: Some(world + 0xd54),
				kind: "world-box", owned, logic: Some(world_args) });
		}
		// Multiplayer overlay has the tree, but lacks these single-player callers.
		leaf(rows, MP_WIDGET, 0x70, Some(0x60f64c), "page-tree");
	}

	// PAL function spans verified against the disc records and PAL recompiler bounds.
	// Addresses are per overlay. Hash = rec::hash over all little-endian words.
	// (pass, widget, backdrop, prompt, message, text, dim, panel, world, sub, special)
	type Overlay = (u32, Span, Span, Span, Span, Span, Span, Span, u32, u32, u32);
	const PAL: &[Overlay] = &[
		(0x515090, (0x51d588, 0x752969d60eaf7a57), (0x47e4c0, 0x052a5eee66a07a48), (0x4982e0, 0x81c995508ab17445), // level 1
		 (0x4825e0, 0xdddecda0eb75dc29), (0x4968c0, 0x9c6b76d5ed15cf9b), (0x4059c8, 0x32b21692e2b2c3c8), (0x436150, 0x9fdc87b19e62d6f4),
		 0x415f88, 0x482538, 0x496788),
		(0x4e5700, (0x4edbc0, 0x14b9d19cff2c054b), (0x454bc8, 0x20bef7b20ec96b8b), (0x46e9e8, 0xdfae686c30eb1a21), // level 2
		 (0x458ce8, 0x60cb5fe9d0febb1d), (0x46cfc8, 0x1a6bc99e948aa197), (0x3deda8, 0x684efa8c79cfc996), (0x40e478, 0x9ae1362ae5a7c432),
		 0x3eebe0, 0x458c40, 0x46ce90),
		(0x502b18, (0x50afd8, 0x46100586f2de5367), (0x46bfb8, 0xe4d8a508d171e066), (0x485de8, 0x336682a44fb2ea95), // level 3
		 (0x4700d8, 0x80c05acd725546d3), (0x4843c8, 0x7c26054bb6a23eb1), (0x3f3490, 0xd22d1db994a0c6dc), (0x423b58, 0x8eea199d9738eca6),
		 0x403438, 0x470030, 0x484290),
		(0x51f908, (0x527e00, 0xff14b03ae508b42b), (0x48dd58, 0x9a42def8bf60be52), (0x4a7b78, 0x3edbada5501bf939), // level 4
		 (0x491e78, 0x5fbe63247201258b), (0x4a6158, 0x1ddfa741c2ff2a55), (0x416d88, 0xf3e668c690c38dae), (0x445900, 0x03d90f0402394ef8),
		 0x426d10, 0x491dd0, 0x4a6020),
		(0x50e518, (0x5169d8, 0xfc5bb6cedd6b2567), (0x4779a8, 0x2ea4024dec87b1c6), (0x4917c8, 0xba8418cbaabf8e69), // level 5
		 (0x47bac8, 0x571fbfb00777db0f), (0x48fda8, 0x9a3b68ecf84436ed), (0x3ff980, 0xaeeab320c38b1960), (0x42f770, 0xf887074d11b7f62c),
		 0x40fd70, 0x47ba20, 0x48fc70),
		(0x4f87e0, (0x500ca0, 0x248c245166c8b85b), (0x461658, 0xf255caa5f47c3a7c), (0x47b478, 0xd191d0a4f51fc655), // level 6
		 (0x465778, 0xcf18b407ba30f125), (0x479a58, 0x580440a13f2b47eb), (0x3eac40, 0x7669678d576f683e), (0x419600, 0x14f244e7d03db65a),
		 0x3faa48, 0x4656d0, 0x479920),
		(0x513dd0, (0x51c290, 0x5b161af5f218fe73), (0x47d320, 0x3edc9d7e6908ae76), (0x497140, 0xeaa359e0e1680225), // level 7
		 (0x481440, 0xd74fe9b3e8a6716d), (0x495720, 0xdf107b4f14d544c7), (0x406f28, 0xaa0ef9f38263c2fa), (0x4369c0, 0x6423dd9755860f36),
		 0x416828, 0x481398, 0x4955e8),
		(0x4ef410, (0x4f78d0, 0x47040b9bfd1a57b3), (0x460928, 0x01204778ff0203e8), (0x47a748, 0x64f2228363c01895), // level 8
		 (0x464a48, 0xbe79cc1ac54e1297), (0x478d28, 0x696dd8e7560f3cb9), (0x3e9d08, 0x189ddd8aceca2558), (0x418e38, 0x3acd7452db328944),
		 0x3f97a8, 0x4649a0, 0x478bf0),
		(0x528180, (0x530678, 0xa08cd87546f2a0b7), (0x4982d0, 0xc25a8fe2ecce31be), (0x4b20f0, 0xeb753458499e124d), // level 9
		 (0x49c3f0, 0xb8c8b5f5116989c7), (0x4b06d0, 0xa842eb705f1aaef5), (0x41f560, 0x14ec7747f5ba5950), (0x44f9e8, 0xc76001bacd9365dc),
		 0x42f3d8, 0x49c348, 0x4b0598),
		(0x4f8288, (0x500780, 0xe64d82f88578e12b), (0x461658, 0xd48777c5ee7d522e), (0x47b478, 0x0d9f05dbf1d3a2ed), // level 10
		 (0x465778, 0x85214090a97978f3), (0x479a58, 0xbeb85e4ccfceeb1d), (0x3e9728, 0xa3a2c2fc6e804262), (0x419938, 0x38d40a41d9880dde),
		 0x3f9658, 0x4656d0, 0x479920),
		(0x4eb1f8, (0x4f36b8, 0x7d9360d211824e17), (0x454290, 0x838b010d0081ef0c), (0x46e0b0, 0x9141eb5e0aeac3e9), // level 11
		 (0x4583b0, 0xdd622b2550863631), (0x46c690, 0x800f66eb549885d3), (0x3df778, 0xbc9d735ff8a43be8), (0x40e6d8, 0x68fe869997886b14),
		 0x3ef8d0, 0x458308, 0x46c558),
		(0x5167d8, (0x51ecd0, 0xd4f700f2c2a7d7b3), (0x47f9a8, 0xe1d6ee0ee69d6284), (0x4997c8, 0x0a91e42c0b769b29), // level 12
		 (0x483ac8, 0x8807a6a2389257d7), (0x497da8, 0xc12adb10a6509fe9), (0x407588, 0x2cb22892dc7eb524), (0x437440, 0x244330222021aade),
		 0x417a20, 0x483a20, 0x497c70),
		(0x4f5018, (0x4fd4d8, 0x51838b834e800fe7), (0x45e578, 0xf85ff5408b0f065e), (0x478398, 0x0b02cd1561fa20d5), // level 13
		 (0x462698, 0x15fbeb3c2cbf6499), (0x476978, 0xf672e8c39ca81947), (0x3e7720, 0x7d526c1241baf9a0), (0x416c60, 0x50187f928d8c7a6c),
		 0x3f7658, 0x4625f0, 0x476840),
		(0x4ffa50, (0x507f10, 0xac59a4cda80dc933), (0x468dd8, 0xd925e6a036c7a632), (0x482bf8, 0xa8b107ac2f1f704d), // level 14
		 (0x46cef8, 0x257b308684e8a30f), (0x4811d8, 0xe27b9b5b94864ba1), (0x3f04a8, 0xf5cff8a386e4ddf6), (0x420e38, 0x13051ceccbf58e92),
		 0x400b48, 0x46ce50, 0x4810a0),
		(0x526820, (0x52ed18, 0xdb5671fdc3fbb6e7), (0x48f5e8, 0xd64c8fc299400464), (0x4a9408, 0xf5448b5cb8d9641d), // level 16
		 (0x493708, 0x5b71a449f9d90d94), (0x4a79e8, 0x33ae83fe78520c21), (0x415bd8, 0x74bf24a9b8369c68), (0x446bf8, 0xbdde6c817da63ad8),
		 0x425c28, 0x493660, 0x4a78b0),
		(0x4ee130, (0x4f65f0, 0x6a58b9b2ae2208f3), (0x457858, 0x3b9dce4182eead18), (0x471678, 0xec55eb6d739c266d), // level 17
		 (0x45b978, 0xfd9a8958f03e595b), (0x46fc58, 0xcc7a9f8bca3614c1), (0x3e1960, 0x5d0d5b4ed8adcea2), (0x410f48, 0xa12ad95dd8694e1e),
		 0x3f1768, 0x45b8d0, 0x46fb20),
		(0x527e70, (0x530368, 0x2e3f818e051246a7), (0x490ff8, 0x15dd8120bc8b3150), (0x4aae18, 0x0db992a6dfa64d71), // level 18
		 (0x495118, 0x371c530ae209b7d5), (0x4a93f8, 0xee32af7b6b3cdb2b), (0x418f00, 0x1909468f0cb73f52), (0x448758, 0x2ad90c77082c488c),
		 0x429460, 0x495070, 0x4a92c0),
		(0x506be0, (0x50f0a0, 0x759d888775eeca5b), (0x472e20, 0x39efe354ffec1de6), (0x48cc40, 0x2505ea2864f79449), // level 19
		 (0x476f40, 0x8f5d6b239d7b329b), (0x48b220, 0xb8a73eede91fd065), (0x3faf88, 0x77fb2ddad09e57d2), (0x42a9f0, 0x3822bdd2215b288e),
		 0x40b3e0, 0x476e98, 0x48b0e8),
		(0x5350d8, (0x53d5d0, 0x0cc64b9365ace133), (0x49e590, 0x69a0f7f8f8d0b97e), (0x4b83b0, 0x6f5a8342af949dad), // level 20
		 (0x4a26b0, 0x1dd7bb25f653da8b), (0x4b6990, 0x833afbf596811345), (0x424b28, 0x1381e75ea2544992), (0x455be8, 0x9021db554f7d378e),
		 0x434908, 0x4a2608, 0x4b6858),
		(0x4ebeb0, (0x4f4370, 0x7a87ac0d1f783433), (0x4553b0, 0x8937e8577fe87e5a), (0x46f1d0, 0x87a34f324309d18d), // level 21
		 (0x4594d0, 0x06a7ad7028ffe107), (0x46d7b0, 0xe7c5c0da43e2fbc9), (0x3dee28, 0x1c56eefa3bddd81e), (0x40f468, 0x251321cbb727e83a),
		 0x3eeb58, 0x459428, 0x46d678),
		(0x51bda8, (0x5242a0, 0x64cd992cd363245b), (0x484a88, 0x01b0b34f5f80fff4), (0x49e8a8, 0x1f8f7d6207d4971b), // level 22
		 (0x488ba8, 0x1a1da8d32173160d), (0x49ce88, 0x68c19627300392a5), (0x40b6c0, 0x028dc3ec8daf4f06), (0x43b438, 0x0fc4505f701762c2),
		 0x41b728, 0x488b00, 0x49cd50),
		(0x4f8e78, (0x501338, 0x50b1dc142ef7d797), (0x45fdd8, 0x88cc780be5daf584), (0x479bf8, 0xcc128897dabfed51), // level 23
		 (0x463ef8, 0x7d785b594676f1e3), (0x4781d8, 0xb96b855ba1087531), (0x3e8a50, 0xb39236f2e276a7da), (0x419170, 0xa3db4d5fcc143ad6),
		 0x3f8dc0, 0x463e50, 0x4780a0),
		(0x4f9f00, (0x5023c0, 0x6abbe7b1fb9c454b), (0x463688, 0x4143e151613dff7d), (0x47d4b8, 0x421a2b2435f378af), // level 24
		 (0x4677a8, 0x8ca6911ddbc79bbb), (0x47ba98, 0x5c3bfefbb99648f1), (0x3edfc8, 0x6e06fdf02ccf6074), (0x41cef8, 0xa234d28af976c720),
		 0x3fe250, 0x467700, 0x47b960),
		(0x51e028, (0x526520, 0x298494718558bddb), (0x487378, 0x687d076ab7b472b8), (0x4a1198, 0xf897cafb451ed86d), // level 26
		 (0x48b498, 0x679ca43bc66de95d), (0x49f778, 0x98dadbc6b9bba8d7), (0x40f6c8, 0x82ed65d743f9fb08), (0x43ec10, 0x770f34b51157d652),
		 0x420058, 0x48b3f0, 0x49f640),
		(0x4e3910, (0x4ebdd0, 0xe8d52dbf4cf87933), (0x4549e8, 0x59b1c9c3610176a6), (0x46e808, 0x4544899fcb4196e3), // level 27
		 (0x458b08, 0x45925d9dc65fb33d), (0x46cde8, 0xcdc99e9400993ac5), (0x3dfb78, 0xb4c614c3d4307d06), (0x40e690, 0x30c167f04ecb9ed0),
		 0x3ef600, 0x458a60, 0x46ccb0),
		(0x4dcdb0, (0x4e5270, 0xcd11360c8055c4b3), (0x4463a8, 0x12d1c14e8250f8d1), (0x4601c8, 0x63f84a311df20f57), // level 28
		 (0x44a4c8, 0xed947cb6f55e65b1), (0x45e7a8, 0xfeabda2741612957), (0x3d2840, 0xfb212feb2228425e), (0x400f90, 0x6ba32bb2e990d97a),
		 0x3e21a0, 0x44a420, 0x45e670),
		(0x5207e0, (0x528cd8, 0x1ff3c109a68323e7), (0x489a00, 0x3ff2c81aebd90cac), (0x4a3820, 0x9c005261b11b5751), // level 29
		 (0x48db20, 0x723a51acba281675), (0x4a1e00, 0x3bfd8361de198a3f), (0x412488, 0x759ace6da716071c), (0x441518, 0x715c7c8b44c422b8),
		 0x422960, 0x48da78, 0x4a1cc8),
		(0x4e7c40, (0x4f0100, 0x42aa2c388ca29d2b), (0x44c368, 0x2d5999414f052e8e), (0x466188, 0xa235da3a9d7bf463), // level 30
		 (0x450488, 0x328fc7bff0694e4d), (0x464768, 0xaa12688589c7aec5), (0x3da168, 0x8f94f715d9ecb472), (0x408610, 0xe7f968d0ddb5ccbc),
		 0x3e9a40, 0x4503e0, 0x464630),
		(0x4e70e0, (0x4ef5a0, 0xb01695c1f567c8db), (0x44b808, 0x79ce6fe4f8366af6), (0x465628, 0x34586c3a7e789203), // level 31
		 (0x44f928, 0x344895bd8599b8bd), (0x463c08, 0xd2e3ed7b80e88ba5), (0x3de528, 0x659af2223e31cb8a), (0x40c9d0, 0x5e48d2483db8e2f4),
		 0x3ede00, 0x44f880, 0x463ad0),
		(0x4f05d0, (0x4f8a90, 0xd23f598d8088fa73), (0x454b20, 0x1d51ed7275744b52), (0x46e940, 0x8cfc587ff45ff583), // level 32
		 (0x458c40, 0x58ef8ec6a784c98d), (0x46cf20, 0x47c4c332f64d4fe5), (0x3e6da8, 0xdb35f812337a8796), (0x415250, 0xefa1afdf40af6a00),
		 0x3f6680, 0x458b98, 0x46cde8),
		(0x4e8c18, (0x4f10d8, 0xd2900078573541e7), (0x44d168, 0x5262ddc2a5bdf408), (0x466f88, 0xdc2967373bbe6bab), // level 33
		 (0x451288, 0x8e7040b86fa39c7d), (0x465568, 0x84b234cf0e7e65f1), (0x3df068, 0x11ed03521538b9a0), (0x40d608, 0x2a1a3752372055fa),
		 0x3eea38, 0x4511e0, 0x465430),
		(0x4ee180, (0x4f6640, 0x00616bbadb7b908b), (0x4526d0, 0x12d3ca4f9e6134ce), (0x46c4f0, 0xd9899288cbbc0333), // level 34
		 (0x4567f0, 0xd8a3e2a9a612b8cd), (0x46aad0, 0xa16fd50f17370871), (0x3e08a8, 0x04e25fb5f51dcaa2), (0x40ed78, 0x8ee25dd8a5fedd2c),
		 0x3f01a8, 0x456748, 0x46a998),
		(0x4e82c0, (0x4f0780, 0xe7c1e11e51f8612b), (0x44c9e8, 0xfac89f7ba89b237e), (0x466808, 0xed922cc6c725c333), // level 35
		 (0x450b08, 0x9e22b2ea9b61808d), (0x464de8, 0xe50e2ffb7126d271), (0x3df8a8, 0xe9f45987be49d612), (0x40dd78, 0xa7386fec13bb909c),
		 0x3ef1a8, 0x450a60, 0x464cb0),
		(0x4edea0, (0x4f6360, 0xbcec3bd72ec1a91b), (0x4525c8, 0x8cf3684ff5253df6), (0x46c3e8, 0x61eb10d40ba933a3), // level 36
		 (0x4566e8, 0xae0af5070317e2bd), (0x46a9c8, 0x4b309e2356498845), (0x3e52e8, 0x76737f134b94169a), (0x413790, 0xeddcc443c05a06c4),
		 0x3f4bc0, 0x456640, 0x46a890),
	];
	const MP_WIDGET: Span = (0x617790, 0x5eaf98cc38c59fc3);
}
